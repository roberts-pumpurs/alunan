use crate::{allocation::Allocator, compiler::compile, stream::Failure};
use std::io;

const PATHS: &str = include_str!("../../tests/programs/scoped-paths.alu");

struct NoHeap;
impl Allocator for NoHeap {
    fn allocate(&mut self, _: usize) -> Result<Vec<u8>, Failure> {
        panic!("the matcher requested an allocation")
    }

    fn free(&mut self, _: Vec<u8>) {
        panic!("the matcher released storage")
    }
}

// Use the directory and stem definition from the Dafny model. The Alunan
// matcher instead walks a pattern and compares bytes around the wildcard.
fn reports(raw: &[u8]) -> usize {
    let Some(path) = raw.strip_suffix(b".log") else {
        return 0;
    };
    let mut parts = path.split(|&byte| byte == b'/');
    let valid = |x: &[u8]| !x.is_empty() && x[0] != b'.' && !x.contains(&0);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(dir), Some(stem), None) if valid(dir) && valid(stem) => {
            1 + usize::from(dir == b"security")
        }
        _ => 0,
    }
}

#[test]
fn scoped_paths_compare_directory_stem_and_suffix_bytes_without_guest_allocation() {
    let program = compile(PATHS).unwrap();
    let check = |raw: &[u8]| {
        let n = reports(raw);
        let matches = crate::adr_0029_scoped_io::append::matches;
        assert_eq!(matches(b"*/*.log", raw), n > 0, "{raw:?}");
        assert_eq!(matches(b"security/*.log", raw), n == 2, "{raw:?}");
        let mut out = vec![];
        let mut err = vec![];
        let status = program.command(
            &[b"paths", raw],
            &mut io::empty(),
            &mut out,
            &mut err,
            &mut NoHeap,
        );
        assert_eq!(status, Some(u8::from(n == 0)), "{raw:?}");
        assert_eq!(out, [raw, b"\n"].concat().repeat(n), "{raw:?}");
        assert!(err.is_empty());
    };
    for base in [b"x/y.log".as_slice(), b"security/app.log"] {
        for pos in 0..base.len() {
            let mut raw = base.to_vec();
            for byte in 0..=255 {
                raw[pos] = byte;
                check(&raw);
            }
        }
    }
    let parts: &[&[u8]] = &[
        b"",
        b".",
        b"..",
        b".abc",
        b"x",
        b"x.",
        b"security",
        b"\xff",
        b"x/y",
        b"\x00",
        b"x\x00",
    ];
    for &dir in parts {
        for &stem in parts {
            for suffix in [b".log".as_slice(), b".LOG", b"", b".log/"] {
                check(&[dir, b"/", stem, suffix].concat());
            }
        }
    }
}

#[test]
fn scoped_paths_check_literals_and_invalidate_a_changed_view() {
    let stale = include_str!("../../tests/programs/scoped-path-stale.alu");
    let err = compile(stale).err().unwrap();
    assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    compile(&stale.replace(
        "        data[0] = b'y';\n        report(saved);",
        "        report(saved);\n        data[0] = b'y';",
    ))
    .unwrap();
    for (old, new, reason) in [
        (
            "api/hits.log",
            "api/config.toml",
            "pathMatches<Logs> rejects this byte literal",
        ),
        (
            "api/hits.log",
            "api/h\\x00its.log",
            "pathMatches<Logs> rejects this byte literal",
        ),
        (
            "*/*.log",
            "**/*.log",
            "pathMatches<Logs> rejects this byte literal",
        ),
        (
            "report<Logs>(raw);",
            "if raw.len() > 0 { report<Logs>(&raw[0..raw.len()-1]); }",
            "cannot prove pathMatches<Logs>",
        ),
    ] {
        let err = compile(&PATHS.replace(old, new))
            .err()
            .unwrap_or_else(|| panic!("accepted {new}"));
        assert!(err.message.contains(reason), "{err:?}");
    }
}

#[path = "../../tests/support/paths.rs"]
mod paths;

#[test]
fn checked_open_keeps_each_host_decision_and_releases_the_name_after_use() {
    use crate::adr_0029_scoped_io::append::{Directory, File};
    use crate::effects::Grants;
    use std::cell::RefCell;
    struct Log<'a> {
        id: char,
        path: &'a [u8],
        fail: char,
        trace: &'a RefCell<String>,
    }
    impl File for Log<'_> {
        fn append(&self, _: &[u8]) -> io::Result<()> {
            panic!("unexpected append")
        }
        fn close(&self) -> io::Result<()> {
            let id = self.id.to_ascii_lowercase();
            self.trace.borrow_mut().push(id);
            if id == self.fail {
                Err(io::ErrorKind::Other.into())
            } else {
                Ok(())
            }
        }
    }
    impl Directory for Log<'_> {
        fn open_append(&self, path: &[u8]) -> Option<&dyn File> {
            assert_eq!(path, self.path);
            self.trace.borrow_mut().push(self.id);
            (self.id != self.fail).then_some(self)
        }
    }
    let refill = include_str!("../../tests/programs/checked-refill.alu");
    let mut cases = paths::cases();
    cases.push(paths::Case {
        source: refill.into(),
        checks: 1,
        path: "x/x.log",
        fail: '-',
        status: 0,
        trace: "Aa",
    });
    for case in cases {
        let program = compile(&case.source).unwrap();
        let trace = RefCell::default();
        let file = |id| Log {
            id,
            path: case.path.as_bytes(),
            fail: case.fail,
            trace: &trace,
        };
        let (first, next) = (file('A'), file('B'));
        let directories: &[&dyn Directory] = &[&first, &next];
        let count = program.signatures[program.command.unwrap()].params.len() - 1;
        let got = program.command_with_grants(
            &[b"test", case.path.as_bytes()],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap,
            Grants {
                directories: &directories[..count],
                ..Default::default()
            },
        );
        assert_eq!(got.unwrap().unwrap(), case.status, "{}", case.source);
        assert_eq!(trace.into_inner(), case.trace);
        if case.checks == 0 {
            assert_eq!(
                program.bodies[program.command.unwrap()].callees().count(),
                2
            );
        }
    }
    let stale = refill
        .replace("    data[2] = b'y';\n", "")
        .replace("    let opened", "    data[2] = b'y';\n    let opened");
    let err = compile(&stale).err().unwrap();
    assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
}

#[test]
fn checked_open_requires_the_original_bytes_policy_and_matcher() {
    use paths::{MISSING, OPEN};
    let err = compile(MISSING).err().unwrap();
    assert_eq!(
        err.message,
        "cannot prove pathMatches<Audit> for this argument on every path"
    );
    assert_eq!(&MISSING[err.span.clone()], "raw");
    for expected in ["next", "pathMatches<Logs>(raw)"] {
        assert!(
            err.labels()
                .iter()
                .any(|(s, _)| &MISSING[s.clone()] == expected)
        );
    }
    for (source, reason) in [
        (
            paths::literal().replace("api/hits.log", "../hits.log"),
            "rejects this byte literal",
        ),
        (
            OPEN.replace("visit(first, raw)", "visit<Audit>(first, raw)"),
            "explicit path policy differs",
        ),
        (
            OPEN.replace("visit(next, raw)", "visit(next, &raw[0..raw.len()])"),
            "cannot prove pathMatches<Audit>",
        ),
        (
            OPEN.replace("matchesPath(S.pattern, raw)", "true"),
            "openChecked requires",
        ),
        (
            OPEN.replace(
                "matchesPath(S.pattern, raw)",
                "matchesPath(S.pattern, b\"api/hits.log\")",
            ),
            "openChecked requires",
        ),
        (
            OPEN.replace(
                "fn pathMatches",
                "fn matchesPath(rule: Bytes, raw: Bytes) -> Bool { true } fn pathMatches",
            ),
            "openChecked requires",
        ),
        (
            OPEN.replace(
                "matchesPath(S.pattern, raw)",
                "matchesPath(S.pattern, raw) || true",
            ),
            "openChecked requires",
        ),
        (
            OPEN.replace("name: ScopedPath<S>", "name: Bytes"),
            "openChecked requires",
        ),
        (
            OPEN.replace("needs FsOpenAppend<S, G>", "needs FsAppend<S, G>"),
            "openChecked requires FsOpenAppend<S, G>",
        ),
        (
            OPEN.replace("openChecked(dir, path)", "openChecked(path)"),
            "expected an AppendDir argument",
        ),
    ] {
        let err = compile(&source)
            .err()
            .unwrap_or_else(|| panic!("accepted {source}"));
        assert!(
            err.message.contains(reason),
            "expected {reason}, got {err:?}\n{source}"
        );
    }
    compile(&OPEN.replace("pathMatches", "permitted")).unwrap();
    compile(&OPEN.replace("visit(first, raw)", "visit<Logs>(first, raw)")).unwrap();
}

#[path = "../../tests/support/assembled.rs"]
mod assembled;

#[test]
fn assembled_path_opens_the_exact_name_after_two_component_checks() {
    use crate::adr_0029_scoped_io::append::{Directory, File, SCANS};
    use crate::effects::Grants;
    use std::{cell::RefCell, fs};

    struct Host {
        root: tempfile::TempDir,
        file: RefCell<Option<fs::File>>,
        trace: RefCell<String>,
    }
    impl Directory for Host {
        fn open_append(&self, path: &[u8]) -> Option<&dyn File> {
            self.trace.borrow_mut().push('o');
            if path != b"api/today.log" {
                assert_eq!(path, b"api/tomorrow.log");
                return None;
            }
            let file = fs::OpenOptions::new()
                .append(true)
                .open(self.root.path().join("api/today.log"))
                .unwrap();
            assert!(self.file.replace(Some(file)).is_none());
            Some(self)
        }
    }
    impl File for Host {
        fn append(&self, _: &[u8]) -> io::Result<()> {
            panic!("unexpected write")
        }
        fn close(&self) -> io::Result<()> {
            self.trace.borrow_mut().push('c');
            self.file.take().unwrap();
            Ok(())
        }
    }
    let host = Host {
        root: tempfile::tempdir().unwrap(),
        file: RefCell::default(),
        trace: RefCell::default(),
    };
    fs::create_dir(host.root.path().join("api")).unwrap();
    fs::write(host.root.path().join("api/today.log"), b"").unwrap();
    let program = compile(assembled::SOURCE).unwrap();
    for &(folder, stem, scans, status, trace) in
        assembled::CASES.iter().chain(&[("api", "a\0b", 2, 1, "")])
    {
        SCANS.set((0, 0));
        let result = program.command_with_grants(
            &[b"test", folder.as_bytes(), stem.as_bytes()],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap,
            Grants {
                directories: &[&host],
                ..Default::default()
            },
        );
        assert_eq!(result.unwrap().unwrap(), status, "{folder}/{stem}");
        assert_eq!(SCANS.get(), (scans, 0));
        assert_eq!(host.trace.take(), trace);
        assert!(host.file.borrow().is_none());
    }
    assert_eq!(
        program.command(
            &[b"test", b"api", b"today"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap
        ),
        Some(3)
    );
}

#[test]
fn assembled_path_requires_whole_checked_copies_and_the_exact_literal_bytes() {
    use assembled::SOURCE;
    for (old, new) in [
        (" || !accepts<Component>(stem)", ""),
        ("!accepts<Component>(folder) || ", ""),
        ("accepts<Component>(stem)", "accepts<Component>(folder)"),
        ("matchesPath(S.pattern, raw)", "true"),
        ("b\"*\"", "b\"*/*\""),
        ("b'/'", "b'.'"),
        ("b'g'", "b'x'"),
        ("*/*.log", "*/*.txt"),
        ("let mut j = 0", "let mut j = 1"),
        ("j += 1", "j += 2"),
        (
            "while j < stem.len() {",
            "while j < stem.len() { if j == 1 { break; }",
        ),
        ("stem[j]", "stem[0]"),
        ("start + j", "j"),
        ("out[suffix + 2]", "out[suffix + 1]"),
        ("let path =", "out[0] = b'.'; let path ="),
        (
            "let path =",
            "if stem.len() > 1 { out[0] = b'.'; } let path =",
        ),
        (
            "let path =",
            "let mut alias = &mut out[0..1]; alias[0] = b'.'; let path =",
        ),
        ("suffix + 4", "suffix + 3"),
        ("0..suffix", "1..suffix"),
    ] {
        let err = compile(&SOURCE.replace(old, new))
            .err()
            .unwrap_or_else(|| panic!("accepted {old} as {new}"));
        assert!(
            err.message.contains("openChecked requires a name"),
            "{old} as {new}: {err:?}"
        );
    }
    let nul = SOURCE
        .replace("*.log", r"*.lo\x00")
        .replace("b'g'", r"b'\x00'");
    let err = compile(&nul).err().unwrap();
    assert!(
        err.message.contains("openChecked requires a name"),
        "{err:?}"
    );
    for (old, new, error) in [
        (
            "out.len() - 5",
            "out.len() - 4",
            "cannot prove the byte index is below the slice length",
        ),
        (
            "if stem.len() > out.len() - 5 - folder.len() { return 2; }",
            "",
            "cannot prove the sum fits usize",
        ),
        (
            "visit(dir, argv",
            "visit(logs, argv",
            "requires a known grant",
        ),
        (
            "needs FsOpenAppend<Logs, G>, ",
            "needs ",
            "requires FsOpenAppend<Logs, G>",
        ),
    ] {
        let err = compile(&SOURCE.replace(old, new))
            .err()
            .unwrap_or_else(|| panic!("accepted {new}"));
        assert!(err.message.contains(error), "{err:?}");
    }
    compile(
        &SOURCE
            .replace("Logs", "Events")
            .replace("Component", "Part")
            .replace("*.log", "*.csv")
            .replace("b'l'", "b'c'")
            .replace("b'o'", "b's'")
            .replace("b'g'", "b'v'"),
    )
    .unwrap();
}

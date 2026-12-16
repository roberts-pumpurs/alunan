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

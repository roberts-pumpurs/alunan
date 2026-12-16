use super::append::{Directory, File, Grants};
use crate::{allocation::Allocator, compiler::compile, stream::Failure};
use std::{cell::RefCell, io};

const RAW: &str = include_str!("../../tests/programs/open-append.alu");
const HANDLED: &str = include_str!("../../tests/programs/open-handler.alu");
const LEAK: &str = include_str!("../../tests/programs/open-leak.alu");

struct NoHeap;
impl Allocator for NoHeap {
    fn allocate(&mut self, _: usize) -> Result<Vec<u8>, Failure> {
        panic!("unexpected allocation")
    }
    fn free(&mut self, _: Vec<u8>) {
        panic!("unexpected release")
    }
}

struct Host {
    fail: u8,
    calls: RefCell<String>,
    bytes: RefCell<Vec<u8>>,
}

impl Directory for Host {
    fn open_append(&self, path: &[u8]) -> Option<&dyn File> {
        self.calls.borrow_mut().push('o');
        (path == b"api/today.log" && self.fail != 1).then_some(self)
    }
}
impl File for Host {
    fn append(&self, bytes: &[u8]) -> io::Result<()> {
        self.calls.borrow_mut().push('w');
        if matches!(self.fail, 2 | 4) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.bytes.borrow_mut().extend_from_slice(bytes);
        Ok(())
    }
    fn close(&self) -> io::Result<()> {
        self.calls.borrow_mut().push('c');
        if matches!(self.fail, 3 | 4) {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(())
    }
}

#[test]
fn scoped_io_open_closes_once_on_each_exit_and_preserves_both_failures() {
    let direct = HANDLED.replace(
        "save(&mut file, argv[2])",
        "handle Output.write(argv[2]) with LogOutput(&mut file)",
    );
    let expanded = RAW.replace(
        "needs LogWriter",
        "needs FsOpenAppend<Logs>, FsAppend<Logs>, FsClose<Logs>",
    );
    let joined=RAW.replace("logs.openAppend(name)?", "if data.len() > 0 { logs.openAppend(name)? } else { logs.openAppend(b\"api/today.log\")? }");
    for src in [RAW, &expanded, HANDLED, &direct, &joined] {
        outcomes(src);
    }
}

const GENERIC: &str = include_str!("../../tests/programs/open-generic.alu");
const CALLBACK: &str = include_str!("../../tests/programs/open-callback.alu");

#[test]
fn generic_directory_preserves_owners_through_results_helpers_and_callbacks() {
    outcomes(GENERIC);
    outcomes(CALLBACK);
    outcomes(include_str!("../../tests/programs/grant-callback.alu"));
    let forward=GENERIC.replace("fn record<S>", "fn pass<T>(r: Result<AppendFile<T>,OpenError>) -> Result<AppendFile<T>,OpenError> {move r} fn record<S>")
        .replace("let file = acquire(logs, name)?;", "let result: Result<AppendFile<S>,OpenError> = acquire(logs,name); let file: AppendFile<S> = pass(move result)?;");
    outcomes(&forward);
}

fn outcomes(src: &str) {
    let program = compile(src).unwrap();
    for status in 0..=4 {
        let host = Host {
            fail: status,
            calls: RefCell::default(),
            bytes: RefCell::new(b"prefix".to_vec()),
        };
        let actual = program.command_with_files(
            &[b"test", b"api/today.log", b"\x00\xff"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap,
            Grants {
                directories: &[&host],
                ..Default::default()
            },
        );
        assert_eq!(actual.unwrap().unwrap(), status, "{src}");
        assert_eq!(
            host.calls.into_inner(),
            if status == 1 { "o" } else { "owc" }
        );
        let expected: &[u8] = if matches!(status, 0 | 3) {
            b"prefix\x00\xff"
        } else {
            b"prefix"
        };
        assert_eq!(host.bytes.into_inner(), expected);
    }
}

#[test]
fn scoped_io_open_checks_names_before_asking_the_host() {
    let program = compile(RAW).unwrap();
    let bound = RAW
        .replace(
            "let mut file =",
            r#"let path = b"api/today.txt"; let mut file ="#,
        )
        .replace("openAppend(name)", "openAppend(path)");
    let error = compile(&bound).err().unwrap();
    assert_eq!(&bound[error.span], r#"b"api/today.txt""#);
    for (name, calls) in [
        ("api/missing.log", "o"),
        ("private/today.log", "o"),
        ("api/today.LOG", ""),
        ("api/config.toml", ""),
        ("api//today.log", ""),
        ("api/.log", ""),
        ("api/.hidden.log", ""),
        ("../today.log", ""),
        ("/today.log", ""),
        ("api/a\0.log", ""),
    ] {
        let host = Host {
            fail: 0,
            calls: RefCell::default(),
            bytes: RefCell::default(),
        };
        let result = program.command_with_files(
            &[b"test", name.as_bytes(), b"hi"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap,
            Grants {
                directories: &[&host],
                ..Default::default()
            },
        );
        assert_eq!(result.unwrap().unwrap(), 1);
        assert_eq!(host.calls.into_inner(), calls, "{name}");
        let literal = RAW.replace(
            "openAppend(name)",
            &format!("openAppend(b\"{}\")", name.replace('\0', "\\x00")),
        );
        if calls.is_empty() {
            assert_eq!(
                compile(&literal).err().unwrap().message,
                "path does not match Logs.pattern"
            );
        } else {
            compile(&literal).unwrap();
        }
    }
}

#[test]
fn scoped_io_open_requires_a_live_owner_and_per_operation_permissions() {
    let failure = compile(LEAK).err().unwrap();
    assert_eq!(&LEAK[failure.span.clone()], "?");
    assert_eq!(failure.labels().len(), 2);
    for (src, reason) in [
        (
            LEAK.to_owned(),
            "owner may leave scope without AppendFile.close",
        ),
        (
            RAW.replace("FsOpenAppend<Logs>, ", ""),
            "AppendDir.openAppend requires FsOpenAppend<Logs>",
        ),
        (
            RAW.replace("FsAppend<Logs>, ", ""),
            "AppendFile.append requires FsAppend<Logs>",
        ),
        (
            RAW.replace(", FsClose<Logs>", ""),
            "AppendFile.close requires FsClose<Logs>",
        ),
        (RAW.replace("let mut file", "let file"), "let mut"),
        (
            RAW.replace("close(move file)", "close(file)"),
            "explicit move",
        ),
        (
            RAW.replace(
                "let closed =",
                "discard AppendFile.close(move file); let closed =",
            ),
            "closed or moved file",
        ),
        (
            RAW.replace("Ok(finish", "discard file.append(data); Ok(finish"),
            "closed or moved file",
        ),
        (
            RAW.replace("let written =", "let copyFile = file; let written ="),
            "cannot copy an append handle",
        ),
        (
            RAW.replace("let written =", "let owned = move file; let written ="),
            "closed or moved file",
        ),
        (
            RAW.replace(
                "let written =",
                "discard logs.openAppend(name); let written =",
            ),
            "cannot discard an append owner",
        ),
        (
            HANDLED.replace("Ok(owner)", "Ok(_)"),
            "cannot discard an opened file",
        ),
        (
            HANDLED.replace("match move opened", "match &opened"),
            "match move",
        ),
        (
            HANDLED.replace("save(&mut file,", "save(file,"),
            "borrow the owned file",
        ),
        (
            HANDLED.replace(
                "let written =",
                "discard AppendFile.close(move file); let written =",
            ),
            "closed or moved file",
        ),
        (
            HANDLED
                .replace(
                    "let written =",
                    "discard AppendFile.close(move file); let written =",
                )
                .replace(
                    "save(&mut file, argv[2])",
                    "handle Output.write(argv[2]) with LogOutput(&mut file)",
                ),
            "closed or moved file",
        ),
        (
            HANDLED.replace(
                "file.append(data)",
                "discard AppendFile.close(move file); file.append(data)",
            ),
            "requires an owned file",
        ),
        (
            RAW.replace("openAppend(name)", "openAppend(b\"x/b.log\")")
                .replace("b\"*/*.log\"", "b\"**/*.log\""),
            "path does not match",
        ),
        (
            RAW.replace(
                "let mut file =",
                "let mut buf = [0u8; 10]; let path = &buf[0..10]; buf[0] = b'a'; let mut file =",
            )
            .replace("openAppend(name)", "openAppend(path)"),
            "invalidate borrowed bytes",
        ),
    ] {
        let err = compile(&src)
            .err()
            .unwrap_or_else(|| panic!("accepted {src}"));
        assert!(
            err.message.contains(reason),
            "expected {reason}, got {err:?}\n{src}"
        );
    }
}

#[test]
fn generic_directory_requires_the_right_policy_even_when_patterns_match() {
    let mixed = include_str!("../../tests/programs/open-mixed.alu");
    let err = compile(mixed).err().unwrap();
    assert_eq!(
        err.message,
        "file policy mismatch in write: expected Audit, found Logs"
    );
    assert_eq!(&mixed[err.span.clone()], "move file");
    assert_eq!(&mixed[err.labels()[0].0.clone()], "audit");
    compile(&mixed.replace("write(audit,", "write(logs,")).unwrap();
    for (src, reason) in [
        (
            GENERIC.replace("needs FsAppend<T>, FsClose<T>", "needs FsAppend<T>"),
            "AppendFile.close requires FsClose<T>",
        ),
        (
            GENERIC.replace(
                "let written = file.append(data);",
                "let written = file.append(data); discard AppendFile.close(move file);",
            ),
            "closed or moved file",
        ),
        (
            GENERIC.replace(
                "needs LogWriter<Logs>",
                "needs FsOpenAppend<Logs>, FsAppend<Logs>",
            ),
            "record requires FsClose<Logs>",
        ),
        (
            CALLBACK.replace(
                "needs LogWriter<Logs>",
                "needs FsOpenAppend<Logs>, FsAppend<Logs>",
            ),
            "writeAndClose requires FsClose<Logs>",
        ),
        (
            CALLBACK.replace("needs FsOpenAppend<S>, F", "needs F"),
            "openLog requires FsOpenAppend<S>",
        ),
        (
            CALLBACK.replace("Ok(save(move file, data)?)", "Ok(())"),
            "owner may leave scope without AppendFile.close",
        ),
        (
            CALLBACK.replace(
                "Ok(save(move file, data)?)",
                "save(move file, data)?; Ok(save(move file, data)?)",
            ),
            "closed or moved file",
        ),
        (
            GENERIC.replace("Ok(move file)", "Err(OpenError.Denied)"),
            "owner may leave scope without AppendFile.close",
        ),
    ] {
        let error = compile(&src)
            .err()
            .unwrap_or_else(|| panic!("accepted {src}"));
        assert!(
            error.message.contains(reason),
            "expected {reason}, got {error:?}\n{src}"
        );
    }
}

#[test]
fn generic_directory_selects_the_caller_pattern_at_each_instantiation() {
    for src in [GENERIC, CALLBACK] {
        let both=src.replace("enum OpenError", r#"struct Audit implements PathPolicy { const pattern: Bytes = b"security/*.log" } enum OpenError"#)
            .replace("fn main(argv: &[Bytes], dir: &AppendDir<Logs>) -> Int needs LogWriter<Logs>", "fn main(argv: &[Bytes], dir: &AppendDir<Logs>, audit: &AppendDir<Audit>) -> Int needs LogWriter<Logs>, LogWriter<Audit>")
            .replace("    match record(dir,",if src==GENERIC{"    discard record(audit, argv[1],argv[2]); match record(dir,"}else{"    discard record(audit, argv[1],argv[2],writeAndClose); match record(dir,"});
        let p = compile(&both).unwrap();
        for (path, expected) in [
            ("api/today.log", ["owc", ""]),
            ("security/today.log", ["o", "o"]),
            ("api/a.txt", ["", ""]),
        ] {
            let hosts = [0, 0].map(|fail| Host {
                fail,
                bytes: RefCell::default(),
                calls: RefCell::default(),
            });
            let status = p.command_with_files(
                &[b"test", path.as_bytes(), b"hi"],
                &mut io::empty(),
                &mut io::sink(),
                &mut io::sink(),
                &mut NoHeap,
                Grants {
                    directories: &[&hosts[0], &hosts[1]],
                    ..Default::default()
                },
            );
            assert_eq!(status.unwrap().unwrap(), u8::from(path != "api/today.log"));
            assert_eq!(hosts.map(|h| h.calls.into_inner()), expected);
        }
        let literal = both.replace("openAppend(name)", r#"openAppend(b"api/today.log")"#);
        let err = compile(&literal).err().unwrap();
        assert_eq!(err.message, "path does not match Audit.pattern");
    }
}

#[path = "../../tests/support/handoff.rs"]
mod handoff;

#[test]
fn handoff_closes_local_and_transferred_files_once_unless_aborted_directly() {
    let program = compile(handoff::SOURCE).unwrap();
    for (count, fail, calls) in handoff::CASES {
        let host = Host {
            fail,
            calls: RefCell::default(),
            bytes: RefCell::default(),
        };
        let outcome = program
            .command_with_files(
                &vec![b"arg".as_slice(); count],
                &mut io::empty(),
                &mut io::sink(),
                &mut io::sink(),
                &mut NoHeap,
                Grants {
                    directories: &[&host],
                    ..Default::default()
                },
            )
            .unwrap();
        if fail == 1 {
            assert_eq!(outcome.unwrap(), 1);
        } else {
            assert!(outcome.is_err(), "{outcome:?}");
        }
        assert_eq!(host.calls.into_inner(), calls, "{count} {fail}");
    }
}

const BORROW: &str = include_str!("../../tests/programs/file-borrow.alu");

#[test]
fn file_borrow_preserves_the_owner_and_closes_after_a_failed_write() {
    outcomes(BORROW);
    outcomes(&BORROW.replace("save(file, argv[2])", "file.append(argv[2])"));
    outcomes(&BORROW.replace(
        "save(file, argv[2])",
        "handle Output.write(argv[2]) with LogOutput(&mut file)",
    ));
    let inspected = BORROW.replace("let written:", "discard match &opened { Ok(_) => true, Err(e) => match &e { OpenError.Denied => false } }; let written:");
    outcomes(&inspected);
}

#[test]
fn file_borrow_keeps_shared_handles_read_only_and_blocks_transfers() {
    for (code, reason) in [
        (
            BORROW.replace("match &mut opened", "match &opened"),
            "cannot append through a shared file",
        ),
        (
            BORROW
                .replace("match &mut opened", "match &opened")
                .replace(
                    "save(file, argv[2])",
                    "handle Output.write(argv[2]) with LogOutput(&mut file)",
                ),
            "cannot borrow immutable",
        ),
        (
            BORROW.replace("save(file, argv[2])", "{ let taken = move opened; Ok(()) }"),
            "already borrowed",
        ),
        (
            BORROW.replace("save(file, argv[2])", "{ let taken = move file; Ok(()) }"),
            "cannot move a borrowed file",
        ),
        (BORROW.replace("let mut opened", "let opened"), "let mut"),
        (
            BORROW.replace(
                "let closed = AppendFile.close(move owner);",
                "let closed: Result<Unit, CloseError> = Ok(());",
            ),
            "AppendFile.close",
        ),
        (
            include_str!("../../tests/programs/file-borrow-close.alu").to_owned(),
            "AppendFile.close requires an owned file",
        ),
    ] {
        let error = compile(&code)
            .err()
            .unwrap_or_else(|| panic!("accepted {code}"));
        assert!(
            error.message.contains(reason),
            "{error:?} expected {reason}"
        );
    }
}

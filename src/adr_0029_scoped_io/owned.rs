use super::append::{Directory, File};
use crate::effects::Grants;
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
    fn append_some(&self, bytes: &[u8]) -> io::Result<usize> {
        if self.fail == 6 {
            return Ok(0);
        }
        if self.fail == 7 {
            return Ok(bytes.len() + 1);
        }
        let count = bytes.len().min(3);
        self.append(&bytes[..count])?;
        Ok(count)
    }
    fn sync(&self) -> io::Result<()> {
        self.calls.borrow_mut().push('s');
        if self.fail == 5 {
            return Err(io::ErrorKind::StorageFull.into());
        }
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
        let actual = program.command_with_grants(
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
        let result = program.command_with_grants(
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
            let status = p.command_with_grants(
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
            .command_with_grants(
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

const JOB: &str = include_str!("../../tests/programs/file-record.alu");
const GRANTED_JOB: &str = include_str!("../../tests/programs/file-record-grant.alu");

#[test]
fn file_record_preserves_the_close_obligation_in_each_frame() {
    outcomes(JOB);
    outcomes(GRANTED_JOB);
    let joined = JOB.replace(
        "let job = acquire(dir, name)?;",
        "let outcome = acquire(dir, name); discard match &outcome { Ok(j) => j.count == 1, Err(_) => true }; let job = (move outcome)?;",
    );
    outcomes(&joined);
}

#[test]
fn file_record_rejects_relabeling_copies_and_lost_closes() {
    for (code, reason) in [
        (
            include_str!("../../tests/programs/file-record-leak.alu").to_owned(),
            "wildcard cannot abandon",
        ),
        (
            include_str!("../../tests/programs/file-record-mixed.alu").to_owned(),
            "expected Session<Audit>, found Session<Logs>",
        ),
        (
            JOB.replace("struct Session<S> {", "struct Session<S> implements Copy {"),
            "cannot implement Copy",
        ),
        (
            JOB.replace("move job;", "copy job;"),
            "does not implement Copy",
        ),
        (
            JOB.replace(
                "let { file, ready } = move pending;",
                "let f = &pending.file; let stolen = f.*; let { file, ready } = move pending;",
            ),
            "cannot copy a file through a reference",
        ),
        (
            JOB.replace(
                "let { file, ready } = move pending;",
                "let stolen = pending.file; let { file, ready } = move pending;",
            ),
            "split the struct",
        ),
        (
            JOB.replace(
                "let mut writer = move file;",
                "let mut writer = move file; discard AppendFile.close(move file);",
            ),
            "closed or moved file",
        ),
        (
            JOB.replace(
                "let closed = AppendFile.close(move writer);",
                "let closed: Result<Unit, CloseError> = Ok(());",
            ),
            "AppendFile.close",
        ),
        (
            JOB.replace(
                "let { count, ..rest }",
                "if data.len() == 0 { return Ok(()); } let { count, ..rest }",
            ),
            "AppendFile.close",
        ),
        (
            JOB.replace("needs FsAppend<T>, FsClose<T>", "needs FsClose<T>"),
            "requires FsAppend",
        ),
        (
            JOB.replace("file: AppendFile<S>", "file: AppendFile<Audit>"),
            "must use the struct's policy",
        ),
        (
            JOB.replace(
                "file: AppendFile<S>",
                "file: AppendFile<S>, data: Buffer<S>",
            ),
            "cannot also name an allocator",
        ),
        (
            GRANTED_JOB.replace(
                "pack<P, G>(file: AppendFile<P, G>) -> Session<P, G>",
                "pack<P>(file: AppendFile<P>) -> Session<P>",
            ),
            "Session expects a policy and a grant",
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

#[test]
fn file_record_checks_every_field_and_keeps_each_grant_during_a_split() {
    let src = "
    struct Pair<S, G> { first: AppendFile<S, G>, second: AppendFile<S, G> }
    fn pair<G, S>(a: AppendFile<S, G>, b: AppendFile<S, G>) -> Pair<S, G> {
        Pair { first: move a, second: move b }
    }
    fn select<T, H>(files: Pair<T, H>) -> Pair<T, H> without { first } needs FsClose<T, H> {
        let { first, ..rest } = move files;
        discard AppendFile.close(move first);
        move rest
    }
    enum CloseError { Failed }
    ";
    compile(src).unwrap();
    compile(
        "struct Session<S> { file: AppendFile<S>, ready: Bool }
enum CloseError { Failed }
fn stop<T>(input: Session<T>) -> Session without { file } needs FsClose<T> {
    let { file, ..rest } = move input;
    discard AppendFile.close(move file);
    move rest
}
",
    )
    .unwrap();
    for (from, to, reason) in [
        (
            "second: AppendFile<S, G>",
            "second: AppendFile<G, S>",
            "must use the struct's policy and grant",
        ),
        (
            "struct Pair<S, G>",
            "struct Pair<S, S>",
            "distinct optional grant",
        ),
        (
            "Pair<S, G> { first:",
            "Pair<S> { first:",
            "must use the struct's policy and grant",
        ),
        ("move b", "move a", "closed or moved file"),
        (
            "discard AppendFile.close(move first);",
            "",
            "AppendFile.close",
        ),
        (
            "pair<G, S>(a: AppendFile<S, G>, b: AppendFile<S, G>",
            "pair<G, S, H>(a: AppendFile<S, G>, b: AppendFile<S, H>",
            "found AppendFile<S, H>",
        ),
        (
            "pair<G, S>(a: AppendFile<S, G>, b: AppendFile<S, G>",
            "pair<G, S, T>(a: AppendFile<S, G>, b: AppendFile<T, G>",
            "found AppendFile<T, G>",
        ),
    ] {
        let code = src.replace(from, to);
        let error = compile(&code)
            .err()
            .unwrap_or_else(|| panic!("accepted {code}"));
        assert!(
            error.message.contains(reason),
            "{error:?} expected {reason}"
        );
    }
}

#[test]
fn finish_file_releases_each_open_file_after_success_and_failed_cleanup() {
    for source in [
        include_str!("../../tests/programs/finish-file.alu"),
        include_str!("../../tests/programs/finish-file-record.alu"),
    ] {
        outcomes(source);
        outcomes(&source.replace("argv[2], true)", "argv[2], false)"));
        let (helpers, _) = source.split_once("    with grant").unwrap();
        let short = helpers
            .replace("<G, S>", "<S>")
            .replace(", G>", ">")
            .replace(", H>", ">");
        outcomes(&(short + "    save(dir, argv[1], argv[2], true)\n}"));
    }
}

#[test]
fn short_appends_advance_once_and_sync_failure_still_consumes_the_owner() {
    let program = compile(include_str!("../../tests/sync-file.alu")).unwrap();
    for (fail, code, calls) in [
        (0, 0, "owwwsc"),
        (1, 1, "o"),
        (2, 2, "owc"),
        (3, 3, "owwwsc"),
        (5, 2, "owwwsc"),
        (6, 2, "oc"),
        (7, 2, "oc"),
    ] {
        let host = Host {
            fail,
            calls: RefCell::default(),
            bytes: RefCell::default(),
        };
        let status = program.command_with_grants(
            &[b"test"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap,
            Grants {
                directories: &[&host],
                ..Default::default()
            },
        );
        assert_eq!(status.unwrap().unwrap(), code);
        assert_eq!(host.calls.into_inner(), calls);
        if calls.contains('s') {
            assert_eq!(host.bytes.into_inner(), b"record\n");
        }
    }
}

#[test]
fn record_synced_preserves_delayed_space_failure_after_a_successful_append() {
    let root = crate::adr_0068_packages::Root {
        file: "tests/library/file-errors.alu".into(),
        package: Default::default(),
        binary: Some("file-errors".into()),
    };
    let unit = crate::explicit::sources::Sources::load_root(&root, None, None).unwrap();
    let program =
        crate::compiler::compile_saved(unit.declarations, unit.visibility, false, None).unwrap();
    let host = Host {
        fail: 5,
        calls: RefCell::default(),
        bytes: RefCell::default(),
    };
    let status = program.command_with_grants(
        &[b"test", b"api/today.log"],
        &mut io::empty(),
        &mut io::sink(),
        &mut io::sink(),
        &mut NoHeap,
        Grants {
            directories: &[&host],
            ..Default::default()
        },
    );
    assert_eq!(status.unwrap().unwrap(), 32);
    assert_eq!(host.calls.into_inner(), "owwwsc");
    assert_eq!(host.bytes.into_inner(), b"record\n");
}

#[derive(Clone, Copy)]
enum ReadReply {
    Data,
    Cancelled,
    Oversize,
}

struct Reader {
    bytes: &'static [u8],
    cursor: std::cell::Cell<usize>,
    closes: std::cell::Cell<usize>,
    reply: ReadReply,
}

impl Directory for [Reader; 2] {
    fn open_read(&self, path: &[u8]) -> Option<&dyn File> {
        match path {
            b"first.log" => Some(&self[0]),
            b"second.log" => Some(&self[1]),
            _ => None,
        }
    }
    fn open_append(&self, _: &[u8]) -> Option<&dyn File> {
        unreachable!()
    }
}

impl File for Reader {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        let n = io::Read::read(&mut &self.bytes[self.cursor.get()..], into)?;
        self.cursor.set(self.cursor.get() + n);
        Ok(n)
    }
    fn read_at(&self, offset: i64, into: &mut [u8]) -> io::Result<usize> {
        assert!(!into.is_empty());
        let offset = usize::try_from(offset).unwrap();
        match self.reply {
            ReadReply::Data => {
                let mut bytes = self.bytes.get(offset..).unwrap_or_default();
                io::Read::read(&mut bytes, into)
            }
            ReadReply::Cancelled => Err(rustix::io::Errno::CANCELED.into()),
            ReadReply::Oversize => Ok(into.len() + 1),
        }
    }
    fn append(&self, _: &[u8]) -> io::Result<()> {
        unreachable!()
    }
    fn close(&self) -> io::Result<()> {
        self.closes.set(self.closes.get() + 1);
        Ok(())
    }
}

#[test]
fn read_at_preserves_the_cursor_and_checks_offsets_and_counts() {
    let root = crate::adr_0068_packages::Root {
        file: "tests/library/read-at.alu".into(),
        package: Default::default(),
        binary: Some("read-at".into()),
    };
    let unit = crate::explicit::sources::Sources::load_root(&root, None, None).unwrap();
    let program =
        crate::compiler::compile_saved(unit.declarations, unit.visibility, false, None).unwrap();
    for (reply, status) in [
        (ReadReply::Data, 0),
        (ReadReply::Cancelled, 6),
        (ReadReply::Oversize, 27),
    ] {
        let files = [b"K1=value", b"X2=other"].map(|bytes| Reader {
            bytes,
            cursor: Default::default(),
            closes: Default::default(),
            reply,
        });
        let actual = program.command_with_grants(
            &[b"test"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut NoHeap,
            Grants {
                directories: &[&files],
                ..Default::default()
            },
        );
        assert_eq!(actual.unwrap().unwrap(), status);
        assert_eq!(files.map(|file| file.closes.get()), [1, 1]);
    }
}

#[test]
fn read_at_requires_the_read_grant_for_the_borrowed_file() {
    let src =
        "fn read<S, G, H>(file: &mut ReadFile<S, G>, other: &mut ReadFile<S, H>, buf: &mut [u8])
        -> Result<usize, ReadError | Overflow> needs FsRead<S, H> {
        file.readAt(2, &mut buf)
    }";
    let error = compile(src).err().unwrap();
    assert_eq!(error.message, "ReadFile.readAt requires FsRead<S, G>");
}

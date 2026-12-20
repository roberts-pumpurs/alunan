use std::{
    fs,
    path::Path,
    process::{Command, Output},
    time::SystemTime,
};

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(dir: &Path, file: &str) -> String {
    fs::read_to_string(dir.join(file)).unwrap()
}

fn invoke(dir: &Path, args: &[&str], code: i32) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env("HOME", dir)
        .env_remove("ALUNAN_LINT_TRUST")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    out
}

#[test]
fn check_lists_dirty_files_and_clean_reruns_do_not_rewrite() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let file = dir.join("main.alu");
    let dirty =
        "fn    main() -> Int {\r\n  let s = b\"//  {\\x41}\\n\"; // keep  spacing\r\n  0\r\n}";
    write(dir, "main.alu", dirty);
    let checked = invoke(dir, &["fmt", "--check", "main.alu"], 1);
    assert_eq!(checked.stdout, b"main.alu\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), dirty);
    invoke(dir, &["fmt", "main.alu"], 0);
    let clean = fs::read_to_string(&file).unwrap();
    assert_eq!(
        clean,
        "fn main() -> Int {\r\n    let s = b\"//  {\\x41}\\n\"; // keep  spacing\r\n    0\r\n}"
    );

    fs::File::open(&file)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    assert!(
        invoke(dir, &["fmt", "main.alu", "--check"], 0)
            .stdout
            .is_empty()
    );
    invoke(dir, &["fmt", "main.alu"], 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), clean);
    assert_eq!(
        file.metadata().unwrap().modified().unwrap(),
        SystemTime::UNIX_EPOCH
    );
}

#[test]
fn syntax_errors_report_the_file_and_line_before_any_write() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(dir, "alunan.toml", "[package]\nname='app'\nversion='1.0.0'");
    let root = "mod z; fn    main() -> Int { 0 }";
    write(dir, "src/main.alu", root);
    for broken in [
        "fn broken() -> Int {\n let x = ;\n 0 }",
        "fn broken() -> Int {\n 999u8 }",
    ] {
        write(dir, "src/z.alu", broken);
        for args in [
            &["fmt", "src/z.alu"][..],
            &["fmt", "--check", "src/z.alu"],
            &["fmt"],
            &["fmt", "--check"],
        ] {
            let out = invoke(dir, args, 2);
            let error = String::from_utf8(out.stderr).unwrap();
            assert!(error.contains("z.alu:2"), "{error}");
            assert!(out.stdout.is_empty());
            assert_eq!(read(dir, "src/main.alu"), root);
            assert_eq!(read(dir, "src/z.alu"), broken);
            assert!(!dir.join("alunan.lock").exists());
        }
    }
}

#[test]
fn package_selection_follows_declared_modules_and_leaves_dependencies_alone() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(dir, "alunan.toml", "[workspace]\nmembers=['app','other']");
    write(
        dir,
        "app/alunan.toml",
        "[package]\nname='app'\nversion='1.0.0'\n[dependencies]\nutil={path='../util'}",
    );
    write(
        dir,
        "other/alunan.toml",
        "[package]\nname='other'\nversion='1.0.0'",
    );
    write(
        dir,
        "util/alunan.toml",
        "[package]\nname='util'\nversion='1.0.0'",
    );
    let dirty = "pub fn    answer() -> Int { 42 }";
    let main = "mod shared; fn    main() -> Int { 0 }";
    write(dir, "app/src/main.alu", main);
    write(dir, "app/src/lib.alu", "mod   shared;");
    write(dir, "app/src/shared/mod.alu", dirty);
    write(dir, "app/src/bin/tool.alu", "fn    main() -> Int { 0 }");
    write(dir, "other/src/lib.alu", dirty);
    write(dir, "util/src/lib.alu", dirty);
    write(dir, "app/src/unrelated.alu", dirty);
    write(
        dir,
        "app/tests/matcher.alu",
        "fn    testHit() -> Bool { true }",
    );
    write(dir, "app/tests/data/input.alu", dirty);

    let app = dir.join("app").canonicalize().unwrap();
    let out = invoke(&app, &["fmt", "--check"], 1);
    let paths = String::from_utf8(out.stdout).unwrap();
    let paths = paths
        .lines()
        .map(|p| Path::new(p).strip_prefix(&app).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            "src/bin/tool.alu",
            "src/lib.alu",
            "src/main.alu",
            "src/shared/mod.alu",
            "tests/matcher.alu"
        ]
        .map(Path::new)
    );
    assert_eq!(read(&app, "src/main.alu"), main);
    invoke(&app, &["fmt", "src/main.alu"], 0);
    assert_eq!(read(&app, "src/shared/mod.alu"), dirty);
    invoke(&app.join("src"), &["fmt"], 0);
    assert_eq!(
        read(&app, "tests/matcher.alu"),
        "fn testHit() -> Bool { true }"
    );
    assert_eq!(read(&app, "tests/data/input.alu"), dirty);
    invoke(dir, &["fmt", "-p", "app", "--check"], 0);
    assert_eq!(read(dir, "other/src/lib.alu"), dirty);
    assert!(!dir.join("alunan.lock").exists());
    write(dir, "alunan.lock", "leave unchanged");
    invoke(dir, &["fmt", "--package", "other"], 0);
    invoke(&app, &["fmt", "--workspace", "--check"], 0);
    write(dir, "app/src/main.alu", main);
    write(dir, "other/src/lib.alu", dirty);
    invoke(&app, &["fmt", "--workspace"], 0);
    assert_ne!(read(&app, "src/main.alu"), main);
    assert_ne!(read(dir, "other/src/lib.alu"), dirty);
    for file in ["util/src/lib.alu", "app/src/unrelated.alu"] {
        assert_eq!(read(dir, file), dirty);
    }
    assert_eq!(read(dir, "alunan.lock"), "leave unchanged");
}

#[test]
fn package_modules_cannot_redirect_writes_outside_the_package() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(dir, "alunan.toml", "[package]\nname='app'\nversion='1.0.0'");
    write(dir, "src/lib.alu", "mod shared;");
    let dirty = "pub fn    answer() -> Int { 42 }";
    write(dir, "outside/mod.alu", dirty);
    std::os::unix::fs::symlink("../outside", dir.join("src/shared")).unwrap();
    invoke(dir, &["fmt"], 2);
    assert_eq!(read(dir, "outside/mod.alu"), dirty);
}

#[test]
fn guarded_moves_and_lint_expectations_keep_their_meaning() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let src = r#"fn    same(n: usize) -> Bool {
  // lint-expect alunan/self_comparison because this is the control case
  n==n
}
fn main() -> Int {
  let hit=findText("café","é");
  if let Some(text)=&hit && bytes(text).len()==2 {
    let Some(again)=move hit else {return 1;};
    if same(bytes(again).len()) {return 0;}
  }
  2
}"#;
    write(dir, "control.alu", src);
    let run = || {
        let lint = invoke(dir, &["lint", "control.alu"], 0);
        assert!(lint.stderr.is_empty(), "{lint:?}");
        invoke(dir, &["run", "control.alu"], 0);
    };
    run();
    invoke(dir, &["fmt", "control.alu"], 0);
    invoke(dir, &["fmt", "--check", "control.alu"], 0);
    run();
    let formatted = read(dir, "control.alu");
    assert_ne!(formatted, src);
    assert!(
        formatted
            .contains("// lint-expect alunan/self_comparison because this is the control case")
    );
}

#[test]
fn field_shorthand_trailing_commas_and_integer_ranges_keep_the_same_generated_c() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let src = r#"struct Label implements Copy{text:&str}
fn label(text:&str,)->Label from text{Label{text,}}
fn main()->Int{
let item=label("café",);
match bytes(item.text).len(){1..=4=>1,5=>0,_=>2,}
}"#;
    write(dir, "label.alu", src);
    let before = invoke(dir, &["dump-c", "label.alu"], 0).stdout;
    invoke(dir, &["fmt", "label.alu"], 0);
    let formatted = read(dir, "label.alu");
    assert!(formatted.contains("Label { text, }"));
    assert!(formatted.contains("1..=4 => 1"));
    invoke(dir, &["fmt", "--check", "label.alu"], 0);
    assert!(invoke(dir, &["dump-c", "label.alu"], 0).stdout == before);
    invoke(dir, &["run", "label.alu"], 0);
}

#[test]
fn grep_selects_the_same_lines_after_formatting() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let grep = include_str!("../examples/grep.alu").replace("fn main", "fn    main");
    write(dir, "grep.alu", &grep);
    write(dir, "input", "quiet\nbark\nark ark\noak\n");
    let run = || {
        let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir(dir)
            .env("HOME", dir)
            .args(["run", "grep.alu", "--", "ark"])
            .stdin(fs::File::open(dir.join("input")).unwrap())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"bark\nark ark\n");
    };
    run();
    invoke(dir, &["fmt", "grep.alu"], 0);
    assert!(read(dir, "grep.alu") != grep);
    invoke(dir, &["fmt", "--check", "grep.alu"], 0);
    run();
}

#[test]
fn websocket_library_still_checks_after_formatting_its_frames_module() {
    let temp = tempfile::tempdir().unwrap();
    let dir = &temp.path().join("websocket");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for package in ["base64", "handshake-digest", "runtime"] {
        let source = examples.join(package);
        let dest = temp.path().join(package);
        for file in ["alunan.toml", "src/lib.alu"] {
            write(&dest, file, &read(&source, file));
        }
    }
    let example = examples.join("websocket");
    for file in ["alunan.toml", "src/lib.alu", "src/handshake.alu"] {
        write(dir, file, &read(&example, file));
    }
    let frames =
        include_str!("../examples/websocket/src/frames.alu").replace("fn payload", "fn    payload");
    write(dir, "src/frames.alu", &frames);
    invoke(dir, &["check"], 0);
    invoke(dir, &["fmt", "src/frames.alu"], 0);
    let formatted = read(dir, "src/frames.alu");
    assert!(formatted != frames);
    assert!(formatted.contains(r#"b"\x03\xe8""#));
    invoke(dir, &["fmt", "--check", "src/frames.alu"], 0);
    invoke(dir, &["check", "--locked"], 0);
}

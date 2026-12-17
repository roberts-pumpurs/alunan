use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn package(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("alunan.toml"),
        "[package]\nname='fields'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/main.alu"), source).unwrap();
    dir
}

fn alunan(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn empty_fields_and_byte_offsets_agree_in_both_engines() {
    let dir = package(include_str!("library/byte-fields.alu"));
    let path = dir.path();
    let check = alunan(path, &["check"]);
    assert!(check.status.success(), "{check:?}");
    let interpreted = alunan(path, &["run", "--locked"]);
    assert!(interpreted.status.success(), "{interpreted:?}");
    let expected: &[&[u8]] = &[
        b"\n",
        b"\n a \n\n\t\xff \n\n",
        b"x\x00 y\nlast\n",
        b"\n",
        b"\n",
        b"\xff \xc2\xa0\n",
        b"y\n",
    ];
    assert_eq!(interpreted.stdout, expected.concat());
    let build = alunan(path, &["build", "--locked", "-o", "native"]);
    assert!(build.status.success(), "{build:?}");
    let native = Command::new(path.join("native")).output().unwrap();
    assert_eq!(native, interpreted);
}

#[test]
fn callers_must_prove_the_start_and_keep_the_borrow_alive() {
    for (source, reason) in [
        (
            r#"
        fn bad(data: Bytes, start: usize) -> usize {
            core::bytes::fieldEnd(data, start, b',')
        }"#,
            "cannot prove the required count bound",
        ),
        (
            r#"
        fn bad(data: Bytes, start: usize) -> usize {
            core::bytes::trimAsciiEnd(data, start)
        }"#,
            "cannot prove the required count bound",
        ),
        (
            r#"
        fn bad(data: Bytes) -> u8 {
            let end = core::bytes::fieldEnd(data, 0, b',');
            data[end]
        }"#,
            "cannot prove the byte index is below the slice length",
        ),
        (
            r#"
        fn bad() -> usize {
            let mut buf = [b'x'; 2];
            let field = core::bytes::splitField(&buf[0..2], b',');
            buf[0] = b'y';
            field.len()
        }"#,
            "invalidate borrowed bytes",
        ),
        (
            r#"
        fn bad() -> usize {
            let mut buf = [b'x'; 2];
            let view = core::bytes::trimAscii(&buf[0..2]);
            buf[1] = b'y';
            view.len()
        }"#,
            "invalidate borrowed bytes",
        ),
    ] {
        let dir = package(&format!("{source}\nfn main() -> Int {{ 0 }}"));
        for action in ["check", "run", "build"] {
            let output = alunan(dir.path(), &[action]);
            let error = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(2), "{action} {source}: {error}");
            assert!(error.contains(reason), "{action} {source}: {error}");
        }
    }
}

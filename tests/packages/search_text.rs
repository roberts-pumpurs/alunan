use super::{Command, err, manifest, ok, setup, write};

fn package(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "alunan.toml", &manifest("app"));
    write(dir.path(), "src/main.alu", source);
    dir
}

fn field_package(dir: &std::path::Path) {
    write(
        dir,
        "byte-fields/alunan.toml",
        include_str!("../../examples/byte-fields/alunan.toml"),
    );
    write(
        dir,
        "byte-fields/src/lib.alu",
        include_str!("../../examples/byte-fields/src/lib.alu"),
    );
}

fn field_caller(source: &str) -> tempfile::TempDir {
    let dir = package(source);
    field_package(dir.path());
    write(
        dir.path(),
        "alunan.toml",
        &(manifest("app") + "[dependencies]\nbyte_fields={path='byte-fields'}\n"),
    );
    dir
}

fn compare_engines(dir: &std::path::Path) {
    ok(dir, &["check", "-p", "app"]);
    let run = ok(dir, &["run", "--locked", "-p", "app"]);
    ok(dir, &["build", "--locked", "-p", "app", "-o", "search"]);
    assert_eq!(Command::new(dir.join("search")).output().unwrap(), run);
}

#[test]
fn native_output_preserves_empty_fields_and_raw_bytes() {
    let dir = field_caller(include_str!("../library/byte-fields.alu"));
    let output = ok(dir.path(), &["run"]);
    let expected: &[&[u8]] = &[
        b"\n",
        b"\n a \n\n\t\xff \n\n",
        b"x\x00 y\nlast\n",
        b"\n",
        b"\n",
        b"\xff \xc2\xa0\n",
        b"y\n",
    ];
    assert_eq!(output.stdout, expected.concat());
}

#[test]
fn callers_must_prove_the_start_and_keep_the_borrow_alive() {
    for (source, reason) in [
        (
            r#"
        fn bad(data: Bytes, start: usize) -> usize {
            byte_fields::fieldEnd(data, start, b',')
        }"#,
            "cannot prove the required count bound",
        ),
        (
            r#"
        fn bad(data: Bytes, start: usize) -> usize {
            byte_fields::trimAsciiEnd(data, start)
        }"#,
            "cannot prove the required count bound",
        ),
        (
            r#"
        fn bad(data: Bytes) -> u8 {
            let end = byte_fields::fieldEnd(data, 0, b',');
            data[end]
        }"#,
            "cannot prove the byte index is below the slice length",
        ),
        (
            r#"
        fn bad() -> usize {
            let mut buf = [b'x'; 2];
            let field = byte_fields::splitField(&buf[0..2], b',');
            buf[0] = b'y';
            field.len()
        }"#,
            "invalidate borrowed bytes",
        ),
        (
            r#"
        fn bad() -> usize {
            let mut buf = [b'x'; 2];
            let view = byte_fields::trimAscii(&buf[0..2]);
            buf[1] = b'y';
            view.len()
        }"#,
            "invalidate borrowed bytes",
        ),
    ] {
        let dir = field_caller(&format!("{source}\nfn main() -> Int {{ 0 }}"));
        for action in ["check", "run", "build"] {
            err(dir.path(), &[action], reason);
        }
    }
}

#[test]
fn short_destinations_stay_intact_and_successive_matches_reuse_the_same_buffer() {
    let dir = package(include_str!("../library/match-format.alu"));
    compare_engines(dir.path());
}

#[test]
fn written_length_is_a_slice_end_but_not_a_valid_index() {
    let dir = package(
        r#"use core::fmt::formatMatchInto;
fn main() -> Int {
    let mut out = [0u8; 4];
    match formatMatchInto(b"", 0, b"", &mut out) {
        Ok(n) => { out[n] = 0u8; },
        Err(_) => { return 1; },
    };
    0
}"#,
    );
    for action in ["check", "run", "build"] {
        err(dir.path(), &[action], "cannot prove the byte index");
    }
}

#[test]
fn search_fields_cross_a_package_boundary_and_reuse_output() {
    let tmp = setup();
    let dir = tmp.path();
    field_package(dir);
    let fields = "byte_fields={path='../byte-fields'}\n";
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared") + "[dependencies]\n" + fields),
    );
    write(
        dir,
        "app/alunan.toml",
        &(manifest("app") + "[dependencies]\napi={path='../shared',package='shared'}\n" + fields),
    );
    let library = include_str!("search-match.alu");
    let app = include_str!("search-text.alu");
    write(dir, "shared/src/lib.alu", library);
    write(dir, "app/src/main.alu", app);
    compare_engines(dir);

    let early = app.replace(
        "let correct =",
        r#"discard render(b"next", input, Match { line, start, end }, &mut out);
        let correct ="#,
    );
    write(dir, "app/src/main.alu", &early);
    let check = &["check", "--locked", "-p", "app"];
    err(dir, check, "invalidate borrowed bytes");

    write(dir, "app/src/main.alu", app);
    write(
        dir,
        "shared/src/lib.alu",
        &library.replace(" || end > input.len()", ""),
    );
    err(dir, check, "cannot prove the slice range");
}

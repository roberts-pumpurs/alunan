use std::{fs, process::Command};

const ALUNAN: &str = env!("CARGO_BIN_EXE_alunan");

fn execute(source: &str, expected: &[u8]) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.alu");
    fs::write(&file, source).unwrap();
    let interpreted = Command::new(ALUNAN).arg("run").arg(&file).output().unwrap();
    assert!(interpreted.status.success(), "{interpreted:?}");
    assert_eq!(interpreted.stdout, expected);
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        let exe = dir.path().join("native");
        let build = Command::new(ALUNAN)
            .arg("build")
            .arg(&file)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        assert_eq!(Command::new(exe).output().unwrap(), interpreted);
    }
}

#[test]
fn every_two_byte_payload_agrees_with_valid_close() {
    let frames = include_str!("../examples/websocket/src/frames.alu");
    let reference =
        &frames[frames.find("fn readShort(").unwrap()..frames.find("fn readLength(").unwrap()];
    let (prefix, _) = reference.split_once("    if n >= 3000").unwrap();
    let (_, checks) = prefix.split_once("fn validClose").unwrap();
    execute(
        &format!(
            r#"{reference}
fn proposed{checks}
    match n {{
        1000..1004 => true,
        1007..=1014 => true,
        3000..5000 => true,
        _ => false,
    }}
}}
fn main() -> Int {{
    let mut data = [0u8; 2];
    let mut n = 0;
    while n < 65536 {{
        data[0] = lowByte(shiftRight(n, 8));
        data[1] = lowByte(n);
        if validClose(&data[0..2]) != proposed(&data[0..2]) {{ return 1; }}
        n += 1;
    }}
    0
}}
"#
        ),
        b"",
    );
}

#[test]
fn byte_literals_signed_ranges_and_effects_agree_in_both_backends() {
    execute(
        r#"
use std::io::*;
fn input() -> usize needs Stdout {
    discard Stdout.line(b"input");
    10
}
fn body(label: Bytes) -> Int needs Stdout {
    discard Stdout.line(label);
    0
}
fn signed(n: i64) -> usize {
    match n {
        -9223372036854775808i64 => 1,
        -2..=2 => 2,
        -9223372036854775807..-2 => 3,
        3..=9223372036854775807 => 4,
    }
}
fn classify(c: u8) -> Bool {
    match c { 0u8 => true, b'A' => true, 0xFFu8 => true, _ => false }
}
fn main() -> Int needs Stdout {
    let mut i = 0;
    while i < 256 {
        let c = lowByte(i);
        if classify(c) != (i == 0 || i == 65 || i == 255) { return 1; }
        i += 1;
    }
    if signed(-9223372036854775808i64) != 1 || signed(-3) != 3 { return 2; }
    if signed(-2) != 2 || signed(0) != 2 || signed(2) != 2 || signed(3) != 4 { return 3; }
    match input() {
        0 => body(b"zero"),
        8..16 => body(b"selected"),
        _ => body(b"other"),
    }
}
"#,
        b"input\nselected\n",
    );
}

#[test]
fn word_coverage_and_fallback_proofs_follow_the_target_in_either_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("width.alu");
    let narrow = "wasm32-wasip2";
    let wide = "aarch64-apple-darwin";
    for (source, error32, error64) in [
        (
            "fn f(n: usize) -> usize { match n { 0..=4294967295 => 1 } }",
            None,
            Some("missing usize value 4294967296"),
        ),
        (
            "fn f(n: usize) -> u32 { match n { 32..=4294967295 => 0u32, _ => shiftLeft(1u32, n) } }",
            None,
            Some("cannot prove the shift"),
        ),
        (
            "fn f(n: Int) -> Int { match n { -2147483648..=2147483647 => 0 } }",
            None,
            Some("missing Int value -9223372036854775808"),
        ),
        (
            "fn f(n: Int) -> Int { match n { 2147483648 => 1, _ => 0 } }",
            Some("does not fit Int on wasm32-wasip2, expected -2147483648..=2147483647"),
            None,
        ),
        (
            "fn f(n: usize) -> usize { match n { 0..4294967296 => 1, _ => 0 } }",
            Some("does not fit usize on wasm32-wasip2"),
            None,
        ),
        (
            "fn f(n: u64) -> usize { match n { 4294967296..=18446744073709551615u64 => 1, 0..4294967296 => 0 } }",
            None,
            None,
        ),
    ] {
        fs::write(&file, source).unwrap();
        for (target, error) in [
            (narrow, error32),
            (wide, error64),
            (wide, error64),
            (narrow, error32),
        ] {
            let out = Command::new(ALUNAN)
                .args(["check", "--target", target])
                .arg(&file)
                .output()
                .unwrap();
            assert_eq!(
                out.status.success(),
                error.is_none(),
                "{source} on {target}: {out:?}"
            );
            if let Some(message) = error {
                assert!(
                    String::from_utf8_lossy(&out.stderr).contains(message),
                    "{out:?}"
                );
            }
        }
    }
}

#[test]
fn only_an_excluded_single_value_between_ranges_gets_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("gap.alu");
    for (first, second, note) in [
        ("128u8..=255u8", "0u8..127u8", true),
        ("0u8..=126u8", "128u8..=255u8", false),
        ("0u8..126u8", "128u8..=255u8", false),
        ("0u8..127u8", "128u8", false),
    ] {
        fs::write(&file, format!("fn f(n: u8) -> Bool {{ match n {{ {first} => true, {second} => true, _ => false }} }}")).unwrap();
        let out = Command::new(ALUNAN)
            .arg("check")
            .arg(&file)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).contains("127 reaches `_`"),
            note,
            "{out:?}"
        );
    }
}

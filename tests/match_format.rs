use std::{fs, process::Command};

const ALUNAN: &str = env!("CARGO_BIN_EXE_alunan");

fn package(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("alunan.toml"),
        "[package]\nname='matches'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/main.alu"), source).unwrap();
    dir
}

#[test]
fn short_destinations_stay_intact_and_successive_matches_reuse_the_same_buffer() {
    let dir = package(include_str!("library/match-format.alu"));
    let invoke = |args: &[&str]| {
        let out = Command::new(ALUNAN)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
        out
    };
    invoke(&["check"]);
    let interpreted = invoke(&["run", "--locked"]);
    assert_eq!(
        interpreted.stdout,
        b"\xff:f:18446744073709551615:\x80\0\n\n:0:\nsrc:10:hit\n"
    );
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        invoke(&["build", "--locked", "-o", "native"]);
        let native = Command::new(dir.path().join("native")).output().unwrap();
        assert_eq!(native, interpreted);
    }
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
        let out = Command::new(ALUNAN)
            .current_dir(dir.path())
            .arg(action)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{action} {out:?}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains("cannot prove the byte index") && error.contains("out[n]"),
            "{action} {error}"
        );
    }
}

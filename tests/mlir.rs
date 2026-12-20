use std::{fs, process::Command};

const ALUNAN: &str = env!("CARGO_BIN_EXE_alunan");

#[test]
fn checking_precedes_translation_and_failed_translation_preserves_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("scan.alu");
    let output = dir.path().join("scan");
    fs::write(&output, "previous build").unwrap();
    let build = || {
        Command::new(ALUNAN)
            .current_dir(dir.path())
            .env("PATH", dir.path())
            .args(["build", "--backend", "mlir", "scan.alu", "-o", "scan"])
            .output()
            .unwrap()
    };

    let scan = include_str!("../scripts/mlir/scalar/fixtures/dynamic-slices.alu");
    fs::write(&source, scan.replace("argv[1]", "argv[2]")).unwrap();
    let rejected = build();
    assert_eq!(rejected.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("cannot prove"));
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous build");

    fs::write(&source, scan).unwrap();
    let missing = build();
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("requires mlir-translate"));
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous build");
}

#[test]
fn explicit_backend_is_not_an_application_argument() {
    for args in [
        &["run", "examples/grep.alu", "--backend", "unknown"][..],
        &["build", "--backend", "unknown", "examples/grep.alu"],
    ] {
        let out = Command::new(ALUNAN).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("expected --backend"));
    }
}

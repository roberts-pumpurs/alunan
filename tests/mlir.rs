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
    let expected = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "alunan-opt"
    } else {
        "LLVM object generation is unavailable"
    };
    assert!(String::from_utf8_lossy(&missing.stderr).contains(expected));
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous build");
}

#[test]
fn thumb_build_requires_mlir_before_linking_firmware() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("dma.alu"),
        include_str!("../examples/weather/dma.alu"),
    )
    .unwrap();
    let build = Command::new(ALUNAN)
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .args([
            "build",
            "--target",
            "thumbv6m-none-eabi",
            "dma.alu",
            "-o",
            "firmware",
        ])
        .output()
        .unwrap();
    assert_eq!(build.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&build.stderr).contains("alunan-opt"),
        "{build:?}"
    );
    assert!(!dir.path().join("firmware").exists());
}

#[test]
fn unsupported_targets_preserve_the_output_without_falling_back_to_c() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("command");
    fs::write(&output, "previous build").unwrap();
    fs::write(dir.path().join("main.alu"), "fn main() -> Int { 0 }").unwrap();
    for target in ["x86_64-unknown-linux-gnu", "wasm32-wasip2"] {
        let result = Command::new(ALUNAN)
            .current_dir(dir.path())
            .args(["build", "--backend", "mlir", "--target", target])
            .args(["main.alu", "-o", "command"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&result.stderr).contains(&format!(
            "LLVM object generation is unavailable for {target}"
        )));
        assert_eq!(fs::read_to_string(&output).unwrap(), "previous build");
    }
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

#[cfg(feature = "mlir-only")]
#[test]
fn release_never_selects_a_comparison_backend() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("main.alu"), "fn main() -> Int { 0 }").unwrap();
    for (flag, value, reason) in [
        ("--backend", "c", "only builds with MLIR"),
        ("--backend", "llvm", "only builds with MLIR"),
        (
            "--target",
            "wasm32-wasip2",
            "LLVM object generation is unavailable",
        ),
    ] {
        let out = Command::new(ALUNAN)
            .current_dir(dir.path())
            .args(["build", flag, value, "main.alu", "-o", "command"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
        assert!(!dir.path().join("command").exists());
    }
}

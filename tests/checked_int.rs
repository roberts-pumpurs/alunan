use std::process::Command;

const ALUNAN: &str = env!("CARGO_BIN_EXE_alunan");
const SOURCE: &str = "tests/programs/checked-int.alu";

#[test]
fn guarded_status_and_signed_limit_agree_in_both_engines() {
    let interpreted = Command::new(ALUNAN).args(["run", SOURCE]).output().unwrap();
    assert!(interpreted.status.success(), "{interpreted:?}");

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("checked-int");
        let build = Command::new(ALUNAN)
            .args(["build", SOURCE, "-o"])
            .arg(&exe)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        assert_eq!(Command::new(exe).output().unwrap(), interpreted);
    }
}

#[test]
fn native_conversion_adds_no_branch_to_the_status_guard() {
    let dump = Command::new(ALUNAN)
        .args(["dump-c", SOURCE])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = String::from_utf8(dump.stdout).unwrap();
    let (_, body) = c.split_once("// exitStatus at line").unwrap();
    let (body, _) = body.split_once("\n}").unwrap();
    assert_eq!(body.matches("if (").count(), 1, "{body}");
    assert!(!body.contains('?'), "{body}");
}

#[test]
fn lean_rejects_the_conversion_without_exporting_a_partial_graph() {
    let dump = Command::new(ALUNAN)
        .args(["dump-lean", SOURCE, "--item", "exitStatus"])
        .output()
        .unwrap();
    assert!(!dump.status.success() && dump.stdout.is_empty(), "{dump:?}");
    assert!(
        String::from_utf8_lossy(&dump.stderr).contains("numeric conversions"),
        "{dump:?}"
    );
}

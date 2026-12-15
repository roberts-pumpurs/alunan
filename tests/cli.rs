use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn host_preserves_bytes_and_reports_match_status() {
    for (input, expected, code) in [
        (
            &b"oak\nbark\r\nark\0\xff\nark ark\nark"[..],
            &b"bark\r\nark\0\xff\nark ark\nark\n"[..],
            0,
        ),
        (b"quiet\n", b"", 1),
        (b"", b"", 1),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .args(["run", "examples/line.alu", "ark"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(code), "{:?}", result.stderr);
        assert_eq!(result.stdout, expected);
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn check_and_run_reject_the_same_write_before_execution() {
    let path = std::env::temp_dir().join(format!("alunan-{}-undeclared.alu", std::process::id()));
    std::fs::write(&path, "// café\nfn report(a: Bytes,b: Bytes) -> Result<Bool,WriteError> { Output.line(a)? Ok(true) }").unwrap();
    let invoke = |verb: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alunan"));
        cmd.arg(verb).arg(&path);
        if verb == "run" {
            cmd.arg("ark");
        }
        cmd.output().unwrap()
    };
    let check = invoke("check");
    let run = invoke("run");
    std::fs::remove_file(path).unwrap();
    for result in [&check, &run] {
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
    assert_eq!(check.stderr, run.stderr);
    let diagnostic = String::from_utf8(check.stderr).unwrap();
    assert!(diagnostic.contains("Output.line requires Output"));
    assert!(diagnostic.contains("report does not declare Output"));
    assert!(diagnostic.contains(".alu:2:"));
}

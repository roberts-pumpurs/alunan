use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn xcrun(args: &[&str]) -> Result<String, String> {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .ok_or("native builds require Apple's command line tools. Run xcode-select --install")?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn build(c: &str, output: &Path, trace: bool) -> Result<(), String> {
    let clang = xcrun(&["--find", "clang"])?;
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"])?;
    if trace {
        eprintln!("{}", xcrun(&["clang", "--version"])?);
        eprintln!(
            "macOS SDK {} at {sdk}",
            xcrun(&["--sdk", "macosx", "--show-sdk-version"])?
        );
    }
    let mut child = Command::new(clang)
        .args(["-isysroot", &sdk, "-std=c11", "-O2", "-x", "c", "-", "-o"])
        .arg(output)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start Clang: {e}"))?;
    let sent = child.stdin.take().unwrap().write_all(c.as_bytes());
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("native build failed with {status}"));
    }
    sent.map_err(|e| e.to_string())
}

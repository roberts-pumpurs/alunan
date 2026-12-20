use super::*;
use std::{fs, path::Path, process::Command};

fn run(command: &mut Command, trace: bool) -> Result<(), String> {
    if trace {
        eprintln!("{command:?}");
    }
    let output = command
        .output()
        .map_err(|e| format!("cannot execute {command:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{command:?} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

pub fn link(
    program: &Program,
    exe: &Path,
    trace: bool,
    archive: Option<&Path>,
) -> Result<(), String> {
    use crate::adr_0040_compiler_distribution::xcrun;
    let board = current().backend == Backend::Thumb;
    if !board
        && !(current().backend == Backend::Darwin
            && cfg!(all(target_os = "macos", target_arch = "aarch64")))
    {
        return Err(format!(
            "LLVM object generation is unavailable for {}",
            current().name
        ));
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = |name: &str| dir.path().join(name);
    let mut input = file("command.ll");
    fs::write(&input, emit(program)?).map_err(|e| e.to_string())?;
    if !board {
        let mut link = Command::new("llvm-link");
        link.arg(&input).arg("--only-needed");
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        for (name, ir) in [
            (
                "runtime.ll",
                include_str!(concat!(env!("OUT_DIR"), "/runtime.ll")),
            ),
            (
                "managed.ll",
                include_str!(concat!(env!("OUT_DIR"), "/managed.ll")),
            ),
            (
                "platform.ll",
                include_str!(concat!(env!("OUT_DIR"), "/platform.ll")),
            ),
            (
                "network.ll",
                include_str!(concat!(env!("OUT_DIR"), "/network.ll")),
            ),
        ] {
            let path = file(name);
            fs::write(&path, ir).map_err(|e| e.to_string())?;
            link.arg(path);
        }
        input = file("linked.bc");
        run(link.arg("-o").arg(&input), trace)?;
    }
    let mut opt = Command::new("opt");
    if board {
        // The small board HAL passes state through nested callbacks. Inlining
        // exposes their fixed targets and keeps the foreground instruction bound.
        opt.args([
            "-passes=verify,default<O2>,verify",
            "-inline-threshold=1000",
        ]);
    } else {
        opt.args([
            "-passes=verify,internalize,globaldce,default<O2>,verify",
            "-internalize-public-api-list=main",
        ]);
    }
    let optimized = file("optimized.bc");
    run(opt.arg(input).arg("-o").arg(&optimized), trace)?;
    let obj = file("command.o");
    let mut llc = Command::new("llc");
    if board {
        llc.args([
            "-mtriple=thumbv6m-none-eabi",
            "-mcpu=cortex-m0",
            "-function-sections",
            "-stack-size-section",
        ]);
    } else {
        llc.arg("-relocation-model=pic");
    }
    run(
        llc.args(["-O2", "-filetype=obj"])
            .arg(optimized)
            .arg("-o")
            .arg(&obj),
        trace,
    )?;
    if board {
        return thumb::link(&obj, exe, trace);
    }
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"])?;
    let version = xcrun(&["--sdk", "macosx", "--show-sdk-version"])?;
    if trace {
        eprintln!("macOS SDK {version} at {sdk}");
    }
    let mut ld = Command::new(xcrun(&["--find", "ld"])?);
    run(
        ld.args([
            "-arch",
            "arm64",
            "-platform_version",
            "macos",
            &version,
            &version,
            "-syslibroot",
            &sdk,
            "-dead_strip",
        ])
        .arg(obj)
        .args(archive)
        .arg("-lSystem")
        .arg("-o")
        .arg(exe),
        trace,
    )
}

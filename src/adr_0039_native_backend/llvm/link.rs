use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const MLIR_TOOLS: &[&str] = &["alunan-opt", "mlir-translate", "llvm-link", "opt", "llc"];

// Resolve the whole toolchain together. A partial installation must never
// pick up a different LLVM version from PATH.
pub fn tool_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|e| format!("cannot locate compiler: {e}"))?;
    if let Some(bin) = exe.parent().filter(|dir| dir.ends_with("bin")) {
        return Ok(bin.with_file_name("libexec").join("alunan"));
    }
    // Cargo places development binaries in debug/ or release/.
    Ok(PathBuf::new())
}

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
    lowering: Lowering<'_>,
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
    let tools = tool_dir()?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = |name: &str| dir.path().join(name);
    let output = generate(program, lowering)?;
    let mlir = output.application.is_some();
    let mut input = file("command.ll");
    fs::write(&input, output.support).map_err(|e| e.to_string())?;
    if let Some(app) = output.application {
        let source = file("app.mlir");
        fs::write(&source, app).map_err(|e| e.to_string())?;
        let lowered = file("lowered.mlir");
        run(
            Command::new(tools.join("alunan-opt"))
                .arg(source)
                .args(["--alunan-to-llvm", "--mlir-print-debuginfo", "-o"])
                .arg(&lowered),
            trace,
        )?;
        run(
            Command::new(tools.join("mlir-translate"))
                .arg("--mlir-to-llvmir")
                .arg(lowered)
                .arg("-o")
                .arg(file("app.ll")),
            trace,
        )?;
    }
    if mlir || !board {
        let mut link = Command::new(tools.join("llvm-link"));
        link.arg(&input);
        if mlir {
            link.arg(file("app.ll"));
        }
        link.arg("--only-needed");
        if !board {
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
                    "network.ll",
                    include_str!(concat!(env!("OUT_DIR"), "/network.ll")),
                ),
                // --only-needed sees both providers before their shared stop flag.
                (
                    "platform.ll",
                    include_str!(concat!(env!("OUT_DIR"), "/platform.ll")),
                ),
            ] {
                let path = file(name);
                fs::write(&path, ir).map_err(|e| e.to_string())?;
                link.arg(path);
            }
        }
        input = file("linked.bc");
        run(link.arg("-o").arg(&input), trace)?;
    }
    let mut opt = Command::new(tools.join("opt"));
    if board {
        // The small board HAL passes state through nested callbacks. Inlining
        // exposes their fixed targets and keeps the foreground instruction bound.
        if mlir {
            // Cross-module calls include callbacks in both directions. Keep only
            // the reset vector, startup and late EABI memory calls external.
            opt.args([
                "-passes=verify,internalize,globaldce,default<O2>,verify",
                "-internalize-public-api-list=vectors,_start,__aeabi_memclr,__aeabi_memclr4,__aeabi_memclr8,__aeabi_memcpy,__aeabi_memcpy4,__aeabi_memcpy8",
            ]);
        } else {
            opt.arg("-passes=verify,default<O2>,verify");
        }
        opt.arg("-inline-threshold=1000");
    } else {
        opt.args([
            "-passes=verify,internalize,globaldce,default<O2>,verify",
            "-internalize-public-api-list=main",
        ]);
    }
    let optimized = file("optimized.bc");
    run(opt.arg(input).arg("-o").arg(&optimized), trace)?;
    let obj = file("command.o");
    let mut llc = Command::new(tools.join("llc"));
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

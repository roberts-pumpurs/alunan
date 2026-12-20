mod cache;

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn xcrun(args: &[&str]) -> Result<String, String> {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .ok_or("xcrun requires Apple's command line tools with Clang and the macOS SDK. Run xcode-select --install")?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub struct Pending {
    entry: cache::Entry,
    version: String,
}

impl Pending {
    pub fn publish(self, exe: &Path) {
        let _ = self.entry.publish(exe, &self.version);
    }
}

pub fn build(
    c: &str,
    output: &Path,
    trace: bool,
    archive: Option<&crate::adr_0091_cargo_integration::Archive>,
) -> Result<(), String> {
    build_program(c, output, trace, archive, None).map(drop)
}

pub fn build_program(
    c: &str,
    output: &Path,
    trace: bool,
    archive: Option<&crate::adr_0091_cargo_integration::Archive>,
    source: Option<&Path>,
) -> Result<Option<Pending>, String> {
    use crate::adr_0069_compilation_targets::{Backend, current};
    let target = current();
    match target.backend {
        Backend::Darwin => {}
        Backend::Linux(abi) => {
            let abi = abi.zig();
            let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
            let src = temp.path().join("unit.c");
            std::fs::write(&src, c).map_err(|e| e.to_string())?;
            if trace {
                eprintln!("zig cc -target {abi}");
            }
            let status = Command::new("zig")
                .args([
                    "cc",
                    "-target",
                    abi,
                    "-D_GNU_SOURCE",
                    "-pthread",
                    "-std=c11",
                    "-O2",
                    "-g0",
                    "-fno-sanitize=undefined",
                ])
                .arg(src)
                .args(archive.map(|a| &a.path))
                .args(archive.filter(|a| a.native_std).map(|_| "-lunwind"))
                .arg("-o")
                .arg(output)
                .status()
                .map_err(|e| format!("{} requires zig cc in PATH: {e}", target.name))?;
            return if status.success() {
                Ok(None)
            } else {
                Err(format!("{} build failed with {status}", target.name))
            };
        }
        Backend::Thumb => {
            let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
            let src = dir.path().join("unit.c");
            let layout = dir.path().join("chip_a.ld");
            std::fs::write(&src, c).map_err(|e| e.to_string())?;
            std::fs::write(
                &layout,
                include_str!("adr_0071_host_environments/chip_a.ld"),
            )
            .map_err(|e| e.to_string())?;
            tool(
                Command::new("zig")
                    .args([
                        "cc",
                        "-target",
                        "thumb-freestanding-eabi",
                        "-mcpu=cortex_m0",
                        "-std=c11",
                        "-O2",
                        "-g0",
                        "-ffreestanding",
                        "-nostdlib",
                        "-fstack-size-section",
                        // The board loads words from flash, with no virtual memory pages.
                        "-Wl,-z,max-page-size=4",
                        "-T",
                    ])
                    .arg(layout)
                    .arg(src)
                    .arg("-o")
                    .arg(output),
                trace,
            )?;
            return crate::adr_0078_interrupts::verify(
                output,
                c.contains("\n#define ALU_IRQ\n"),
                trace,
            )
            .map(|()| None);
        }
        Backend::Wasi(version) => return component(c, output, version, trace).map(|()| None),
    }
    let clang = xcrun(&["--find", "clang"])?;
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"])?;
    let mut link = Command::new(clang);
    link.args(["-isysroot", &sdk, "-std=c11", "-O2", "-x", "c", "-"]);
    let entry = if let Some(archive) = archive {
        link.args(["-x", "none", "-Wl,-dead_strip"])
            .arg(&archive.path);
        None
    } else {
        source.and_then(|source| {
            cache::Entry::for_build(&mut link, Path::new(&sdk), source, output, c)
        })
    };
    let report = |version: &str| -> Result<(), String> {
        eprintln!("{version}");
        eprintln!(
            "macOS SDK {} at {sdk}",
            xcrun(&["--sdk", "macosx", "--show-sdk-version"])?
        );
        Ok(())
    };
    if let Some(version) = entry.as_ref().and_then(|entry| entry.restore(output)) {
        if trace {
            report(&version)?;
            eprintln!("reuse native executable");
        }
        return Ok(None);
    }
    let version = if trace {
        let version = xcrun(&["clang", "--version"])?;
        report(&version)?;
        Some(version)
    } else {
        entry
            .as_ref()
            .and_then(|_| xcrun(&["clang", "--version"]).ok())
    };
    let mut pending = entry
        .zip(version)
        .map(|(entry, version)| Pending { entry, version });
    if pending.is_some() {
        link.stderr(Stdio::piped());
    }
    let mut child = link
        .arg("-o")
        .arg(output)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start Clang: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let (sent, result) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(c.as_bytes()));
        let result = child.wait_with_output();
        (writer.join().unwrap(), result)
    });
    let result = result.map_err(|e| e.to_string())?;
    if !result.stderr.is_empty() {
        std::io::stderr()
            .write_all(&result.stderr)
            .map_err(|e| e.to_string())?;
        pending = None;
    }
    let status = result.status;
    if !status.success() {
        return Err(format!("native build failed with {status}"));
    }
    sent.map_err(|e| e.to_string())?;
    Ok(pending)
}

fn tool(cmd: &mut Command, trace: bool) -> Result<(), String> {
    if trace {
        eprintln!("{cmd:?}");
    }
    let name = cmd.get_program().to_string_lossy().to_string();
    let status = cmd
        .status()
        .map_err(|e| format!("cannot start {name}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name} failed with {status}"))
    }
}

fn component(c: &str, output: &Path, version: &str, trace: bool) -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path();
    let src = path.join("unit.c");
    let core = path.join("core.wasm");
    let wit = path.join("command.wit");
    let module = path.join("module.wasm");
    let world = match version {
        "0.2.12" => include_str!("adr_0071_host_environments/wasip2.wit"),
        "0.3.3" => include_str!("adr_0071_host_environments/wasip3.wit"),
        _ => return Err(format!("unsupported WASI world {version}")),
    };
    std::fs::write(&wit, world).map_err(|e| e.to_string())?;
    std::fs::write(&src, c).map_err(|e| e.to_string())?;
    tool(
        Command::new("zig")
            .args([
                "cc",
                "-target",
                "wasm32-freestanding",
                "-std=c11",
                "-O2",
                "-g0",
                "-ffreestanding",
                "-nostdlib",
                "-Wl,--no-entry",
                "-Wl,--export-memory",
            ])
            .arg(src)
            .arg("-o")
            .arg(&core),
        trace,
    )?;
    tool(
        Command::new("wasm-tools")
            .args(["component", "embed"])
            .arg(wit)
            .arg(core)
            .arg("-o")
            .arg(&module),
        trace,
    )?;
    tool(
        Command::new("wasm-tools")
            .args(["component", "new"])
            .arg(module)
            .arg("-o")
            .arg(output),
        trace,
    )?;
    let mut validator = Command::new("wasm-tools");
    validator.arg("validate");
    if version == "0.3.3" {
        validator.args(["-f", "cm-more-async-builtins"]);
    }
    tool(validator.arg(output), trace)
}

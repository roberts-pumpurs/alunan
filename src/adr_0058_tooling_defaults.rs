use crate::{
    adr_0000_first_compiler, adr_0039_native_backend as native,
    adr_0040_compiler_distribution as distribution,
    adr_0068_packages::{Graph, Root},
    adr_0069_compilation_targets as targets, adr_0091_cargo_integration as cargo,
    adr_0110_verification::{Command as Verify, Level, Plan},
    compiler,
    explicit::sources::{LoadedRoot, Sources},
};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

const USAGE: &str = "usage: alunan targets | check | build | run | explain --host | dump-ir | dump-lean --item NAME [--assume NAME] | dump-c [FILE | --workspace | -p PACKAGE] [--bin NAME] [--locked] [--target NAME] [-o OUTPUT] [--trace] [-- ARGS...]
       alunan verify [lock | prove NAME | explain NAME | extract NAME | explore NAME | replay TRACE | graph NAME --level protocol|trace|evidence] [--workspace | -p PACKAGE] [--locked] [--target NAME] [--json]";

#[derive(Default)]
struct Options {
    file: Option<PathBuf>,
    output: Option<PathBuf>,
    workspace: bool,
    package: Option<String>,
    bin: Option<String>,
    item: Option<String>,
    assumptions: Vec<String>,
    target: Option<String>,
    trace: bool,
    locked: bool,
    host: bool,
    json: bool,
    args: Vec<OsString>,
}

fn options(cmd: &str, args: &[OsString]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let flag = arg.to_str().ok_or(USAGE)?;
        match flag {
            "-p" | "--package" | "--bin" | "--target" => {
                let option = match flag {
                    "--bin" => &mut opts.bin,
                    "--target" => &mut opts.target,
                    _ => &mut opts.package,
                };
                let value = iter.next().and_then(|s| s.to_str()).ok_or(USAGE)?;
                if option.replace(value.into()).is_some() {
                    return Err(format!("repeated {flag}"));
                }
            }
            "--assume" if cmd == "dump-lean" => {
                opts.assumptions
                    .push(iter.next().and_then(|s| s.to_str()).ok_or(USAGE)?.into());
            }
            "--item" if cmd == "dump-lean" && opts.item.is_none() => {
                opts.item = Some(iter.next().and_then(|s| s.to_str()).ok_or(USAGE)?.into());
            }
            "--workspace" => opts.workspace = true,
            "--trace" if cmd == "build" || cmd == "check" => opts.trace = true,
            "--locked" => opts.locked = true,
            "--json" if cmd == "verify" => opts.json = true,
            "--host" if cmd == "explain" => opts.host = true,
            "-o" if cmd == "build" && opts.output.is_none() => {
                opts.output = Some(iter.next().ok_or(USAGE)?.into())
            }
            "--" if cmd == "run" => {
                opts.args.extend(iter.cloned());
                break;
            }
            _ if !flag.starts_with('-') && opts.file.is_none() => {
                opts.file = Some(arg.into());
                if cmd == "run"
                    && iter
                        .as_slice()
                        .first()
                        .is_none_or(|a| a != "--target" && a != "--")
                {
                    opts.args.extend(iter.cloned());
                    break;
                }
            }
            _ => return Err(USAGE.into()),
        }
    }
    if opts.file.is_some()
        && (opts.package.is_some() || opts.bin.is_some() || opts.workspace || opts.locked)
        || opts.package.is_some() && opts.workspace
        || cmd == "explain" && !opts.host
        || cmd == "dump-lean" && opts.item.is_none()
    {
        return Err(USAGE.into());
    }
    Ok(opts)
}

pub(crate) struct Checked {
    pub(crate) root: Root,
    pub(crate) sources: Sources,
    pub(crate) program: compiler::Program,
    bridge: Option<cargo::Bridge>,
}

fn check(
    cmd: &str,
    root: Root,
    graph: Option<&Graph>,
    opts: &Options,
    rust: Option<&cargo::Resolution>,
) -> Result<Checked, String> {
    let LoadedRoot {
        sources,
        declarations,
        visibility,
        bridge,
    } = Sources::load_root(&root, graph, rust.map(|r| &r.selection))?;
    let modules = visibility.modular;
    let cache = crate::adr_0038_cache_lifetime::Cache::for_source(&root.file);
    let program = compiler::compile_observed(
        declarations,
        visibility,
        opts.trace,
        cache.as_ref(),
        Some((&sources, cmd == "check")),
        |_, _| {},
    )
    .map_err(|e| {
        let msg = e.render_files(&sources);
        if targets::current().name == targets::NATIVE {
            msg
        } else {
            format!("target {}\n{msg}", targets::current().name)
        }
    })?;
    if !modules {
        crate::adr_0070_core_by_default::check_flat(&sources)?;
    }
    if root.binary.is_some()
        && program.command.is_none()
        && (graph.is_some() || !matches!(cmd, "check" | "dump-ir" | "dump-lean"))
    {
        return Err(format!(
            "{}: {}",
            root.file.display(),
            compiler::ENTRY_ERROR
        ));
    }
    Ok(Checked {
        bridge,
        root,
        sources,
        program,
    })
}

impl Checked {
    fn build(&self, name: &str, graph: Option<&Graph>, opts: &Options) -> Result<PathBuf, String> {
        let Checked {
            root,
            program,
            sources,
            bridge,
        } = self;
        let target = targets::current().name;
        let out = if let Some(output) = &opts.output {
            output.clone()
        } else if let Some(g) = &graph {
            let dir = g
                .root
                .join("target")
                .join(target)
                .join(&g.nodes[&root.package].name);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir.join(name)
        } else {
            Path::new("target").join(target).join(name)
        };
        if sources.contains(&out) {
            return Err("build output cannot replace the source file".into());
        }
        let c = native::emit(program, &sources.text)?;
        if opts.output.is_none()
            && let Some(parent) = out.parent()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let parent = out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stage = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let exe = stage.path().join(name);
        distribution::build(
            &c,
            &exe,
            opts.trace,
            bridge.as_ref().map(|b| b.archive.as_path()),
        )
        .map_err(|e| format!("target {target}: {e}"))?;
        match targets::current().backend {
            targets::Backend::Wasi(version) => crate::host::wasi::verify(program, &exe, version),
            targets::Backend::Darwin | targets::Backend::Linux(_) => {
                crate::host::linked::verify(program, &exe, targets::current())
            }
            targets::Backend::Thumb => Ok(()), // The firmware linker already checks the load map.
        }
        .map_err(|e| format!("target {target}: {e}"))?;
        std::fs::rename(&exe, &out)
            .map_err(|e| format!("cannot install {}: {e}", out.display()))?;
        Ok(out)
    }
}
fn output(text: &str) -> Result<(), String> {
    use std::io::{self, Write};
    match io::stdout().lock().write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("cannot write compiler output: {e}")),
    }
}

pub fn command() -> Result<u8, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let Some((cmd, args)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let cmd = cmd.to_str().ok_or(USAGE)?;
    if cmd == "targets" && args.is_empty() {
        output(&targets::list())?;
        return Ok(0);
    }
    if !matches!(
        cmd,
        "check" | "build" | "run" | "dump-c" | "dump-ir" | "dump-lean" | "explain" | "verify"
    ) {
        return Err(USAGE.into());
    }
    let (action, args) = if cmd == "verify" {
        match args.first().and_then(|a| a.to_str()) {
            Some("graph") => {
                let name = args.get(1).and_then(|a| a.to_str()).ok_or(USAGE)?;
                if args.get(2).is_none_or(|a| a != "--level") {
                    return Err(USAGE.into());
                }
                let action = match args.get(3).and_then(|a| a.to_str()) {
                    Some("protocol") => Verify::Graph(name, Level::Protocol),
                    Some("trace") => Verify::Graph(name, Level::Trace),
                    Some("evidence") => Verify::Evidence(name),
                    _ => return Err("expected graph level protocol, trace or evidence".into()),
                };
                (action, &args[4..])
            }
            Some("lock") => (Verify::Lock, &args[1..]),
            Some(op @ ("prove" | "explain" | "extract" | "explore" | "replay")) => {
                let name = args.get(1).and_then(|a| a.to_str()).ok_or(USAGE)?;
                let action = match op {
                    "prove" => Verify::Prove(name),
                    "explore" => Verify::Explore(name),
                    "replay" => Verify::Replay(name),
                    "explain" => Verify::Explain(name),
                    _ => Verify::Extract(name),
                };
                (action, &args[2..])
            }
            _ => (Verify::Suite, args),
        }
    } else {
        (Verify::Required, args)
    };
    let opts = options(cmd, args)?;
    if cmd == "verify"
        && (opts.file.is_some()
            || opts.bin.is_some()
            || action == Verify::Lock && opts.locked
            || opts.json && matches!(action, Verify::Lock | Verify::Extract(_)))
    {
        return Err(USAGE.into());
    }
    let target = opts.target.as_deref().unwrap_or(targets::NATIVE);
    targets::select(target)?;
    let (graph, mut roots) = if let Some(file) = &opts.file {
        (
            None,
            vec![Root {
                file: file.clone(),
                package: PathBuf::new(),
                binary: Some(
                    file.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                ),
            }],
        )
    } else {
        let graph = Graph::discover()?;
        let roots = graph.select(
            opts.workspace,
            opts.package.as_deref(),
            opts.bin.as_deref(),
            cmd == "run" || opts.output.is_some(),
        )?;
        (Some(graph), roots)
    };
    if (opts.output.is_some() || cmd.starts_with("dump-")) && roots.len() != 1 {
        return Err("select one root with --bin".into());
    }
    let selected = roots.len();
    let plan = graph
        .as_ref()
        .filter(|_| matches!(cmd, "check" | "build" | "run" | "verify"))
        .map(|g| Plan::new(g, &mut roots, action))
        .transpose()?;
    let resolution = if let Some(g) = &graph {
        let updates = match &plan {
            Some(plan) if action == Verify::Lock => Some(plan.locks(g)?),
            _ => None,
        };
        g.resolve(&roots, opts.locked, updates)?
    } else {
        Default::default()
    };
    let checked = roots
        .into_iter()
        .map(|r| {
            let resolved = resolution.rust.get(&r.file);
            check(cmd, r, graph.as_ref(), &opts, resolved)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let (Some(g), Some(plan)) = (&graph, &plan) {
        let code = plan.execute(g, &checked, &resolution, opts.json)?;
        if cmd == "verify" || code != 0 {
            return Ok(code);
        }
    }
    for unit in &checked[..selected] {
        let Checked {
            program,
            sources,
            root,
            bridge,
        } = unit;
        match cmd {
            "check" => {}
            "run" => {
                if matches!(targets::current().backend, targets::Backend::Wasi(_)) {
                    use std::os::unix::process::CommandExt;
                    if !opts.args.is_empty() {
                        return Err("this WASI command takes no arguments".into());
                    }
                    let name = root.binary.as_deref().ok_or("run requires a binary")?;
                    let exe = unit.build(name, graph.as_ref(), &opts)?;
                    let mut runner = std::process::Command::new("wasmtime");
                    runner.arg("run");
                    if matches!(targets::current().backend, targets::Backend::Wasi("0.3.3")) {
                        runner.args(["-S", "p3", "-W", "component-model-more-async-builtins"]);
                    }
                    let error = runner.arg(exe).exec();
                    return Err(format!(
                        "cannot run {name} for {target} via wasmtime: {error}"
                    ));
                }
                if target != targets::NATIVE {
                    return Err(format!(
                        "target {target} has no compatible runner on {}",
                        targets::NATIVE
                    ));
                }
                if bridge.is_some() || crate::host::native(program) {
                    use std::os::unix::process::CommandExt;
                    let name = root.binary.as_deref().ok_or("run requires a binary")?;
                    let exe = unit.build(name, graph.as_ref(), &opts)?;
                    // Keep the command's PID and signal disposition. No
                    // parent process can exit while a server keeps listening.
                    let mut command = std::process::Command::new(exe);
                    command.arg0(&root.file).args(&opts.args);
                    let name = name.to_owned();
                    // exec skips Rust destructors, including the private Cargo workspace.
                    drop(checked);
                    let error = command.exec();
                    return Err(format!("cannot run {name}: {error}"));
                }
                let argv = std::iter::once(root.file.as_os_str().as_encoded_bytes())
                    .chain(opts.args.iter().map(|a| a.as_encoded_bytes()))
                    .collect::<Vec<_>>();
                return adr_0000_first_compiler::run(program, &argv);
            }
            "explain" => {
                output(&crate::host::explain(program, &sources.text, target)?)?;
                if let Some(report) = resolution.rust.get(&root.file) {
                    output(&report.report)?;
                }
                if let Some(b) = bridge {
                    output(&b.report)?;
                }
            }
            "dump-lean" => output(
                &crate::adr_0102_lean::extract(
                    program,
                    sources,
                    opts.item.as_deref().ok_or(USAGE)?,
                    &opts.assumptions,
                )?
                .render(),
            )?,
            "dump-ir" => output(&program.dump(&sources.text))?,
            "dump-c" => output(&native::emit(program, &sources.text)?)?,
            "build" => {
                let Some(name) = &root.binary else { continue };
                let out = unit.build(name, graph.as_ref(), &opts)?;
                if opts.output.is_none() || opts.trace {
                    eprintln!("built {target} {}", out.display());
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(0)
}

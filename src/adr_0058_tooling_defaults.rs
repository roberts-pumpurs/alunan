use crate::{
    adr_0000_first_compiler, adr_0039_native_backend as native,
    adr_0040_compiler_distribution as distribution,
    adr_0068_packages::{Graph, Root},
    adr_0069_compilation_targets as targets, compiler,
    explicit::sources::Sources,
};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

const USAGE: &str = "usage: alunan targets | check | build | run | explain --host | dump-ir | dump-c [FILE | --workspace | -p PACKAGE] [--bin NAME] [--locked] [--target NAME] [-o OUTPUT] [--trace] [-- ARGS...]";

#[derive(Default)]
struct Options {
    file: Option<PathBuf>,
    output: Option<PathBuf>,
    workspace: bool,
    package: Option<String>,
    bin: Option<String>,
    target: Option<String>,
    trace: bool,
    locked: bool,
    host: bool,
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
            "--workspace" => opts.workspace = true,
            "--trace" if cmd == "build" || cmd == "check" => opts.trace = true,
            "--locked" => opts.locked = true,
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
                if cmd == "run" {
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
    {
        return Err(USAGE.into());
    }
    Ok(opts)
}

struct Checked {
    root: Root,
    sources: Sources,
    program: compiler::Program,
}

fn check(root: Root, graph: Option<&Graph>, opts: &Options) -> Result<Checked, String> {
    let modules = graph.is_some() || crate::adr_0067_modules::uses_modules(&root.file)?;
    let (sources, declarations, visibility) = if modules {
        Sources::from_crate(crate::adr_0067_modules::load(&root, graph)?)?
    } else {
        Sources::load(&root.file)?
    };
    let cache = crate::adr_0038_cache_lifetime::Cache::for_source(&root.file);
    let program = compiler::compile_saved(declarations, visibility, opts.trace, cache.as_ref())
        .map_err(|e| e.render_files(&sources))?;
    if modules
        && root.binary.is_some()
        && program.command.is_none()
        && (graph.is_some() || program.signatures.iter().any(|f| f.name == "main"))
    {
        return Err(format!(
            "{}: expected one root fn main with launch inputs and result Unit, Int or Never",
            root.file.display()
        ));
    }
    Ok(Checked {
        root,
        sources,
        program,
    })
}

pub fn command() -> Result<u8, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let Some((cmd, args)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let cmd = cmd.to_str().ok_or(USAGE)?;
    if cmd == "targets" && args.is_empty() {
        targets::list();
        return Ok(0);
    }
    if !matches!(
        cmd,
        "check" | "build" | "run" | "dump-c" | "dump-ir" | "explain"
    ) {
        return Err(USAGE.into());
    }
    let opts = options(cmd, args)?;
    let target = opts.target.as_deref().unwrap_or(targets::NATIVE);
    targets::check(target)?;
    let (graph, roots) = if let Some(file) = &opts.file {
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
        let graph = Graph::discover(opts.locked)?;
        let roots = graph.select(
            opts.workspace,
            opts.package.as_deref(),
            opts.bin.as_deref(),
            cmd == "run",
        )?;
        (Some(graph), roots)
    };
    if (opts.output.is_some() || cmd.starts_with("dump-")) && roots.len() != 1 {
        return Err("select one root with --bin".into());
    }
    let checked = roots
        .into_iter()
        .map(|r| check(r, graph.as_ref(), &opts))
        .collect::<Result<Vec<_>, _>>()?;
    for unit in &checked {
        let Checked {
            program,
            sources,
            root,
        } = unit;
        match cmd {
            "check" => {}
            "run" => {
                if crate::host::native(program) {
                    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
                    let exe = temp.path().join("command");
                    distribution::build(&native::emit(program, &sources.text)?, &exe, false)?;
                    let status = std::process::Command::new(exe)
                        .args(&opts.args)
                        .status()
                        .map_err(|e| e.to_string())?;
                    return Ok(status.code().and_then(|n| n.try_into().ok()).unwrap_or(2));
                }
                let argv = std::iter::once(root.file.as_os_str().as_encoded_bytes())
                    .chain(opts.args.iter().map(|a| a.as_encoded_bytes()))
                    .collect::<Vec<_>>();
                return adr_0000_first_compiler::run(program, &argv);
            }
            "explain" => explain(program, target)?,
            "dump-ir" => print!("{}", program.dump(&sources.text)),
            "dump-c" => print!("{}", native::emit(program, &sources.text)?),
            "build" => {
                let Some(name) = &root.binary else { continue };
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
                distribution::build(&c, &out, opts.trace)?;
                if opts.output.is_none() || opts.trace {
                    eprintln!("built {target} {}", out.display());
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(0)
}

fn explain(program: &compiler::Program, target: &str) -> Result<(), String> {
    let main = program.command.ok_or("expected command entry main")?;
    println!("entry main\ntarget {target}");
    for (name, ty) in &program.signatures[main].params {
        println!("launch {name} {ty:?}");
    }
    let mut pending = vec![(main, "main".to_owned())];
    let mut seen = std::collections::BTreeSet::new();
    while let Some((i, chain)) = pending.pop() {
        if !seen.insert(i) {
            continue;
        }
        println!("reachable {chain}");
        for (next, _) in program.bodies[i].callees() {
            pending.push((
                next,
                format!("{chain} -> {}", program.signatures[next].name),
            ));
        }
    }
    Ok(())
}

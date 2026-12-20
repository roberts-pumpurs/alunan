use crate::{
    adr_0000_first_compiler, adr_0039_native_backend as native,
    adr_0040_compiler_distribution as distribution,
    adr_0067_modules::editor::{Query, Request},
    adr_0068_packages::{Graph, Resolution, Root},
    adr_0069_compilation_targets as targets, adr_0091_cargo_integration as cargo,
    adr_0110_verification::{Command as Verify, Level, Plan},
    adr_0704_api_docs as docs, compiler,
    diagnostic::{Failure, SourceDiagnostic},
    explicit::sources::{LoadedRoot, Sources},
};
use std::{
    env,
    ffi::OsString,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const USAGE: &str = "usage: alunan targets | check | lint | build | run | explain --host | dump-ir | dump-lean --item NAME [--assume NAME] [--machine] | prove-lean --item NAME | dump-mlir | dump-llvm | dump-c [FILE | --workspace | -p PACKAGE] [--bin NAME] [--locked] [--target NAME] [-o OUTPUT] [--trace] [-- ARGS...]
       alunan fmt [--check] [FILE | --workspace | -p PACKAGE | --package PACKAGE]
       alunan check --suspension-sites FILE
       alunan doc --help | MODULE_OR_ITEM | --locked PACKAGE_PATH
       alunan editor --locked definition FILE BYTE
       alunan editor --locked exports FILE MODULE
       alunan lint inspect
       alunan test [--workspace | -p PACKAGE] [--locked] [--filter TEXT]
       alunan verify [lock | prove NAME | explain NAME | extract NAME | explore NAME | replay TRACE | graph NAME --level protocol|trace|evidence] [--workspace | -p PACKAGE] [--locked] [--target NAME] [--json]";

const DOC_HELP: &str = "alunan doc MODULE_OR_ITEM
    List public names in core, alloc or std, or show one declaration.
    Try alunan doc std::fs and alunan doc std::fs::walk::walkTree.

alunan doc --locked PACKAGE_PATH
    In a package or workspace, use its library name and optional ::path.
    Try alunan doc --locked issue_api or alunan doc --locked issue_api::decode.
    Packages that require Cargo or external proof tools are unavailable.
";

enum Inspection<'a> {
    Editor(Query),
    Docs { path: &'a str, text: String },
}

fn doc_roots(graph: &Graph, path: &str) -> Result<Vec<Root>, String> {
    let package = path.split("::").next().unwrap();
    let mut roots = graph.select(true, None, None, false)?;
    roots.retain(|root| {
        crate::adr_0068_packages::ident(&graph.nodes[&root.package].name).as_deref() == Ok(package)
    });
    let lib = roots
        .iter()
        .find(|r| r.binary.is_none())
        .ok_or_else(|| format!("unknown package library {package}"))?;
    if !graph.nodes[&lib.package].verify.is_empty() {
        return Err("doc cannot run required external proof tools".into());
    }
    if !cargo::requests(graph, lib)?.is_empty() {
        return Err("doc cannot launch Cargo to check Rust dependencies".into());
    }
    Ok(roots)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Codegen {
    C,
    Mlir,
    Llvm,
}

#[derive(Default)]
struct Options {
    file: Option<PathBuf>,
    output: Option<PathBuf>,
    workspace: bool,
    check: bool,
    package: Option<String>,
    filter: Option<String>,
    bin: Option<String>,
    item: Option<String>,
    assumptions: Vec<String>,
    machine: bool,
    target: Option<String>,
    trace: bool,
    backend: Option<Codegen>,
    suspension_sites: bool,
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
            "--backend" if matches!(cmd, "build" | "run") && opts.backend.is_none() => {
                opts.backend = Some(match iter.next().and_then(|v| v.to_str()) {
                    Some("mlir") => Codegen::Mlir,
                    _ if cfg!(feature = "mlir-only") => {
                        return Err(
                            "expected --backend mlir, this distribution only builds with MLIR"
                                .into(),
                        );
                    }
                    Some("c") => Codegen::C,
                    Some("llvm") => Codegen::Llvm,
                    _ => return Err("expected --backend c, mlir or llvm".into()),
                });
            }
            "--filter" if cmd == "test" && opts.filter.is_none() => {
                let text = iter.next().and_then(|s| s.to_str()).ok_or(USAGE)?;
                if text.is_empty() || text.starts_with('-') {
                    return Err(USAGE.into());
                }
                opts.filter = Some(text.into());
            }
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
            "--machine" if cmd == "dump-lean" => opts.machine = true,
            "--assume" if cmd == "dump-lean" => {
                opts.assumptions
                    .push(iter.next().and_then(|s| s.to_str()).ok_or(USAGE)?.into());
            }
            "--item" if matches!(cmd, "dump-lean" | "prove-lean") && opts.item.is_none() => {
                opts.item = Some(iter.next().and_then(|s| s.to_str()).ok_or(USAGE)?.into());
            }
            "--workspace" => opts.workspace = true,
            "--check" if cmd == "fmt" && !opts.check => opts.check = true,
            "--trace" if matches!(cmd, "build" | "check" | "lint") => opts.trace = true,
            "--suspension-sites" if cmd == "check" => opts.suspension_sites = true,
            "--locked" => opts.locked = true,
            "--json" if cmd == "verify" || cmd == "check" && !opts.json => opts.json = true,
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
                        .is_none_or(|a| a != "--target" && a != "--backend" && a != "--")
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
        || opts.suspension_sites && (opts.json || opts.file.is_none())
        || cmd == "test" && (opts.file.is_some() || opts.bin.is_some() || opts.target.is_some())
        || cmd == "fmt" && (opts.bin.is_some() || opts.target.is_some() || opts.locked)
        || cmd == "explain" && !opts.host
        || matches!(cmd, "dump-lean" | "prove-lean") && opts.item.is_none()
    {
        return Err(USAGE.into());
    }
    Ok(opts)
}

pub(crate) struct Checked {
    pub(crate) root: Root,
    pub(crate) sources: Sources,
    pub(crate) program: compiler::Program,
    pub(crate) lints: Vec<crate::lint::Fact>,
    bridge: Option<cargo::Bridge>,
}

fn check(
    cmd: &str,
    root: Root,
    graph: Option<&Graph>,
    opts: &Options,
    rust: Option<&cargo::Resolution>,
    lint: bool,
    query: Option<&mut Inspection<'_>>,
) -> Result<Checked, Failure> {
    let LoadedRoot {
        sources,
        declarations,
        visibility,
        bridge,
        tree,
    } = Sources::load_root(&root, graph, rust.map(|r| &r.selection))?;
    let modules = visibility.modular;
    if let (Some(query), Some(tree), Some(graph)) = (query, tree, graph) {
        match query {
            Inspection::Editor(editor) => editor.answer(&tree, &sources, &declarations)?,
            Inspection::Docs { path, text } if root.binary.is_none() => {
                let package = &graph.nodes[&root.package].name;
                for (path, signature) in tree.public_api(&sources, package, path)? {
                    text.push_str(&format!("{path}\t{signature}\n"));
                }
            }
            Inspection::Docs { .. } => {}
        }
    }
    let cache = crate::adr_0038_cache_lifetime::Cache::for_source(&root.file);
    let mut lints = Vec::new();
    let mut sites = Vec::new();
    let program = compiler::compile_observed(
        declarations,
        visibility,
        opts.trace,
        cache.as_ref(),
        Some(compiler::Diagnostics {
            sources: &sources,
            show_hints: cmd == "check",
            suspension_sites: opts.suspension_sites.then_some(&mut sites),
            lints: lint.then_some(&mut lints),
        }),
        |_, _| {},
    )
    .map_err(|e| {
        let mut failure = e.for_files(&sources);
        if targets::current().name != targets::NATIVE
            && let Failure::Source { text, .. } = &mut failure
        {
            *text = format!("target {}\n{text}", targets::current().name);
        }
        failure
    })?;
    if !modules {
        crate::adr_0070_core_by_default::check_flat(&sources)?;
    }
    if root.binary.is_some()
        && cmd != "test"
        && program.command.is_none()
        && (graph.is_some() || !matches!(cmd, "check" | "dump-ir" | "dump-lean" | "prove-lean"))
    {
        let end = sources.diagnostic_sources().next().unwrap().1.len();
        return Err(Failure::at(
            &root.file,
            end..end,
            compiler::ENTRY_ERROR.to_owned(),
            None,
        ));
    }
    if opts.suspension_sites {
        output(&crate::adr_0284_suspension_sites::report(&sources, sites))?;
    }
    Ok(Checked {
        lints,
        bridge,
        root,
        sources,
        program,
    })
}

impl Checked {
    fn link(&self, exe: &Path, opts: &Options) -> Result<(), String> {
        let target = targets::current().name;
        let program = &self.program;
        let trace = opts.trace;
        let default = if cfg!(feature = "mlir-only") || targets::current().backend.uses_mlir() {
            Codegen::Mlir
        } else {
            Codegen::C
        };
        let lowering = match opts.backend.unwrap_or(default) {
            Codegen::Mlir => Some(native::llvm::Lowering::Mlir(&self.sources)),
            Codegen::Llvm => Some(native::llvm::Lowering::Direct),
            Codegen::C => None,
        };
        let pending = if let Some(lowering) = lowering {
            native::llvm::link(
                program,
                lowering,
                exe,
                trace,
                self.bridge.as_ref().map(|b| b.archive.path.as_path()),
            )?;
            None
        } else {
            let c = native::emit(program, &self.sources.text)?;
            distribution::build_program(
                &c,
                exe,
                trace,
                self.bridge.as_ref().map(|b| &b.archive),
                Some(&self.root.file),
            )
            .map_err(|e| format!("target {target}: {e}"))?
        };
        match targets::current().backend {
            targets::Backend::Wasi(version) => crate::host::wasi::verify(program, exe, version),
            targets::Backend::Darwin | targets::Backend::Linux(_) => crate::host::linked::verify(
                Some(program),
                exe,
                targets::current(),
                self.bridge.as_ref(),
            ),
            targets::Backend::Thumb => Ok(()), // The firmware linker already checks the load map.
        }
        .map_err(|e| format!("target {target}: {e}"))?;
        if let Some(pending) = pending {
            pending.publish(exe);
        }
        Ok(())
    }
}

fn identity(info: &fs::Metadata) -> (u64, u64) {
    (info.dev(), info.ino())
}

fn aliases_lint_input(lints: &Path, out: &Path) -> std::io::Result<bool> {
    if out.canonicalize()?.starts_with(lints) {
        return Ok(true);
    }
    let dest = out.metadata()?;
    if dest.nlink() == 1 {
        return Ok(false);
    }
    for namespace in fs::read_dir(lints)? {
        let namespace = namespace?;
        if !namespace.file_type()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(namespace.path())? {
            let file = file?;
            if file
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wat"))
                && identity(&file.metadata()?) == identity(&dest)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

// A new file can change discovery even when it replaces no existing inode.
fn reserved_output(
    graph: &Graph,
    resolution: &Resolution,
    parent: &Path,
    out: &Path,
) -> std::io::Result<bool> {
    let mut dirs: Vec<_> = graph.verification_projects().collect();
    let lints = graph.root.join("lints");
    if out
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("lints"))
        && parent.canonicalize().is_ok_and(|p| p == graph.root)
    {
        return Ok(true);
    }
    if lints.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        if out.try_exists()? && aliases_lint_input(&lints, out)? {
            return Ok(true);
        }
        dirs.push(lints);
    }
    let extension = |ext: &str| out.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext));
    if extension("alu") {
        dirs.extend(graph.nodes.keys().map(|dir| dir.join("src")));
    } else if extension("rs") {
        dirs.extend(
            resolution
                .rust
                .values()
                .flat_map(|r| r.library_roots.keys())
                .filter_map(|manifest| manifest.parent().map(Path::to_owned)),
        );
    }
    if dirs.is_empty() {
        return Ok(false);
    }
    let mut protected = Vec::new();
    for dir in dirs {
        if dir.try_exists()? {
            protected.push(dir.canonicalize()?);
        }
    }
    // Check before creating target directories. A path can enter src through
    // one symlink and leave through another, so check each directory in turn.
    for dir in std::path::absolute(parent)?.ancestors() {
        if dir.try_exists()? {
            let real = dir.canonicalize()?;
            if protected.iter().any(|root| real.starts_with(root)) {
                return Ok(true);
            }
        }
        if dir.ends_with("..") {
            break;
        }
    }
    Ok(false)
}

fn build(
    units: &[Checked],
    graph: Option<&Graph>,
    opts: &Options,
    resolution: &Resolution,
    checked_inputs: impl Iterator<Item = PathBuf>,
) -> Result<Vec<PathBuf>, String> {
    use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
    let target = targets::current().name;
    let mut stages = BTreeMap::new();
    let mut pending = Vec::new();
    // Protect aliases and hard links to any input, including a sibling binary.
    let inputs = std::cell::LazyCell::new(|| {
        checked_inputs
            .chain(graph.into_iter().flat_map(Graph::inputs))
            .chain(graph.map(|g| g.root.join("lints/policy.toml")))
            .chain(resolution.rust.values().flat_map(|r| {
                r.library_roots
                    .keys()
                    .chain(r.library_roots.values())
                    .cloned()
            }))
            .filter_map(|path| fs::metadata(path).ok().map(|m| identity(&m)))
            .collect::<BTreeSet<_>>()
    });
    for unit in units {
        let Some(name) = &unit.root.binary else {
            continue;
        };
        let out = if let Some(output) = &opts.output {
            output.clone()
        } else if let Some(g) = graph {
            g.root
                .join("target")
                .join(target)
                .join(&g.nodes[&unit.root.package].name)
                .join(name)
        } else {
            Path::new("target").join(target).join(name)
        };
        let parent = out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dest = match fs::metadata(&out) {
            Ok(info) if info.is_dir() => {
                return Err(format!(
                    "cannot install {}: destination is a directory",
                    out.display()
                ));
            }
            Ok(info) => Some(identity(&info)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("{}: {e}", out.display())),
        };
        let reserved = match graph {
            Some(g) => reserved_output(g, resolution, parent, &out).map_err(|e| e.to_string())?,
            None => false,
        };
        if reserved || dest.is_some_and(|id| inputs.contains(&id)) {
            return Err(format!(
                "build output cannot replace the source file or package input {}",
                out.display()
            ));
        }
        if opts.output.is_none() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // Share the destination filesystem's name comparison, including case folding.
        let key = identity(&fs::metadata(parent).map_err(|e| e.to_string())?);
        let stage = match stages.entry(key) {
            Entry::Vacant(slot) => {
                slot.insert(tempfile::tempdir_in(parent).map_err(|e| e.to_string())?)
            }
            Entry::Occupied(slot) => slot.into_mut(),
        };
        let exe = stage.path().join(name);
        if exe.try_exists().map_err(|e| e.to_string())? {
            return Err(format!("duplicate build output {}", out.display()));
        }
        unit.link(&exe, opts)?;
        pending.push((exe, out));
    }
    // A later backend or import check must never leave a mixed set of binaries.
    pending
        .into_iter()
        .map(|(exe, out)| {
            fs::rename(exe, &out).map_err(|e| format!("cannot install {}: {e}", out.display()))?;
            Ok(out)
        })
        .collect()
}

pub(crate) fn output(text: &str) -> Result<(), String> {
    use std::io::{self, Write};
    match io::stdout().lock().write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("cannot write compiler output: {e}")),
    }
}

fn check_report(diagnostics: &[SourceDiagnostic]) -> Result<(), String> {
    #[derive(serde::Serialize)]
    struct Report<'a> {
        version: u8,
        diagnostics: &'a [SourceDiagnostic],
    }

    let report = serde_json::to_string(&Report {
        version: 1,
        diagnostics,
    })
    .map_err(|e| e.to_string())?;
    output(&format!("{report}\n"))
}

pub fn command() -> Result<u8, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let Some((cmd, args)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let cmd = cmd.to_str().ok_or(USAGE)?;
    let (cmd, args, mut query) = if cmd == "doc" {
        match args {
            [help] if help == "--help" => {
                output(DOC_HELP)?;
                return Ok(0);
            }
            [item] => {
                let path = item.to_str().ok_or(DOC_HELP)?;
                if path.starts_with('-') {
                    return Err(DOC_HELP.into());
                }
                output(&docs::library(path)?)?;
                return Ok(0);
            }
            [locked, item] if locked == "--locked" => {
                let path = item.to_str().ok_or(DOC_HELP)?;
                (
                    "check",
                    &args[..1],
                    Some(Inspection::Docs {
                        path,
                        text: String::new(),
                    }),
                )
            }
            _ => return Err(DOC_HELP.into()),
        }
    } else if cmd == "editor" {
        let [locked, op, file, arg] = args else {
            return Err(USAGE.into());
        };
        if locked != "--locked" {
            return Err(USAGE.into());
        }
        let arg = arg.to_str().ok_or(USAGE)?;
        let request = match op.to_str() {
            Some("definition") => Request::Definition(arg.parse().map_err(|_| USAGE)?),
            Some("exports") => Request::Exports(arg.split("::").map(String::from).collect()),
            _ => return Err(USAGE.into()),
        };
        (
            "check",
            &args[..1],
            Some(Inspection::Editor(Query::new(Path::new(file), request)?)),
        )
    } else {
        (cmd, args, None)
    };
    if cmd == "targets" && args.is_empty() {
        output(&targets::list()?)?;
        return Ok(0);
    }
    if !matches!(
        cmd,
        "check"
            | "fmt"
            | "lint"
            | "test"
            | "build"
            | "run"
            | "dump-c"
            | "dump-mlir"
            | "dump-llvm"
            | "dump-ir"
            | "dump-lean"
            | "prove-lean"
            | "explain"
            | "verify"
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
    let lint = cmd == "lint";
    if lint && args.first().is_some_and(|arg| arg == "inspect") {
        if args.len() != 1 {
            return Err(USAGE.into());
        }
        return crate::lint::inspect(&Graph::discover()?);
    }
    let opts = options(cmd, args)?;
    let test = cmd == "test";
    let cmd = if lint || test { "check" } else { cmd };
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
        let roots = if let Some(Inspection::Docs { path, .. }) = &query {
            doc_roots(&graph, path)?
        } else {
            graph.select(
                opts.workspace,
                opts.package.as_deref(),
                opts.bin.as_deref(),
                cmd == "run" || opts.output.is_some(),
            )?
        };
        (Some(graph), roots)
    };
    if cmd == "fmt" {
        if let Some(graph) = &graph {
            roots.extend(crate::adr_0340_test::discover(graph, &roots)?);
        }
        return crate::adr_0350_source_formatting::run(graph.as_ref(), &roots, opts.check);
    }
    if (opts.output.is_some() || cmd.starts_with("dump-") || cmd == "prove-lean")
        && roots.len() != 1
    {
        return Err("select one root with --bin".into());
    }
    let selected = roots.len();
    let plan = graph
        .as_ref()
        .filter(|_| matches!(cmd, "check" | "build" | "run" | "verify"))
        .map(|g| Plan::new(g, &mut roots, action))
        .transpose()?;
    let first_test = roots.len();
    let resolution = if let Some(g) = &graph {
        if test {
            roots.extend(crate::adr_0340_test::discover(g, &roots)?);
        }
        let updates = match &plan {
            Some(plan) if action == Verify::Lock => Some(plan.locks(g)?),
            _ => None,
        };
        g.resolve(&roots, opts.locked, updates)?
    } else {
        Default::default()
    };
    let check_json = cmd == "check" && opts.json;
    let checked = roots
        .into_iter()
        .enumerate()
        .map(|(index, r)| {
            let resolved = resolution.rust.get(&r.file);
            check(
                if index >= first_test { "test" } else { cmd },
                r,
                graph.as_ref(),
                &opts,
                resolved,
                lint && index < selected,
                query.as_mut().filter(|_| index < selected),
            )
        })
        .collect::<Result<Vec<_>, _>>();
    let checked = match checked {
        Err(Failure::Source { diagnostics, .. }) if check_json => {
            check_report(&diagnostics)?;
            return Ok(1);
        }
        result => result?,
    };
    let status = if let (Some(g), Some(plan)) = (&graph, &plan) {
        plan.execute(g, &checked, &resolution, cmd == "verify" && opts.json)?
    } else {
        0
    };
    if check_json && status != 2 {
        check_report(&[])?;
    }
    if cmd == "verify" || check_json || status != 0 {
        return Ok(status);
    }
    if let Some(query) = query {
        match query {
            Inspection::Editor(editor) => output(&format!("{}\n", editor.report()?))?,
            Inspection::Docs { text, .. } => output(&text)?,
        }
        return Ok(0);
    }
    if test && let Some(g) = &graph {
        return crate::adr_0340_test::run(g, &checked[first_test..], opts.filter.as_deref());
    }
    let units = &checked[..selected];
    if lint {
        return crate::lint::report(graph.as_ref(), units);
    }
    let install = || {
        // Verification may have checked additional crates, even for --bin.
        let sources = checked
            .iter()
            .flat_map(|u| u.sources.files().map(|(p, _, _)| p.to_owned()));
        let proofs = graph
            .iter()
            .zip(plan.iter())
            .flat_map(|(g, p)| p.checked_inputs(g, &resolution));
        build(
            units,
            graph.as_ref(),
            &opts,
            &resolution,
            sources.chain(proofs),
        )
    };
    if cmd == "build" {
        let outputs = install()?;
        if opts.output.is_none() || opts.trace {
            for out in outputs {
                eprintln!("built {target} {}", out.display());
            }
        }
        return Ok(0);
    }
    for unit in units {
        let Checked {
            program,
            sources,
            root,
            bridge,
            ..
        } = unit;
        match cmd {
            "check" => {}
            "run" => {
                let name = root.binary.as_deref().ok_or("run requires a binary")?;
                let executable = || install()?.pop().ok_or("run requires a binary".to_owned());
                if matches!(targets::current().backend, targets::Backend::Wasi(_)) {
                    use std::os::unix::process::CommandExt;
                    if !opts.args.is_empty() {
                        return Err("this WASI command takes no arguments".into());
                    }
                    let exe = executable()?;
                    let mut runner = std::process::Command::new("wasmtime");
                    runner.arg("run");
                    if crate::host::wasi::uses(program, "WasiPreopens") {
                        let path = std::env::var("ALUNAN_WASI_INPUT")
                            .map_err(|_| "readPreopened requires ALUNAN_WASI_INPUT")?;
                        if !path.starts_with('/') || path.contains("::") {
                            return Err(
                                "ALUNAN_WASI_INPUT needs an absolute path without ::".into()
                            );
                        }
                        runner.arg("--dir").arg(format!("{path}::/input"));
                    }
                    if crate::host::wasi::uses(program, "TcpConnect") {
                        crate::host::wasi::grant_loopback(&mut runner)?;
                    }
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
                if opts.backend.is_some() || bridge.is_some() || crate::host::native(program) {
                    use std::os::unix::process::CommandExt;
                    let exe = executable()?;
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
            "prove-lean" => crate::adr_0110_verification::obligations::prove(
                unit,
                opts.item.as_deref().ok_or(USAGE)?,
            )?,
            "dump-lean" => {
                let export = crate::adr_0102_lean::extract_with_mode(
                    program,
                    sources,
                    opts.item.as_deref().ok_or(USAGE)?,
                    &opts.assumptions,
                    opts.machine,
                )?;
                output(&export.render())?;
                if opts.machine {
                    output(include_str!("adr_0102_lean/machine.lean"))?;
                }
            }
            "dump-ir" => {
                let target = targets::current();
                output(&format!(
                    "alunan-ir 1 target {} word-bits {}\n",
                    target.name, target.bits
                ))?;
                output(&program.dump(&sources.text))?;
            }
            "dump-llvm" => output(&native::llvm::emit(program)?)?,
            "dump-mlir" => output(&native::llvm::mlir(program, sources)?)?,
            "dump-c" => output(&native::emit(program, &sources.text)?)?,
            _ => unreachable!(),
        }
    }
    Ok(0)
}

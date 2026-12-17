use super::{
    super::{
        Runtime, relative,
        workspace::{Tools, run},
    },
    Build,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Graph {
    version: u32,
    units: Vec<Unit>,
}
#[derive(Deserialize)]
struct Unit {
    pkg_id: String,
    platform: Option<String>,
    target: Target,
    mode: String,
    features: Vec<String>,
}
#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum Message {
    CompilerArtifact {
        package_id: String,
        filenames: Vec<PathBuf>,
    },
    BuildFinished {
        success: bool,
    },
}

type Identity = (String, String);

pub(super) struct Sysroot(BTreeMap<Identity, Runtime>);

fn inspect(tools: &Tools, meta: &Path) -> Result<String, String> {
    let mut cmd = tools.rustc();
    cmd.arg("-Zls=root").arg(meta);
    String::from_utf8(run(cmd, "Rust runtime inspection")?).map_err(|e| e.to_string())
}

fn field<'a>(info: &'a str, key: &str) -> Result<&'a str, String> {
    info.lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|v| v.split_whitespace().next())
        .ok_or_else(|| format!("missing Rust unit identity field {key}"))
}

fn metadata(text: &str) -> Result<(&str, Vec<Identity>), String> {
    let (info, deps) = text
        .split_once("=External Dependencies=")
        .ok_or("missing Rust runtime evidence")?;
    let mut identities = Vec::new();
    for line in deps.lines().filter(|l| !l.is_empty()) {
        let mut words = line.split_whitespace();
        let dep = words.nth(1).ok_or("missing Rust dependency name")?;
        if words.next() != Some("hash") {
            return Err("missing Rust dependency hash".into());
        }
        let hash = words.next().ok_or("missing Rust dependency hash")?;
        identities.push((dep.to_owned(), hash.to_owned()));
    }
    Ok((info, identities))
}

impl Sysroot {
    pub(super) fn load(tools: &Tools, target: &str) -> Result<Self, String> {
        let mut cmd = tools.rustc();
        cmd.args(["--print", "target-libdir", "--target", target]);
        let dir =
            String::from_utf8(run(cmd, "Rust target libraries")?).map_err(|e| e.to_string())?;
        let mut libraries = BTreeMap::new();
        for entry in
            std::fs::read_dir(dir.trim()).map_err(|e| format!("Rust target {target}: {e}"))?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|s| s != "rmeta") {
                continue;
            }
            let Some(name) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("lib"))
            else {
                continue;
            };
            let runtime = match name.split_once('-') {
                Some(("core" | "compiler_builtins", _)) => Runtime::Core,
                Some(("alloc", _)) => Runtime::Alloc,
                Some(("std", _)) => Runtime::Std,
                _ => continue,
            };
            let text = inspect(tools, &path)?;
            let (info, deps) = metadata(&text)?;
            if field(info, "triple ")? != target || field(info, "name ")? != name {
                return Err(format!("wrong Rust target library {}", path.display()));
            }
            if runtime == Runtime::Std {
                // Only admit identities in the target std artifact's own closure.
                // Core and alloc keep their narrower classification in either order.
                for dep in deps {
                    libraries.entry(dep).or_insert(Runtime::Std);
                }
            }
            libraries.insert((name.to_owned(), field(info, "hash ")?.to_owned()), runtime);
        }
        Ok(Self(libraries))
    }
}

#[derive(PartialEq)]
pub(super) struct Evidence {
    pub fingerprint: String,
    sources: BTreeMap<PathBuf, String>,
    pub allocating: BTreeSet<String>,
    pub standard: BTreeSet<String>,
}

impl Evidence {
    pub(super) fn check_sources(&self, expected: &str, report: &mut String) -> Result<(), String> {
        if self.sources.is_empty() && expected.is_empty() {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&("native-entropy-sources-v1", &self.sources))
            .map_err(|e| e.to_string())?;
        let actual = blake3::hash(&bytes).to_string();
        let mut files = String::new();
        for (path, hash) in &self.sources {
            writeln!(files, "Rust local input {} {hash}", path.display()).unwrap();
        }
        if expected != actual {
            return Err(format!(
                "{files}rust.native-entropy local inputs changed. Review these files before granting sources = {actual:?}"
            ));
        }
        report.push_str(&files);
        Ok(())
    }
}

impl Build<'_> {
    pub(super) fn cargo(&self, doc: Option<&str>) -> Result<(Vec<u8>, BTreeSet<String>), String> {
        let command = |plan: bool| {
            let mut cmd = self.tools.cargo();
            cmd.env("CARGO_ENCODED_RUSTFLAGS", &self.remap);
            cmd.arg(if doc.is_some() { "rustdoc" } else { "build" })
                .args([
                    "--frozen",
                    "--release",
                    "--target",
                    self.target,
                    "--manifest-path",
                ])
                .arg(self.workspace.path().join("Cargo.toml"));
            if plan {
                cmd.args(["-Zunstable-options", "--unit-graph"]);
            }
            if let Some(spec) = doc {
                cmd.args([
                    "-p",
                    spec,
                    "--lib",
                    "--",
                    "-Z",
                    "unstable-options",
                    "--output-format",
                    "json",
                ]);
            } else if !plan {
                cmd.arg("--message-format=json-render-diagnostics");
            }
            cmd
        };
        let graph: Graph = serde_json::from_slice(&run(command(true), "Cargo build plan")?)
            .map_err(|e| format!("invalid Rust unit graph: {e}"))?;
        if graph.version != 1 || graph.units.is_empty() {
            return Err("unsupported Cargo unit graph".into());
        }
        for unit in &graph.units {
            let target = &unit.target;
            if unit.platform.as_deref() != Some(self.target)
                || !matches!(unit.mode.as_str(), "doc" | "check" | "build")
                || target.kind.is_empty()
                || !target.kind.iter().all(|kind| {
                    matches!(kind.as_str(), "lib" | "rlib")
                        || kind == "staticlib" && unit.pkg_id == self.metadata.root()
                })
            {
                return Err(format!(
                    "unapproved Rust build step {} {:?}",
                    target.name, target.kind
                ));
            }
            self.metadata
                .check_unit(&unit.pkg_id, &unit.features, &target.name)?;
        }
        let messages = run(
            command(false),
            if doc.is_some() {
                "Rust API discovery"
            } else {
                "Rust adapter compilation"
            },
        )?;
        let expected = graph.units.into_iter().map(|u| u.pkg_id).collect();
        Ok((messages, expected))
    }

    pub(super) fn compile(&self, boxes: bool) -> Result<Evidence, String> {
        let (messages, mut expected) = self.cargo(None)?;
        let mut crates = BTreeSet::new();
        let mut inputs = BTreeSet::new();
        let mut allocating = BTreeSet::new();
        let mut standard = BTreeSet::new();
        let mut required = Vec::new();
        let mut finished = false;
        for line in messages.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            let msg: Message = serde_json::from_slice(line)
                .map_err(|e| format!("invalid Rust artifact report: {e}"))?;
            match msg {
                Message::BuildFinished { success } => finished = success,
                Message::CompilerArtifact {
                    package_id,
                    filenames,
                } => {
                    if !expected.remove(&package_id) {
                        return Err(format!("unexpected Rust artifact {package_id}"));
                    }
                    if package_id == self.metadata.root() {
                        continue;
                    }
                    let meta = filenames
                        .iter()
                        .find(|path| path.extension().is_some_and(|s| s == "rmeta"))
                        .ok_or_else(|| format!("missing compiler metadata for {package_id}"))?;
                    if self.entropy_sources.is_some()
                        && let Some(manifest) = self.libraries.local_manifests.get(&package_id)
                    {
                        inputs.insert(manifest.clone());
                        inputs.extend(local_inputs(meta)?);
                    }
                    let text = inspect(&self.tools, meta)?;
                    let (info, deps) = metadata(&text)?;
                    let name = field(info, "name ")?;
                    if field(info, "triple ")? != self.target
                        || field(info, "required_panic_strategy ")? != "Some(Abort)"
                        || !info.contains("needs_allocator false")
                        || !info.contains("has_global_allocator false")
                        || !info.contains("has_alloc_error_handler false")
                        || !info.contains("has_default_lib_allocator false")
                        || !info.contains("has_panic_handler false")
                    {
                        return Err(format!(
                            "Rust unit {name} requires an unsupported allocator, target or panic runtime"
                        ));
                    }
                    crates.insert((name.to_owned(), field(info, "hash ")?.to_owned()));
                    for identity in deps {
                        match self.sysroot.0.get(&identity) {
                            Some(Runtime::Core) => (),
                            Some(Runtime::Alloc) => {
                                allocating.insert(package_id.clone());
                            }
                            Some(Runtime::Std) => {
                                standard.insert(package_id.clone());
                            }
                            None => required.push((name.to_owned(), identity)),
                        }
                    }
                }
            }
        }
        if !finished || !expected.is_empty() || crates.is_empty() {
            return Err("incomplete Rust build evidence".into());
        }
        for (from, dependency) in required {
            if !crates.contains(&dependency) {
                return Err(format!(
                    "Rust unit {from} depends on {} outside the target runtime and Cargo graph",
                    dependency.0
                ));
            }
        }
        let standard = self.libraries.runtime_paths(&standard, Runtime::Std)?;
        let allocating = self.libraries.runtime_paths(&allocating, Runtime::Alloc)?;
        let mut digest = blake3::Hasher::new();
        for (name, hash) in crates {
            digest.update(name.as_bytes());
            digest.update(hash.as_bytes());
        }
        if boxes || !allocating.is_empty() || !standard.is_empty() {
            digest.update(blake3::hash(include_bytes!("allocator.rs")).as_bytes());
        }
        let mut sources = BTreeMap::new();
        if let Some((base, _)) = self.entropy_sources {
            for path in inputs {
                let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                sources.insert(relative(base, &path), blake3::hash(&bytes).to_string());
            }
        }
        Ok(Evidence {
            sources,
            fingerprint: digest.finalize().to_hex().to_string(),
            allocating,
            standard,
        })
    }
}

// The pinned rustc writes one empty rule per input after the artifact rules.
// Check that list against the rmeta rule before decoding escaped spaces.
fn local_inputs(meta: &Path) -> Result<Vec<PathBuf>, String> {
    let stem = meta
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("lib"))
        .ok_or("invalid Rust metadata filename")?;
    let path = meta.with_file_name(format!("{stem}.d"));
    let info = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // rustc records NAME=value or just NAME for an unset option_env!.
    // The reviewed graph fixes the package name, version and library target.
    for input in info
        .lines()
        .filter_map(|line| line.strip_prefix("# env-dep:"))
    {
        let name = input.split_once('=').map_or(input, |(name, _)| name);
        if !matches!(
            name,
            "CARGO_CRATE_NAME"
                | "CARGO_PKG_NAME"
                | "CARGO_PKG_VERSION"
                | "CARGO_PKG_VERSION_MAJOR"
                | "CARGO_PKG_VERSION_MINOR"
                | "CARGO_PKG_VERSION_PATCH"
                | "CARGO_PKG_VERSION_PRE"
        ) {
            return Err(format!(
                "rust.native-entropy rejects compile-time environment input {name} in {stem}. Use a reviewed source file instead."
            ));
        }
    }
    let files: Vec<_> = info
        .lines()
        .filter_map(|line| line.strip_suffix(':'))
        .filter(|file| Path::new(file).is_absolute())
        .collect();
    let rule = format!("{}: {}", meta.display(), files.join(" "));
    if files.is_empty() || !info.lines().any(|line| line == rule) {
        return Err(format!("invalid Rust source list in {}", path.display()));
    }
    Ok(files
        .into_iter()
        .map(|file| PathBuf::from(file.replace("\\ ", " ")))
        .collect())
}

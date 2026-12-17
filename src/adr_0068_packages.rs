//! Resolve manifests without executing package code. Canonical directories
//! identify live packages. Only relative paths go into the lock.
mod source;
use crate::adr_0091_cargo_integration as cargo;
use crate::adr_0110_verification as verification;
use serde::{Deserialize, Serialize};
pub use source::Source;
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    package: Option<Package>,
    workspace: Option<Workspace>,
    #[serde(default)]
    dependencies: Map<String, Dependency>,
    #[serde(default)]
    rust: cargo::Manifest,
    #[serde(default)]
    verify: Map<String, verification::Job>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Workspace {
    members: Vec<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    name: String,
    version: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    path: PathBuf,
    package: Option<String>,
    #[serde(default)]
    vendored: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Lock {
    version: u8,
    package: Vec<Locked>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    rust: Map<PathBuf, cargo::Selection>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    verify: verification::Locks,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Locked {
    name: String,
    version: String,
    source: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    blake3: Option<String>,
    dependencies: Map<String, PathBuf>,
}

#[derive(PartialEq)]
pub struct Node {
    pub source: Source,
    pub name: String,
    version: String,
    pub lib: Option<PathBuf>,
    pub bins: Map<String, PathBuf>,
    pub deps: Map<String, PathBuf>,
    pub rust: cargo::Manifest,
    pub verify: Map<String, verification::Job>,
}
#[derive(PartialEq)]
pub struct Graph {
    pub root: PathBuf,
    pub nodes: Map<PathBuf, Node>,
    members: Map<String, PathBuf>,
    current: PathBuf,
}
#[derive(Default)]
pub struct Resolution {
    pub rust: Map<PathBuf, cargo::Resolution>,
    pub verify: verification::Locks,
    pub lockfile: String,
}

pub struct Root {
    pub file: PathBuf,
    pub package: PathBuf,
    pub binary: Option<String>,
}

fn read(dir: &Path, source: &Source) -> Result<Manifest, String> {
    let path = dir.join("alunan.toml");
    let text = source.read(&path)?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}
fn directory(dir: &Path) -> Result<PathBuf, String> {
    dir.canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))
}
pub fn relative(base: &Path, path: &Path) -> PathBuf {
    let shared = base
        .components()
        .zip(path.components())
        .take_while(|(a, b)| a == b)
        .count();
    let mut result: PathBuf = base.components().skip(shared).map(|_| "..").collect();
    result.extend(path.components().skip(shared));
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}
pub fn ident(name: &str) -> Result<String, String> {
    if name.is_empty()
        || name.starts_with(['-', '.'])
        || name.as_bytes()[0].is_ascii_digit()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || matches!(name, "std" | "core" | "alloc" | "self" | "crate" | "super")
    {
        return Err(format!("invalid or reserved package name {name:?}"));
    }
    Ok(name.replace('-', "_"))
}
fn binaries(dir: &Path, name: &str) -> Result<Map<String, PathBuf>, String> {
    let mut bins = Map::new();
    let mut add = |name: String, path: PathBuf| -> Result<(), String> {
        ident(&name)?;
        if let Some(other) = bins.insert(name.clone(), path.clone()) {
            return Err(format!(
                "duplicate binary {name}: {} and {}",
                other.display(),
                path.display()
            ));
        }
        Ok(())
    };
    let main = dir.join("src/main.alu");
    if main.is_file() {
        add(name.into(), main)?;
    }
    let bin = dir.join("src/bin");
    if bin.is_dir() {
        for e in fs::read_dir(bin).map_err(|e| e.to_string())? {
            let path = e.map_err(|e| e.to_string())?.path();
            if path.is_file() && path.extension().is_some_and(|s| s == "alu") {
                add(path.file_stem().unwrap().to_string_lossy().into(), path)?;
            } else if path.join("main.alu").is_file() {
                add(
                    path.file_name().unwrap().to_string_lossy().into(),
                    path.join("main.alu"),
                )?;
            }
        }
    }
    Ok(bins)
}
// A standalone error can point back to the package without loading
// dependencies, creating a lockfile or changing how the file resolves.
pub fn package_hint(file: &Path) -> Option<String> {
    let file = file.canonicalize().ok()?;
    let dir = file
        .ancestors()
        .skip(1)
        .find(|p| p.join("alunan.toml").is_file())?;
    let package = read(dir, &Source::Editable).ok()?.package?;
    let mut command = "alunan check".to_owned();
    if file != dir.join("src/lib.alu") {
        let bins = binaries(dir, &package.name).ok()?;
        let (name, _) = bins.into_iter().find(|(_, path)| *path == file)?;
        command.push_str(&format!(" --bin {name}"));
    }
    Some(format!(
        "hint: a file argument selects standalone mode. For package imports run `{command}` beside {}",
        dir.join("alunan.toml").display()
    ))
}

// A command from a workspace root must see the same owner as a command
// from each member. Read each ancestor's membership list once per graph.
#[derive(Default)]
struct WorkspaceIndex {
    members: Map<PathBuf, Set<PathBuf>>,
    seen: Set<PathBuf>,
}

impl WorkspaceIndex {
    fn owner<'a>(&mut self, package: &'a Path) -> Result<Option<&'a Path>, String> {
        let mut owner: Option<&Path> = None;
        for dir in package.ancestors() {
            if self.seen.insert(dir.to_owned())
                && dir.join("alunan.toml").is_file()
                && let Some(paths) = workspace_members(dir)?
            {
                self.members.insert(dir.to_owned(), paths);
            }
            let Some(paths) = self.members.get(dir) else {
                continue;
            };
            if dir != package && !paths.contains(package) {
                continue;
            }
            if let Some(other) = owner {
                return Err(format!(
                    "{} belongs to two workspaces: {} and {}",
                    package.join("alunan.toml").display(),
                    other.join("alunan.toml").display(),
                    dir.join("alunan.toml").display()
                ));
            }
            owner = Some(dir);
        }
        Ok(owner)
    }
}

fn workspace_members(dir: &Path) -> Result<Option<Set<PathBuf>>, String> {
    let manifest = read(dir, &Source::Editable)?;
    if manifest.package.is_none() {
        let missing = |key: &str| {
            format!(
                "{}: {key} requires [package]",
                dir.join("alunan.toml").display()
            )
        };
        if let Some((alias, _)) = manifest.dependencies.first_key_value() {
            return Err(missing(&format!("dependencies.{alias}")));
        }
        if !manifest.verify.is_empty() {
            return Err(missing("verify"));
        }
        if manifest.rust.native_std {
            return Err(missing("rust.native-std"));
        }
        if manifest.rust.native_entropy.is_some() {
            return Err(missing("rust.native-entropy"));
        }
        if manifest.rust.allocator.is_some() {
            return Err(missing("rust.allocator"));
        }
        if !manifest.rust.dependencies.is_empty() {
            return Err(missing("rust.dependencies"));
        }
    }
    let Some(ws) = manifest.workspace else {
        return Ok(None);
    };
    let mut members = Set::new();
    if manifest.package.is_some() {
        members.insert(dir.to_owned());
    }
    for p in ws.members {
        let member = directory(&dir.join(&p))?;
        if !members.insert(member) {
            return Err(format!(
                "{}: duplicate workspace member {}",
                dir.join("alunan.toml").display(),
                p.display()
            ));
        }
    }
    Ok(Some(members))
}

impl Graph {
    pub fn discover() -> Result<Self, String> {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        Self::at(&cwd)
    }

    pub fn at(cwd: &Path) -> Result<Self, String> {
        let current = cwd
            .ancestors()
            .find(|p| p.join("alunan.toml").is_file())
            .ok_or("no alunan.toml in this directory or its parents")?;
        let current = directory(current)?;
        let mut index = WorkspaceIndex::default();
        let root = index.owner(&current)?.unwrap_or(&current);
        let members = index
            .members
            .get(root)
            .cloned()
            .unwrap_or_else(|| Set::from([current.clone()]));
        for path in &members {
            if !path.starts_with(root) {
                return Err(format!(
                    "{}: workspace member {} is outside the workspace root. Use a path dependency for an external library",
                    root.join("alunan.toml").display(),
                    path.display()
                ));
            }
            if path != &current {
                index.owner(path)?;
            }
        }
        if members.is_empty() {
            return Err("empty workspace".into());
        }
        let mut graph = Self {
            root: root.into(),
            nodes: Map::new(),
            members: Map::new(),
            current,
        };
        let mut names = Map::new();
        for path in members {
            graph.visit(&path, false, &mut Set::new())?;
            let name = &graph.nodes[&path].name;
            let key = ident(name)?;
            if let Some(other) = names.insert(key.clone(), path.clone()) {
                return Err(format!(
                    "duplicate workspace member {key} in {} and {}",
                    other.join("alunan.toml").display(),
                    path.join("alunan.toml").display()
                ));
            }
            graph.members.insert(name.clone(), path);
        }
        Ok(graph)
    }

    fn visit(
        &mut self,
        dir: &Path,
        vendored: bool,
        stack: &mut Set<PathBuf>,
    ) -> Result<(), String> {
        if let Some(node) = self.nodes.get(dir) {
            if node.source.checksum().is_some() != vendored {
                return Err(format!("{} is both editable and vendored", dir.display()));
            }
            return Ok(());
        }
        let manifest = dir.join("alunan.toml");
        if !stack.insert(dir.to_owned()) {
            return Err(format!(
                "dependency cycle returns to {}",
                manifest.display()
            ));
        }
        let source = if vendored {
            Source::snapshot(dir)?
        } else {
            Source::Editable
        };
        let m = read(dir, &source)?;
        if vendored && (m.rust != cargo::Manifest::default() || !m.verify.is_empty()) {
            return Err(format!(
                "{}: vendored Alunan packages cannot declare Rust or verification inputs",
                manifest.display()
            ));
        }
        let Package { name, version } = m
            .package
            .ok_or_else(|| format!("{} requires [package]", dir.display()))?;
        let library = ident(&name)?;
        semver::Version::parse(&version).map_err(|e| format!("{name}: {e}"))?;
        let lib = dir.join("src/lib.alu");
        let lib = source.is_file(&lib).then_some(lib);
        let bins = binaries(dir, &name)?;
        for (claim, job) in &m.verify {
            ident(claim)?;
            job.validate(&bins, lib.is_some())
                .map_err(|e| format!("{}: verify.{claim}: {e}", manifest.display()))?;
        }
        if lib.is_none() && bins.is_empty() {
            return Err(format!("no crate roots for {name}"));
        }
        let mut origins = Map::new();
        if lib.is_some() {
            origins.insert(library, "package.name".to_owned());
        }
        let mut deps = Map::new();
        for (alias, dep) in m.dependencies {
            let entry = format!("dependencies.{alias}");
            let key = ident(&alias)?;
            if let Some(previous) = origins.insert(key.clone(), entry.clone()) {
                return Err(format!(
                    "{}: {previous} and {entry} both import {key}",
                    manifest.display()
                ));
            }
            let edge = |error| format!("{}: {entry}\n{error}", manifest.display());
            let pin = vendored || dep.vendored;
            let path = if pin {
                source::vendor_directory(&self.root, dir, &dep.path)
            } else {
                directory(&dir.join(dep.path))
            }
            .map_err(edge)?;
            self.visit(&path, pin, stack).map_err(edge)?;
            let provider = &self.nodes[&path];
            let source = path.join("alunan.toml");
            if provider.lib.is_none() {
                return Err(edge(format!("{} has no library root", source.display())));
            }
            let expected = dep.package.unwrap_or(alias);
            if provider.name != expected {
                return Err(edge(format!(
                    "{}: expected {expected}, found {}",
                    source.display(),
                    provider.name
                )));
            }
            deps.insert(key, path);
        }
        self.nodes.insert(
            dir.into(),
            Node {
                source,
                name,
                version,
                lib,
                bins,
                deps,
                rust: m.rust,
                verify: m.verify,
            },
        );
        stack.remove(dir);
        Ok(())
    }
    pub fn resolve(
        &self,
        roots: &[Root],
        locked: bool,
        updates: Option<verification::Locks>,
    ) -> Result<Resolution, String> {
        // The lockfile itself is replaced by rename. Lock the stable directory
        // so concurrent selections of different binaries preserve both entries.
        let directory = fs::File::open(&self.root).map_err(|e| e.to_string())?;
        directory.lock().map_err(|e| e.to_string())?;
        let path = self.root.join("alunan.lock");
        let stale = || format!("{} is missing or stale under --locked", path.display());
        let previous = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !locked => String::new(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(stale()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let old: Option<Lock> = if previous.is_empty() {
            None
        } else {
            Some(toml::from_str(&previous).map_err(|e| format!("{}: {e}", path.display()))?)
        };
        if old.as_ref().is_some_and(|l| l.version != 1) {
            return Err(format!("{}: unsupported lock version", path.display()));
        }
        let mut package: Vec<_> = self
            .nodes
            .iter()
            .map(|(path, node)| Locked {
                name: node.name.clone(),
                version: node.version.clone(),
                source: relative(&self.root, path),
                blake3: node.source.checksum().map(str::to_owned),
                dependencies: node
                    .deps
                    .iter()
                    .map(|(alias, p)| (alias.clone(), relative(&self.root, p)))
                    .collect(),
            })
            .collect();
        package.sort_by(|a, b| a.source.cmp(&b.source));
        for pinned in old.iter().flat_map(|lock| &lock.package) {
            if pinned.blake3.is_some()
                && let Ok(i) = package.binary_search_by(|p| p.source.cmp(&pinned.source))
                && package[i].blake3 != pinned.blake3
            {
                return Err(format!(
                    "{}: vendored source changed at {}. Restore the locked files or choose a new source directory",
                    path.display(),
                    pinned.source.display()
                ));
            }
        }
        if locked && old.as_ref().is_none_or(|l| l.package != package) {
            return Err(stale());
        }
        let (mut rust, mut verify) = old.map(|l| (l.rust, l.verify)).unwrap_or_default();
        if let Some(changes) = updates {
            if changes
                .iter()
                .all(|(p, jobs)| jobs.is_empty() && !verify.contains_key(p))
            {
                return Err("no verification jobs in selected packages".into());
            }
            for (package, jobs) in changes {
                if jobs.is_empty() {
                    verify.remove(&package);
                } else {
                    verify.insert(package, jobs);
                }
            }
        }
        let mut reports = Map::new();
        for root in roots {
            let key = relative(&self.root, &root.file);
            let old = rust.remove(&key);
            let resolution = cargo::resolve(self, root, old.as_ref(), locked)
                .map_err(|e| format!("{}: {e}", root.file.display()))?;
            if let Some(resolved) = resolution {
                rust.insert(key, resolved.selection.clone());
                reports.insert(root.file.clone(), resolved);
            }
        }
        let lock = Lock {
            version: 1,
            package,
            rust,
            verify,
        };
        let content = toml::to_string(&lock).map_err(|e| e.to_string())?;
        if (!reports.is_empty() || content != previous) && Self::at(&self.current)? != *self {
            return Err("package inputs changed during resolution, retry the command".into());
        }
        if content != previous {
            if locked {
                return Err(stale());
            }
            let mut temp =
                tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
            use std::io::Write;
            temp.write_all(content.as_bytes())
                .map_err(|e| e.to_string())?;
            temp.persist(path).map_err(|e| e.to_string())?;
        }
        Ok(Resolution {
            rust: reports,
            verify: lock.verify,
            lockfile: content,
        })
    }
    pub fn verification_projects(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.nodes
            .iter()
            .flat_map(|(dir, node)| node.verify.values().map(|job| dir.join(job.project())))
    }

    pub fn inputs(&self) -> impl Iterator<Item = PathBuf> + '_ {
        [self.root.join("alunan.toml"), self.root.join("alunan.lock")]
            .into_iter()
            .chain(self.nodes.iter().flat_map(|(dir, node)| {
                match &node.source {
                    Source::Editable => std::iter::once(dir.join("alunan.toml"))
                        .chain(node.lib.iter().chain(node.bins.values()).cloned())
                        .collect::<Vec<_>>(),
                    Source::Vendored { files, .. } => files.keys().cloned().collect(),
                }
            }))
    }

    pub fn select(
        &self,
        workspace: bool,
        package: Option<&str>,
        bin: Option<&str>,
        run: bool,
    ) -> Result<Vec<Root>, String> {
        let paths = if let Some(name) = package {
            vec![
                self.members
                    .get(name)
                    .ok_or_else(|| format!("unknown package {name}"))?,
            ]
        } else if workspace || !self.nodes.contains_key(&self.current) {
            self.members.values().collect()
        } else {
            vec![&self.current]
        };
        let mut roots = vec![];
        for &path in &paths {
            let node = &self.nodes[path];
            if !run
                && bin.is_none()
                && let Some(file) = &node.lib
            {
                roots.push(Root {
                    file: file.clone(),
                    package: path.clone(),
                    binary: None,
                });
            }
            for (name, file) in &node.bins {
                if bin.is_none_or(|b| b == name) {
                    roots.push(Root {
                        file: file.clone(),
                        package: path.clone(),
                        binary: Some(name.clone()),
                    });
                }
            }
        }
        if roots.is_empty() || (run || bin.is_some()) && roots.len() != 1 {
            let filter = if roots.is_empty() { None } else { bin };
            let choices = paths
                .iter()
                .flat_map(|p| {
                    let node = &self.nodes[*p];
                    node.bins
                        .keys()
                        .filter(move |name| filter.is_none_or(|b| b == *name))
                        .map(move |name| format!("-p {} --bin {name}", node.name))
                })
                .collect::<Vec<_>>();
            if choices.is_empty() {
                let names = paths
                    .iter()
                    .map(|p| self.nodes[*p].name.as_str())
                    .collect::<Vec<_>>();
                return Err(format!("no binary roots in {}", names.join(", ")));
            }
            return Err(format!(
                "select one binary with -p and --bin, available: {}",
                choices.join(", ")
            ));
        }
        Ok(roots)
    }
}

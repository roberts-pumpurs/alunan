//! Resolve manifests without executing package code. Canonical directories
//! identify live packages. Only relative paths go into the lock.
use serde::{Deserialize, Serialize};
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
}

#[derive(Serialize)]
struct Lock {
    version: u8,
    package: Vec<Locked>,
}
#[derive(Serialize)]
struct Locked {
    name: String,
    version: String,
    source: PathBuf,
    dependencies: Map<String, PathBuf>,
}

pub struct Node {
    pub name: String,
    version: String,
    pub lib: Option<PathBuf>,
    pub bins: Map<String, PathBuf>,
    pub deps: Map<String, PathBuf>,
}
pub struct Graph {
    pub root: PathBuf,
    pub nodes: Map<PathBuf, Node>,
    members: Map<String, PathBuf>,
    current: PathBuf,
}
pub struct Root {
    pub file: PathBuf,
    pub package: PathBuf,
    pub binary: Option<String>,
}

fn read(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("alunan.toml");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}
fn directory(dir: &Path) -> Result<PathBuf, String> {
    dir.canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))
}
fn relative(base: &Path, path: &Path) -> PathBuf {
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
impl Graph {
    pub fn discover(locked: bool) -> Result<Self, String> {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        let current = cwd
            .ancestors()
            .find(|p| p.join("alunan.toml").is_file())
            .ok_or("no alunan.toml in this directory or its parents")?;
        let mut workspace = None;
        for dir in current
            .ancestors()
            .filter(|p| p.join("alunan.toml").is_file())
        {
            let manifest = read(dir)?;
            if let Some(ws) = manifest.workspace {
                let mut members = vec![];
                if manifest.package.is_some() {
                    members.push(dir.to_owned());
                }
                for p in ws.members {
                    members.push(directory(&dir.join(p))?);
                }
                if dir == current || members.iter().any(|p| p == current) {
                    if workspace.is_some() {
                        return Err("package belongs to two workspaces".into());
                    }
                    workspace = Some((dir, members));
                }
            }
        }
        let (root, members) = workspace.unwrap_or((current, vec![current.to_owned()]));
        if members.is_empty() {
            return Err("empty workspace".into());
        }
        let mut graph = Self {
            root: root.into(),
            nodes: Map::new(),
            members: Map::new(),
            current: current.into(),
        };
        let mut names = Set::new();
        for path in members {
            graph.visit(&path, &mut Vec::new())?;
            let name = &graph.nodes[&path].name;
            if !names.insert(ident(name)?) {
                return Err(format!("duplicate workspace member {name}"));
            }
            graph.members.insert(name.clone(), path);
        }
        graph.lock(locked)?;
        Ok(graph)
    }

    fn visit(&mut self, dir: &Path, stack: &mut Vec<PathBuf>) -> Result<(), String> {
        if self.nodes.contains_key(dir) {
            return Ok(());
        }
        if stack.iter().any(|p| p == dir) {
            stack.push(dir.into());
            return Err(format!(
                "dependency cycle: {}",
                stack
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" -> ")
            ));
        }
        stack.push(dir.into());
        let m = read(dir)?;
        let Package { name, version } = m
            .package
            .ok_or_else(|| format!("{} requires [package]", dir.display()))?;
        let library = ident(&name)?;
        semver::Version::parse(&version).map_err(|e| format!("{name}: {e}"))?;
        let lib = dir.join("src/lib.alu");
        let lib = lib.is_file().then_some(lib);
        let bins = binaries(dir, &name)?;
        if lib.is_none() && bins.is_empty() {
            return Err(format!("no crate roots for {name}"));
        }
        let mut deps = Map::new();
        for (alias, dep) in m.dependencies {
            let path = directory(&dir.join(dep.path))?;
            let key = ident(&alias)?;
            if (lib.is_some() && key == library) || deps.insert(key.clone(), path.clone()).is_some()
            {
                return Err(format!("conflicting library import {key} in {name}"));
            }
            self.visit(&path, stack)
                .map_err(|e| format!("{name}.{alias}: {e}"))?;
            let provider = &self.nodes[&path];
            if provider.lib.is_none() {
                return Err(format!("{alias} has no library root"));
            }
            let expected = dep.package.unwrap_or(alias);
            if provider.name != expected {
                return Err(format!("expected {expected}, found {}", provider.name));
            }
        }
        self.nodes.insert(
            dir.into(),
            Node {
                name,
                version,
                lib,
                bins,
                deps,
            },
        );
        stack.pop();
        Ok(())
    }
    fn lock(&self, locked: bool) -> Result<(), String> {
        let mut package: Vec<_> = self
            .nodes
            .iter()
            .map(|(path, node)| Locked {
                name: node.name.clone(),
                version: node.version.clone(),
                source: relative(&self.root, path),
                dependencies: node
                    .deps
                    .iter()
                    .map(|(alias, p)| (alias.clone(), relative(&self.root, p)))
                    .collect(),
            })
            .collect();
        package.sort_by(|a, b| a.source.cmp(&b.source));
        let content = toml::to_string(&Lock {
            version: 1,
            package,
        })
        .map_err(|e| e.to_string())?;
        let path = self.root.join("alunan.lock");
        if fs::read_to_string(&path).is_ok_and(|s| s == content) {
            return Ok(());
        }
        if locked {
            return Err(format!(
                "{} is missing or stale under --locked",
                path.display()
            ));
        }
        let mut temp = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        use std::io::Write;
        temp.write_all(content.as_bytes())
            .map_err(|e| e.to_string())?;
        temp.persist(path).map_err(|e| e.to_string())?;
        Ok(())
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
        for path in paths {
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
            return Err(format!(
                "select one binary with -p and --bin, available: {}",
                self.members
                    .values()
                    .flat_map(|p| self.nodes[p].bins.keys().cloned())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Ok(roots)
    }
}

//! Cargo package IDs are opaque and live only for this metadata response.
use super::{Edges, Library, Request, Runtime, Selection, Source, relative};
use serde::Deserialize;
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set, VecDeque},
    fmt::Write,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
pub(super) struct Metadata {
    version: u32,
    packages: Vec<Package>,
    resolve: Resolution,
}
#[derive(Deserialize)]
struct Resolution {
    root: String,
    nodes: Vec<Node>,
}
#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    manifest_path: PathBuf,
    source: Option<String>,
    targets: Vec<Target>,
}
#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
    src_path: PathBuf,
}
#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Edge>,
    features: Vec<String>,
}
#[derive(Deserialize)]
struct Edge {
    name: String,
    pkg: String,
    dep_kinds: Vec<Kind>,
}
#[derive(Deserialize)]
struct Kind {
    kind: Option<String>,
}

impl Edge {
    fn active(&self) -> bool {
        self.dep_kinds.is_empty()
            || self
                .dep_kinds
                .iter()
                .any(|kind| kind.kind.as_deref() != Some("dev"))
    }
}

impl Node {
    fn dependency(&self, alias: &str) -> Result<&str, String> {
        let mut edges = self.deps.iter().filter(|e| e.name == alias);
        let edge = edges
            .next()
            .ok_or_else(|| format!("Cargo found no library target for {alias}"))?;
        if edges.next().is_some() {
            return Err(format!("ambiguous Cargo edge for {alias}"));
        }
        Ok(&edge.pkg)
    }
}

impl Package {
    fn library(&self) -> Result<&Target, String> {
        for target in &self.targets {
            for kind in &target.kind {
                match kind.as_str() {
                    "custom-build" => return Err("Rust build script is not admitted".into()),
                    "proc-macro" => return Err("Rust procedural macro is not admitted".into()),
                    _ => {}
                }
            }
        }
        if self
            .source
            .as_deref()
            .is_some_and(|s| s != "registry+https://github.com/rust-lang/crates.io-index")
        {
            return Err("unsupported Cargo dependency source".into());
        }
        self.targets
            .iter()
            .find(|t| t.kind.iter().any(|k| matches!(k.as_str(), "lib" | "rlib")))
            .ok_or_else(|| {
                format!(
                    "{} requires a Rust library target",
                    self.manifest_path.display()
                )
            })
    }
}

pub(super) struct Libraries {
    pub selected: Edges<Library>,
    pub roots: Map<PathBuf, PathBuf>,
    pub local_manifests: Map<String, PathBuf>,
    // A unit must fit every incoming edge after Cargo unifies its features.
    paths: Map<String, Vec<(Runtime, String)>>,
}

impl Libraries {
    pub fn runtime_paths(
        &self,
        compiled: &Set<String>,
        runtime: Runtime,
    ) -> Result<Set<String>, String> {
        let mut paths = Set::new();
        let mut conflicts = Set::new();
        for id in compiled {
            let incoming = self
                .paths
                .get(id)
                .ok_or_else(|| format!("unattributed Rust runtime requirement for {id}"))?;
            let denied = incoming.iter().any(|(ceiling, _)| *ceiling < runtime);
            for (ceiling, chain) in incoming {
                let path = format!("{chain} ceiling {}", ceiling.name());
                if denied {
                    conflicts.insert(path);
                } else {
                    paths.insert(path);
                }
            }
        }
        if !conflicts.is_empty() {
            return Err(format!(
                "Rust unit needs {} under {}\n{}",
                runtime.name(),
                if runtime == Runtime::Std {
                    "a core or alloc ceiling"
                } else {
                    "a core ceiling"
                },
                conflicts.into_iter().collect::<Vec<_>>().join("\n")
            ));
        }
        if !compiled.is_empty() && paths.is_empty() {
            return Err(format!(
                "generated Rust adapter requires {} without a matching dependency",
                runtime.name()
            ));
        }
        Ok(paths)
    }
}

impl Metadata {
    pub fn libraries(
        &self,
        base: &Path,
        requests: &Edges<Request>,
        report: &mut String,
    ) -> Result<Libraries, String> {
        if self.version != 1 {
            return Err(format!(
                "unsupported Cargo metadata format {}",
                self.version
            ));
        }
        let packages: Map<_, _> = self.packages.iter().map(|p| (p.id.as_str(), p)).collect();
        let nodes: Map<_, _> = self
            .resolve
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n))
            .collect();
        let node = |id: &str| {
            nodes
                .get(id)
                .copied()
                .ok_or_else(|| format!("missing Cargo resolution for {id}"))
        };
        let root = node(&self.resolve.root)?;
        let mut result = Map::new();
        let mut roots = Map::new();
        let mut local_manifests = Map::new();
        let mut paths = Map::<String, Vec<_>>::new();
        let mut refusals = Vec::new();
        for (index, (owner, edges)) in requests.iter().enumerate() {
            let declaring = base.join(owner).canonicalize().map_err(|e| e.to_string())?;
            let adapter = node(root.dependency(&format!("alunan_adapter_{index}"))?)?;
            // The generated adapter may refer to edges with independent ceilings.
            // Attribute its requirements through the compiled libraries below.
            paths.insert(adapter.id.clone(), Vec::new());
            let mut selected = Map::new();
            for (alias, request) in edges {
                let origin = format!(
                    "{}: rust.dependencies.{alias}",
                    owner.join("alunan.toml").display()
                );
                let id = adapter
                    .dependency(&format!("alu_{alias}"))
                    .map_err(|e| format!("{origin}: {e}"))?;
                let mut pending = VecDeque::from([(id, origin.clone())]);
                let mut seen = Set::new();
                while let Some((current, path)) = pending.pop_front() {
                    if !seen.insert(current) {
                        continue;
                    }
                    let pkg = packages
                        .get(current)
                        .ok_or_else(|| format!("{path}: missing package record"))?;
                    let resolved = node(current)?;
                    let chain = format!(
                        "{path} -> {} {} [{}]",
                        pkg.name,
                        pkg.version,
                        resolved.features.join(",")
                    );
                    paths
                        .entry(current.to_owned())
                        .or_default()
                        .push((request.runtime, chain.clone()));
                    let lib = match pkg.library() {
                        Ok(lib) => lib,
                        Err(reason) => {
                            refusals.push(format!("{chain}: {reason}"));
                            continue;
                        }
                    };
                    roots.insert(pkg.manifest_path.clone(), lib.src_path.clone());
                    if pkg.source.is_none() {
                        local_manifests.insert(pkg.id.clone(), pkg.manifest_path.clone());
                    }
                    writeln!(
                        report,
                        "Rust {chain} library {} ceiling {}",
                        lib.name,
                        request.runtime.name()
                    )
                    .unwrap();
                    if current == id {
                        let source = match &pkg.source {
                            Some(s) => Source::Registry(s.clone()),
                            None => Source::Local(relative(
                                &declaring,
                                pkg.manifest_path
                                    .parent()
                                    .ok_or("missing Cargo manifest directory")?,
                            )),
                        };
                        if request.package.as_ref() != Some(&pkg.name)
                            || match &source {
                                Source::Local(path) => request.path.as_ref() != Some(path),
                                Source::Registry(_) => request.version.is_none(),
                            }
                        {
                            return Err(format!(
                                "{chain}: Cargo selected an unexpected package or source"
                            ));
                        }
                        selected.insert(
                            alias.clone(),
                            Library {
                                package: pkg.name.clone(),
                                version: pkg.version.clone(),
                                target: lib.name.clone(),
                                source,
                            },
                        );
                    }
                    for edge in &resolved.deps {
                        if edge.active() {
                            pending.push_back((&edge.pkg, chain.clone()));
                        }
                    }
                }
            }
            result.insert(owner.clone(), selected);
        }
        if !refusals.is_empty() {
            return Err(refusals.join("\n"));
        }
        Ok(Libraries {
            selected: result,
            roots,
            local_manifests,
            paths,
        })
    }
}

impl Metadata {
    pub(super) fn check_entropy_graph(
        &self,
        base: &Path,
        selection: &Selection,
        roots: &Map<PathBuf, PathBuf>,
        expected: &str,
    ) -> Result<(), String> {
        if roots.len() < 2 {
            return Err(
                "rust.native-entropy graph requires a Rust crate with Cargo dependencies".into(),
            );
        }
        // Cargo.lock omits features and includes edges disabled on this target.
        // Replace response-local package IDs with portable source identities.
        let mut packages = Map::new();
        for pkg in &self.packages {
            let Some(root) = roots.get(&pkg.manifest_path) else {
                continue;
            };
            let dir = pkg
                .manifest_path
                .parent()
                .ok_or("missing Cargo manifest directory")?;
            let local = pkg.source.is_none().then(|| relative(base, dir));
            packages.insert(
                &pkg.id,
                (
                    &pkg.name,
                    &pkg.version,
                    &pkg.source,
                    local,
                    &pkg.library()?.name,
                    relative(dir, root),
                ),
            );
        }
        let mut graph = Vec::new();
        for node in &self.resolve.nodes {
            let Some(package) = packages.get(&node.id) else {
                continue;
            };
            let mut edges = Vec::new();
            for edge in node.deps.iter().filter(|edge| edge.active()) {
                edges.push((&edge.name, &packages[&edge.pkg]));
            }
            edges.sort();
            graph.push((package, &node.features, edges));
        }
        graph.sort();
        let bytes = serde_json::to_vec(&("native-entropy-v1", selection, graph))
            .map_err(|e| e.to_string())?;
        let actual = blake3::hash(&bytes).to_hex();
        if actual.as_str() != expected {
            return Err(format!(
                "rust.native-entropy graph changed. Review the selected libraries and alunan.lock before granting blake3 = {actual:?}"
            ));
        }
        Ok(())
    }

    pub(super) fn check_unit(
        &self,
        id: &str,
        features: &[String],
        name: &str,
    ) -> Result<(), String> {
        let pkg = self
            .packages
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("unexpected Cargo unit {name}"))?;
        let node = self
            .resolve
            .nodes
            .iter()
            .find(|n| n.id == id)
            .ok_or_else(|| format!("unresolved Cargo unit {name}"))?;
        if node.features != features || !pkg.targets.iter().any(|t| t.name == name) {
            return Err(format!(
                "Rust unit {name} does not match the selected target and features"
            ));
        }
        Ok(())
    }

    pub(super) fn root(&self) -> &str {
        &self.resolve.root
    }
}

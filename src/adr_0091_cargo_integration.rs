//! One Cargo resolver-2 workspace per Alunan root. No Cargo invocation for
//! roots whose Alunan dependency closure contains no Rust edges.
mod bridge;
mod metadata;
pub use bridge::{Archive, Bridge};
#[cfg(test)]
mod tests;
mod workspace;

use crate::adr_0068_packages::{Graph, Root, relative};
use crate::adr_0069_compilation_targets::{self as targets, Backend};
use crate::syntax::lexer::{Token, lex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::path::{Path, PathBuf};

#[derive(Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub allocator: Option<Allocator>,
    #[serde(default, rename = "native-std")]
    pub native_std: bool,
    #[serde(rename = "native-entropy")]
    pub native_entropy: Option<NativeEntropy>,
    #[serde(default)]
    pub dependencies: Map<String, Dependency>,
}

#[derive(Deserialize, PartialEq)]
#[serde(untagged, deny_unknown_fields)]
pub enum NativeEntropy {
    Direct(String),
    Graph {
        graph: String,
        blake3: String,
        sources: Option<String>,
    },
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Allocator {
    System,
}

#[derive(Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Dependency {
    Version(String),
    Detailed(Request),
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Request {
    package: Option<String>,
    version: Option<String>,
    path: Option<PathBuf>,
    features: Set<String>,
    default_features: bool,
    runtime: Runtime,
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Runtime {
    #[default]
    Core,
    Alloc,
    Std,
}

impl Runtime {
    fn name(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Alloc => "alloc",
            Self::Std => "std",
        }
    }
}

type Edges<T> = Map<PathBuf, Map<String, T>>;

pub struct Resolution {
    pub selection: Selection,
    pub report: String,
    // Cargo manifest to the library source selected for that package.
    pub library_roots: Map<PathBuf, PathBuf>,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    version: u8,
    resolver: u8,
    adapter: u8,
    requests: Edges<Request>,
    resolved: Edges<Library>,
    cargo_lock: String,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Library {
    package: String,
    version: String,
    target: String,
    source: Source,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Local(PathBuf),
    Registry(String),
}

impl Dependency {
    fn request(&self, alias: &str, dir: &Path) -> Result<Request, String> {
        if !matches!(lex(alias, &mut vec![]).as_slice(), [(_, Token::Name(n), _)] if *n == alias)
            || crate::adr_0068_packages::ident(alias).is_err()
        {
            return Err("expected an Alunan identifier".into());
        }
        let mut req = match self {
            Self::Version(v) => Request {
                version: Some(v.clone()),
                ..Request::default()
            },
            Self::Detailed(r) => r.clone(),
        };
        req.package.get_or_insert_with(|| alias.into());
        match (&req.version, &req.path) {
            (Some(version), None) if !version.is_empty() => {
                semver::VersionReq::parse(version)
                    .map_err(|e| format!("invalid Cargo version: {e}"))?;
            }
            (None, Some(path)) if !path.as_os_str().is_empty() => {
                let manifest = dir.join(path).join("Cargo.toml");
                let path = manifest
                    .parent()
                    .unwrap()
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", manifest.display()))?;
                if !manifest.is_file() {
                    return Err(format!("missing {}", manifest.display()));
                }
                req.path = Some(relative(dir, &path));
            }
            _ => return Err("choose exactly one nonempty path or version".into()),
        }
        Ok(req)
    }
}

pub(crate) fn requests(graph: &Graph, root: &Root) -> Result<Edges<Request>, String> {
    let mut pending = vec![&root.package];
    let mut seen = Set::new();
    let mut requests = Map::new();
    while let Some(dir) = pending.pop() {
        if !seen.insert(dir) {
            continue;
        }
        let node = &graph.nodes[dir];
        pending.extend(node.deps.values());
        for (alias, dep) in &node.rust.dependencies {
            let req = dep.request(alias, dir).map_err(|e| {
                format!(
                    "{}: rust.dependencies.{alias}: {e}",
                    dir.join("alunan.toml").display()
                )
            })?;
            if matches!(targets::current().backend, Backend::Thumb) && req.runtime == Runtime::Std {
                return Err(format!(
                    "{}: rust.dependencies.{alias}: Rust std is unavailable for {}",
                    dir.join("alunan.toml").display(),
                    targets::current().name
                ));
            }
            requests
                .entry(relative(&graph.root, dir))
                .or_insert_with(Map::new)
                .insert(alias.clone(), req);
        }
    }
    Ok(requests)
}

pub fn resolve(
    graph: &Graph,
    root: &Root,
    old: Option<&Selection>,
    locked: bool,
) -> Result<Option<Resolution>, String> {
    let requests = requests(graph, root)?;
    let entropy = graph.nodes[&root.package].rust.native_entropy.as_ref();
    if let Some(NativeEntropy::Graph { graph: alias, .. }) = entropy {
        let owner = relative(&graph.root, &root.package);
        if requests.len() != 1
            || !requests
                .get(&owner)
                .is_some_and(|edges| edges.len() == 1 && edges.contains_key(alias))
        {
            return Err(format!(
                "rust.native-entropy graph {alias:?} must name the single Rust dependency in the root package"
            ));
        }
    }
    if requests.is_empty() {
        return Ok(None);
    }
    if old.is_some_and(|s| (s.version, s.resolver, s.adapter) != (1, 2, 1)) {
        return Err("unsupported Rust selection in alunan.lock".into());
    }
    if locked && old.is_none_or(|s| s.requests != requests) {
        return Err("Rust dependency selection is missing or stale under --locked".into());
    }
    let workspace = workspace::Workspace::new(&graph.root)?;
    workspace.write_manifests(&graph.root, &requests, old)?;
    let target = targets::current().name;
    let (metadata, mut report) = workspace.metadata(target, locked).map_err(|reason| {
        let mut entries = Vec::new();
        for (dir, edges) in &requests {
            for alias in edges.keys() {
                entries.push(format!(
                    "{}: rust.dependencies.{alias}",
                    dir.join("alunan.toml").display()
                ));
            }
        }
        format!("{}\n{reason}", entries.join("\n"))
    })?;
    let libraries = metadata.libraries(&graph.root, &requests, &mut report)?;
    let cargo_lock = workspace.lockfile()?;
    let selection = Selection {
        version: 1,
        resolver: 2,
        adapter: 1,
        requests,
        resolved: libraries.selected,
        cargo_lock,
    };
    if let Some(NativeEntropy::Graph { blake3, .. }) = entropy {
        if old != Some(&selection) {
            return Err(
                "rust.native-entropy graph requires a matching Rust selection in alunan.lock"
                    .into(),
            );
        }
        metadata
            .check_entropy_graph(&graph.root, &selection, &libraries.roots, blake3)
            .map_err(|reason| format!("{report}{reason}"))?;
    }
    let path = workspace.publish(&root.file, &selection)?;
    report.push_str(&format!(
        "Rust root {} generated workspace {}\n",
        root.file.display(),
        path.display()
    ));
    Ok(Some(Resolution {
        selection,
        report,
        library_roots: libraries.roots,
    }))
}

impl Selection {
    pub fn bindings(
        &self,
        base: &Path,
    ) -> Result<crate::adr_0092_binding_generation::Bindings, String> {
        use crate::adr_0092_binding_generation::{Bindings, Dependency};
        let mut bindings = Bindings::default();
        let mut identities = Vec::new();
        for (adapter, (owner, edges)) in self.resolved.iter().enumerate() {
            for (alias, lib) in edges {
                let mut identity = lib.clone();
                if let Source::Local(path) = &lib.source {
                    identity.source = Source::Local(
                        base.join(owner)
                            .join(path)
                            .canonicalize()
                            .map_err(|e| e.to_string())?,
                    );
                }
                let index = bindings.dependencies.len();
                let instance = identities
                    .iter()
                    .position(|lib| *lib == identity)
                    .unwrap_or(index);
                identities.push(identity);
                bindings.dependencies.push(Dependency {
                    adapter,
                    owner: owner.clone(),
                    alias: alias.clone(),
                    instance,
                    effect: format!("Foreign<rust::{alias}>"),
                });
            }
        }
        Ok(bindings)
    }
}

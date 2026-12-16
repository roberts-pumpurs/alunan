use super::{super::workspace::run, Build};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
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

impl Build<'_> {
    pub(super) fn cargo(&self, doc: Option<&str>) -> Result<String, String> {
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
        if doc.is_some() {
            return Ok(String::new());
        }
        let expected = graph.units.into_iter().map(|u| u.pkg_id).collect();
        self.core_units(&messages, expected)
    }

    fn core_units(
        &self,
        messages: &[u8],
        mut expected: BTreeSet<String>,
    ) -> Result<String, String> {
        let mut crates = BTreeMap::new();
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
                    let mut cmd = self.tools.rustc();
                    cmd.arg("-Zls=root").arg(meta);
                    let text = String::from_utf8(run(cmd, "Rust runtime inspection")?)
                        .map_err(|e| e.to_string())?;
                    let (info, deps) = text
                        .split_once("=External Dependencies=")
                        .ok_or("missing Rust runtime evidence")?;
                    let field = |key: &str| {
                        info.lines()
                            .find_map(|l| l.strip_prefix(key))
                            .and_then(|v| v.split_whitespace().next())
                            .ok_or("missing Rust unit identity")
                    };
                    let name = field("name ")?;
                    if field("triple ")? != self.target
                        || field("required_panic_strategy ")? != "Some(Abort)"
                        || !info.contains("needs_allocator false")
                        || !info.contains("has_global_allocator false")
                        || !info.contains("has_panic_handler false")
                    {
                        return Err(format!(
                            "Rust unit {name} requires an unsupported allocator, target or panic runtime"
                        ));
                    }
                    crates.insert(name.to_string(), field("hash ")?.to_string());
                    for line in deps.lines().filter(|l| !l.is_empty()) {
                        let mut words = line.split_whitespace();
                        let dep = words.nth(1).ok_or("missing Rust dependency name")?;
                        let hash = words.nth(1).ok_or("missing Rust dependency hash")?;
                        if !dep.starts_with("core-") && !dep.starts_with("compiler_builtins-") {
                            required.push((name.to_string(), dep.to_string(), hash.to_string()));
                        }
                    }
                }
            }
        }
        if !finished || !expected.is_empty() || crates.is_empty() {
            return Err("incomplete Rust build evidence".into());
        }
        for (from, name, hash) in required {
            if crates.get(&name) != Some(&hash) {
                return Err(format!(
                    "Rust unit {from} depends on {name} outside the supported core runtime"
                ));
            }
        }
        let mut digest = blake3::Hasher::new();
        for (name, hash) in crates {
            digest.update(name.as_bytes());
            digest.update(hash.as_bytes());
        }
        Ok(digest.finalize().to_hex().to_string())
    }
}

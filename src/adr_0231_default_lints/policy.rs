use super::wasm::Rule;
use crate::adr_0068_packages::Graph;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read},
    path::Path,
};

pub(super) const SELF_COMPARISON: &str = "alunan/self_comparison";
pub(super) const SELF_ASSIGNMENT: &str = "alunan/self_assignment";
pub(super) const OVERWRITTEN_BYTE: &str = "alunan/overwritten_byte";
pub(super) const REDUNDANT_DISCARD: &str = "alunan/redundant_discard";
pub(super) const DISCARDED_RESULT: &str = "alunan/discarded_result";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Level {
    Off,
    Warn,
    Deny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    version: u32,
    #[serde(default)]
    levels: BTreeMap<String, String>,
    #[serde(default)]
    rules: BTreeMap<String, Definition>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    version: String,
    abi: u32,
    sha256: String,
    message: String,
}

struct Snapshot {
    definition: Definition,
    source: String,
    digest: String,
}

pub(super) struct Registry {
    pub levels: BTreeMap<String, Level>,
    modules: BTreeMap<String, Snapshot>,
    trust: Option<String>,
}

fn digest(prefix: &[u8], text: &str) -> String {
    Sha256::new()
        .chain_update(prefix)
        .chain_update(text.as_bytes())
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn read(root: &Path, id: Option<&str>) -> io::Result<String> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = open(root.join("lints"), flags | OFlags::DIRECTORY, Mode::empty())?;
    let file = if let Some(id) = id {
        let (namespace, name) = id.split_once('/').unwrap();
        dir = openat(dir, namespace, flags | OFlags::DIRECTORY, Mode::empty())?;
        format!("{name}.wat")
    } else {
        "policy.toml".into()
    };
    let file = fs::File::from(openat(dir, file, flags | OFlags::NONBLOCK, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    const LIMIT: u64 = 256 * 1024;
    let mut text = String::new();
    file.take(LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT {
        return Err(io::Error::other("lint input exceeds 256 KiB"));
    }
    Ok(text)
}

impl Registry {
    pub fn read(graph: Option<&Graph>) -> Result<Self, String> {
        let mut registry = Self {
            levels: BTreeMap::from([
                (SELF_COMPARISON.into(), Level::Warn),
                (SELF_ASSIGNMENT.into(), Level::Warn),
                (OVERWRITTEN_BYTE.into(), Level::Warn),
                (REDUNDANT_DISCARD.into(), Level::Warn),
                (DISCARDED_RESULT.into(), Level::Off),
            ]),
            modules: BTreeMap::new(),
            trust: None,
        };
        let Some(graph) = graph else {
            return Ok(registry);
        };
        let text = match read(&graph.root, None) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(registry),
            Err(e) => return Err(format!("lints/policy.toml: {e}")),
        };
        let policy: Policy =
            toml::from_str(&text).map_err(|e| format!("lints/policy.toml: {e}"))?;
        if policy.version != 1 {
            return Err(format!(
                "lints/policy.toml: expected version 1, found {}",
                policy.version
            ));
        }
        if policy.rules.len() > 32 {
            return Err("lints/policy.toml: at most 32 project rules".into());
        }
        for (id, definition) in policy.rules {
            if !project_id(&id) {
                return Err(format!(
                    "lints/policy.toml: invalid or reserved rule ID {id:?}"
                ));
            }
            if definition.abi != 1 {
                return Err(format!(
                    "lints/policy.toml: {id} expected ABI 1, found {}",
                    definition.abi
                ));
            }
            Version::parse(&definition.version)
                .map_err(|e| format!("lints/policy.toml: {id} version: {e}"))?;
            if definition.message.trim().is_empty()
                || definition.message.contains(char::is_control)
                || definition.message.contains(['\u{2028}', '\u{2029}'])
            {
                return Err(format!(
                    "lints/policy.toml: {id} requires a single-line message without control characters"
                ));
            }
            let source = read(&graph.root, Some(&id))
                .map_err(|e| format!("{id} read lints/{id}.wat: {e}"))?;
            let digest = digest(b"", &source);
            registry.levels.insert(id.clone(), Level::Off);
            registry.modules.insert(
                id,
                Snapshot {
                    definition,
                    source,
                    digest,
                },
            );
        }
        for (id, level) in policy.levels {
            let slot = registry
                .levels
                .get_mut(&id)
                .ok_or_else(|| format!("lints/policy.toml: unknown lint {id:?}"))?;
            *slot = match level.as_str() {
                "warn" => Level::Warn,
                "off" => Level::Off,
                "deny" => Level::Deny,
                _ => {
                    return Err(format!(
                        "lints/policy.toml: expected off, warn or deny for {id:?}, found {level:?}"
                    ));
                }
            };
        }
        registry.trust = Some(digest(b"alunan-lint-v1", &text));
        Ok(registry)
    }

    fn check_pins(&self, required_by: Option<&str>) -> Result<(), String> {
        for (id, module) in &self.modules {
            if module.digest != module.definition.sha256 {
                return Err(format!(
                    "{id} pin lints/{id}.wat: expected sha256 {:?}, found {}",
                    module.definition.sha256, module.digest
                ));
            }
        }
        if let Some(actual) = env::var_os("ALUNAN_LINT_TRUST") {
            let expected = self
                .trust
                .as_ref()
                .ok_or("ALUNAN_LINT_TRUST supplied without lints/policy.toml")?;
            if actual != expected.as_str() {
                return Err(format!(
                    "lints/policy.toml: ALUNAN_LINT_TRUST mismatch, expected {expected}, found {actual:?}"
                ));
            }
        } else if let Some(id) = required_by {
            return Err(format!(
                "{id} trust lints/{id}.wat: missing ALUNAN_LINT_TRUST. Review lints/policy.toml and run alunan lint inspect"
            ));
        }
        Ok(())
    }

    pub fn inspect(&self) -> Result<(), String> {
        for (id, level) in &self.levels {
            let level = match level {
                Level::Warn => "warn",
                Level::Deny => "deny",
                Level::Off => "off",
            };
            match self.modules.get(id) {
                Some(module) => println!(
                    "{id} {level} version={} abi=1 lints/{id}.wat sha256={}",
                    module.definition.version, module.digest
                ),
                None => println!("{id} {level} built-in"),
            }
        }
        self.check_pins(None)?;
        if let Some(trust) = &self.trust {
            println!("trust ID: {trust}");
        }
        Ok(())
    }

    pub fn approved_rules(&self) -> Result<BTreeMap<&str, Rule<'_>>, String> {
        let enabled = self
            .modules
            .iter()
            .filter(|(id, _)| self.levels[*id] != Level::Off);
        self.check_pins(enabled.clone().next().map(|(id, _)| id.as_str()))?;
        enabled
            .map(|(id, module)| {
                let definition = &module.definition;
                let rule = Rule::compile(&module.source, &definition.version, &definition.message)
                    .map_err(|e| format!("{id} validate lints/{id}.wat: {e}"))?;
                Ok((id.as_str(), rule))
            })
            .collect()
    }
}

pub(super) fn expectation<'a>(
    line: &str,
    levels: &'a BTreeMap<String, Level>,
    standalone: bool,
) -> Result<Option<&'a str>, String> {
    let Some(comment) = line.trim_start().strip_prefix("//") else {
        return Ok(None);
    };
    let mut words = comment.split_whitespace();
    if words.next() != Some("lint-expect") {
        return Ok(None);
    }
    let id = words.next().unwrap_or_default();
    if words.next() != Some("because") || words.next().is_none() {
        return Err("expected `// lint-expect namespace/rule because REASON`".into());
    }
    match levels.get_key_value(id) {
        Some((_, Level::Off)) => Ok(None),
        Some((id, _)) => Ok(Some(id)),
        None if standalone && project_id(id) => Ok(None),
        None => Err(format!("unknown lint-expect ID `{id}`")),
    }
}

fn project_id(id: &str) -> bool {
    let identifier = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_lowercase())
            && s.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    };
    id.split_once('/').is_some_and(|(namespace, rule)| {
        namespace != "alunan" && identifier(namespace) && identifier(rule)
    })
}

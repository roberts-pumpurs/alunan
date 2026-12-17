use crate::adr_0068_packages::Graph;
use serde::Deserialize;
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
    rules: Option<serde::de::IgnoredAny>,
}

fn read(root: &Path) -> io::Result<String> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let dir = open(root.join("lints"), flags | OFlags::DIRECTORY, Mode::empty())?;
    let file = fs::File::from(openat(
        dir,
        "policy.toml",
        flags | OFlags::NONBLOCK,
        Mode::empty(),
    )?);
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    const LIMIT: u64 = 256 * 1024;
    let mut text = String::new();
    file.take(LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT {
        return Err(io::Error::other("lint policy exceeds 256 KiB"));
    }
    Ok(text)
}

pub(super) fn levels(graph: Option<&Graph>) -> Result<BTreeMap<&'static str, Level>, String> {
    if env::var_os("ALUNAN_LINT_TRUST").is_some() {
        return Err("lint does not support ALUNAN_LINT_TRUST yet".into());
    }
    let mut levels = BTreeMap::from([
        (SELF_COMPARISON, Level::Warn),
        (SELF_ASSIGNMENT, Level::Warn),
        (OVERWRITTEN_BYTE, Level::Warn),
        (REDUNDANT_DISCARD, Level::Warn),
        (DISCARDED_RESULT, Level::Off),
    ]);
    let Some(graph) = graph else {
        return Ok(levels);
    };
    let text = match read(&graph.root) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(levels),
        Err(e) => return Err(format!("lints/policy.toml: {e}")),
    };
    let policy: Policy = toml::from_str(&text).map_err(|e| format!("lints/policy.toml: {e}"))?;
    if policy.version != 1 {
        return Err(format!(
            "lints/policy.toml: expected version 1, found {}",
            policy.version
        ));
    }
    if policy.rules.is_some() {
        return Err("lints/policy.toml: project rules are not supported yet".into());
    }
    for (id, level) in policy.levels {
        let slot = levels
            .get_mut(id.as_str())
            .ok_or_else(|| format!("lints/policy.toml: unknown built-in lint `{id}`"))?;
        *slot = match level.as_str() {
            "warn" => Level::Warn,
            "off" => Level::Off,
            "deny" => Level::Deny,
            _ => {
                return Err(format!(
                    "lints/policy.toml: expected off, warn or deny for `{id}`, found {level:?}"
                ));
            }
        };
    }
    Ok(levels)
}

pub(super) fn expectation(
    line: &str,
    levels: &BTreeMap<&'static str, Level>,
    standalone: bool,
) -> Result<Option<&'static str>, String> {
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
        Some((&id, _)) => Ok(Some(id)),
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

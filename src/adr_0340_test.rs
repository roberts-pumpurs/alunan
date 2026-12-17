mod assertions;

use crate::{
    adr_0058_tooling_defaults::{Checked, output},
    adr_0068_packages::{Graph, Root},
};
use std::{collections::BTreeSet, fs, io};

pub(crate) fn discover(graph: &Graph, roots: &[Root]) -> Result<Vec<Root>, String> {
    let packages: BTreeSet<_> = roots
        .iter()
        .map(|root| (&graph.nodes[&root.package].name, &root.package))
        .collect();
    let mut tests = Vec::new();
    for (_, package) in packages {
        let dir = package.join("tests");
        let error = |e: io::Error| format!("{}: {e}", dir.display());
        match dir.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(error(e)),
            Ok(meta) if meta.is_symlink() => {
                return Err(format!("{}: test directory is a symlink", dir.display()));
            }
            Ok(_) => {}
        }
        let mut entries = fs::read_dir(&dir)
            .map_err(error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(error)?;
        entries.sort_by_cached_key(|entry| entry.file_name());
        for entry in entries {
            let file = entry.path();
            let kind = entry
                .file_type()
                .map_err(|e| format!("{}: {e}", file.display()))?;
            if kind.is_symlink() {
                return Err(format!("{}: symlink in test directory", file.display()));
            }
            if !kind.is_file() || file.extension().is_none_or(|ext| ext != "alu") {
                continue;
            }
            let stem = file
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.contains(char::is_control) && !s.contains("::"))
                .ok_or_else(|| format!("{}: invalid test suite name", file.display()))?;
            tests.push(Root {
                binary: Some(stem.to_owned()),
                package: package.clone(),
                file,
            });
        }
    }
    Ok(tests)
}

pub(crate) fn run(graph: &Graph, tests: &[Checked], filter: Option<&str>) -> Result<u8, String> {
    let mut selected = Vec::new();
    for unit in tests {
        let package = &graph.nodes[&unit.root.package].name;
        let suite = unit.root.binary.as_deref().expect("test suite name");
        let assertions = assertions::collect(unit)?;
        if assertions.is_empty() {
            return Err(format!("{}: no tests found", unit.root.file.display()));
        }
        for assertion in assertions {
            let name = format!("{package}::{suite}::{}", assertion.name);
            if filter.is_none_or(|pattern| name.contains(pattern)) {
                selected.push((name, unit, assertion));
            }
        }
    }
    if selected.is_empty() {
        return Err(match filter {
            Some(pattern) => format!("no tests match {pattern:?}"),
            None => "no tests found in tests/*.alu".into(),
        });
    }
    let mut status = 0;
    for (name, unit, assertion) in selected {
        match assertion.evaluate(unit) {
            Ok(()) => output(&format!("ok {name}\n"))?,
            Err(diagnostic) => {
                output(&format!("FAILED {name}\n"))?;
                eprintln!("{}", diagnostic.trim_end());
                status = 1;
            }
        }
    }
    Ok(status)
}

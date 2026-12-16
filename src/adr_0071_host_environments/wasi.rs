//! Check the final component boundary. Nested modules and components
//! import from their enclosing component, not from the launcher.
use super::{Program, reachable, requests};
use std::{collections::BTreeSet, path::Path};
use wasmparser::{ComponentExternalKind, ComponentTypeRef, Encoding, Parser, Payload};

pub fn verify(program: &Program, path: &Path, version: &str) -> Result<(), String> {
    let entry = program.command.ok_or("expected WASI command entry main")?;
    let p2 = version == "0.2.12";
    let mut allowed = BTreeSet::new();
    for i in reachable(program, entry) {
        for request in requests(program, i).into_iter().filter(|r| r.host) {
            let interface = match request.service {
                "Stdin" => "cli/stdin",
                "Stdout" => "cli/stdout",
                "Entropy" => "random/random",
                "MonoNow" => "clocks/monotonic-clock",
                "WallNow" if p2 => "clocks/wall-clock",
                "WallNow" => "clocks/system-clock",
                other => return Err(format!("no WASI interface for {other}")),
            };
            allowed.insert(interface);
        }
    }
    if allowed.contains("cli/stdin") || allowed.contains("cli/stdout") {
        if p2 {
            allowed.extend(["io/error", "io/streams"]);
        } else {
            allowed.insert("cli/types");
        }
    }
    let allowed = allowed
        .into_iter()
        .map(|item| format!("wasi:{item}@{version}"))
        .collect::<BTreeSet<_>>();
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let run = format!("wasi:cli/run@{version}");
    let mut found = false;
    let mut depth = 0;
    for payload in Parser::new(0).parse_all(&bytes) {
        match payload.map_err(|e| e.to_string())? {
            Payload::Version { encoding, .. } => {
                if depth == 0 && encoding != Encoding::Component {
                    return Err("expected a WASI component".into());
                }
                depth += 1;
            }
            Payload::End(_) => depth -= 1,
            Payload::ComponentImportSection(imports) if depth == 1 => {
                for import in imports {
                    let import = import.map_err(|e| e.to_string())?;
                    let name = import.name.full_name();
                    if !matches!(import.ty, ComponentTypeRef::Instance(_))
                        || !allowed.contains(name.as_ref())
                    {
                        return Err(format!("unexpected WASI import {name}"));
                    }
                }
            }
            Payload::ComponentExportSection(exports) if depth == 1 => {
                for export in exports {
                    let export = export.map_err(|e| e.to_string())?;
                    let name = export.name.full_name();
                    if export.kind != ComponentExternalKind::Instance || name != run {
                        return Err(format!("unexpected WASI export {name}"));
                    }
                    found = true;
                }
            }
            _ => {}
        }
    }
    if !found {
        return Err(format!("missing WASI export {run}"));
    }
    Ok(())
}

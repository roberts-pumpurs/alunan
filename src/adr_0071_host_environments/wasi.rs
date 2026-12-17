//! Check the final component boundary. Nested modules and components
//! import from their enclosing component, not from the launcher.
use super::{Program, reachable, requests};
use std::{collections::BTreeSet, path::Path};
use wasmparser::{ComponentExternalKind, ComponentTypeRef, Encoding, Parser, Payload};

pub fn uses(program: &Program, service: &str) -> bool {
    program.command.is_some_and(|entry| {
        reachable(program, entry)
            .into_iter()
            .flat_map(|i| requests(program, i))
            .any(|request| request.host && request.service == service)
    })
}

pub fn grant_loopback(runner: &mut std::process::Command) -> Result<(), String> {
    let invalid = "exchangeLoopback requires ALUNAN_WASI_CONNECT=127.0.0.1:port";
    let peer = std::env::var("ALUNAN_WASI_CONNECT").map_err(|_| invalid)?;
    let port = peer
        .strip_prefix("127.0.0.1:")
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or(invalid)?;
    if port == 0 || peer != format!("127.0.0.1:{port}") {
        return Err(invalid.into());
    }
    // Wasmtime CLI has no peer filter. Only the reviewed adapter may connect.
    runner.args([
        "-S",
        "inherit-network",
        "-S",
        "udp=n",
        "-S",
        "allow-ip-name-lookup=n",
        "--env",
        &format!("ALUNAN_WASI_CONNECT={peer}"),
    ]);
    Ok(())
}

pub fn verify(program: &Program, path: &Path, version: &str) -> Result<(), String> {
    let entry = program.command.ok_or("expected WASI command entry main")?;
    let p2 = version == "0.2.12";
    let backend = crate::adr_0069_compilation_targets::current().backend;
    let mut allowed = BTreeSet::new();
    for i in reachable(program, entry) {
        for request in requests(program, i).into_iter().filter(|r| r.host) {
            let row = request
                .binding(backend)
                .ok_or_else(|| format!("no WASI interface for {}", request.operation()))?;
            allowed.insert(row.grant(backend));
        }
    }
    if allowed.contains("sockets/tcp") {
        allowed.extend(["sockets/network", "io/error"]);
    }
    if ["cli/stdin", "cli/stdout", "cli/stderr"]
        .iter()
        .any(|name| allowed.contains(name))
    {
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

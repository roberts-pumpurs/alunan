//! Built-in providers are identified by their declaration spans in the
//! compiler-supplied module. A user service of the same name is ordinary.
use crate::{
    compiler::Program,
    data::*,
    effects::{Effect, HostService, Provider},
};
use std::collections::BTreeSet;

pub const PREFIX: &str = "zzAluHost";
pub const PARALLEL: &str = "zzAluHostParallel";
const INTERFACES: &str = include_str!("services.alu");
pub fn declarations(items: &BTreeSet<String>) -> Result<String, String> {
    let mut result = String::new();
    for service in INTERFACES.split_inclusive("\n}\n") {
        let name = service
            .split_whitespace()
            .nth(1)
            .ok_or("missing service name")?;
        if items.contains(name) || name == "zzAluHostThreads" && items.contains(PARALLEL) {
            result.push_str(service);
        }
    }
    if items.contains(PARALLEL) {
        // The checked call defines the callback ABI and propagates E.
        // The native provider invokes it for every index and joins them.
        result.push_str("fn zzAluHostParallel<E: NoRaise>(worker: fn(usize, usize) -> Int needs E) -> Int needs zzAluHostThreads, E { worker(0, zzAluHostThreads.count()) }\n");
    }
    Ok(result)
}
pub fn native(program: &Program) -> bool {
    program
        .services
        .iter()
        .any(|s| matches!(s, HostService::Native))
}
pub fn trusted(sig: &Signature, visibility: &crate::explicit::sources::Visibility) -> bool {
    sig.name == PARALLEL && visibility.toolchain(&sig.span)
}
pub fn validate(program: &Program) -> crate::diagnostic::Result<()> {
    let visibility = &program.aliases.visibility;
    for body in &program.bodies {
        for installation in &body.installations {
            let service = &program.interfaces[installation.service];
            if !service.callback
                && service.name.starts_with(PREFIX)
                && visibility.toolchain(&service.operations[0].span)
            {
                return Err(crate::diagnostic::Error::new(
                    installation.span.clone(),
                    "cannot replace a trusted service with a handler",
                ));
            }
        }
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            let Op::Call(Target::Function(call), ..) = &inst.op else {
                continue;
            };
            if !trusted(&program.signatures[call.function], visibility) {
                continue;
            }
            let fail = |msg| crate::diagnostic::Error::new(body.sites[inst.site].clone(), msg);
            let Some(Provider::Local(slot)) = call.providers.last() else {
                return Err(fail("parallel requires a named worker"));
            };
            let worker = &program.signatures[body.installations[*slot].methods[0].function];
            for effect in &worker.needs {
                let allowed = match *effect {
                    Effect::Stall | Effect::Stdout => true,
                    Effect::User(i) => {
                        let service = &program.interfaces[i];
                        service.name.starts_with(PREFIX)
                            && visibility.toolchain(&service.operations[0].span)
                    }
                    _ => false,
                };
                if !allowed {
                    return Err(fail(
                        "worker cannot share a borrowed handler, allocator, or unverified provider",
                    ));
                }
            }
        }
    }
    Ok(())
}
pub fn name(name: &str) -> &str {
    name.strip_prefix(PREFIX).unwrap_or(name)
}

pub fn emit(program: &Program, used: &BTreeSet<usize>, c: &mut String) -> Result<(), String> {
    let mut names = BTreeSet::new();
    for &i in used {
        let sig = &program.signatures[i];
        if trusted(sig, &program.aliases.visibility) {
            names.insert("Parallel");
        }
        for inst in program.bodies[i]
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
        {
            if let Op::Call(Target::Operation { service, .. }, ..) = &inst.op {
                let s = &program.interfaces[*service];
                if !s.callback && program.aliases.visibility.toolchain(&s.operations[0].span) {
                    names.insert(name(&s.name));
                }
            }
        }
    }
    if names.iter().any(|s| s.starts_with("Net")) {
        c.push_str("\n#define ALU_NETWORK\n");
    }
    for (service, flag) in [
        ("NetAccept", "LISTEN"),
        ("NetConnect", "CONNECT"),
        ("Parallel", "PARALLEL"),
    ] {
        if names.contains(service) {
            c.push_str(&format!("\n#define ALU_{flag}\n"));
        }
    }
    c.push_str(include_str!("native.c"));
    if program.services.iter().enumerate().any(|(i, _)| {
        let sig = &program.signatures[program.command.unwrap()];
        sig.needs
            .iter()
            .filter_map(|e| {
                if let Effect::User(s) = e {
                    Some(*s)
                } else {
                    None
                }
            })
            .nth(i)
            .is_some_and(|s| program.interfaces[s].name == "zzAluHostEncoding")
    }) {
        if !c.contains("static TextResult validate_utf8(") {
            c.push_str(include_str!("../adr_0039_native_backend/utf8.c"));
        }
        c.push_str(include_str!("encoding.c"));
    }
    Ok(())
}

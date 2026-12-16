//! Each compiler invocation selects one ABI. Never infer a target from
//! punctuation in a name or from a package dependency.
use crate::{compiler::Program, data::*, effects::Effect};
use std::sync::OnceLock;

pub const NATIVE: &str = env!("ALUNAN_TARGET");
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Darwin,
    Linux(&'static str),
    Wasi,
    Thumb,
}
#[derive(Clone, Copy)]
pub struct Target {
    pub name: &'static str,
    pub bits: u32,
    pub backend: Backend,
}
const TARGETS: &[Target] = &[
    Target {
        name: "aarch64-apple-darwin",
        bits: 64,
        backend: Backend::Darwin,
    },
    Target {
        name: "aarch64-unknown-linux-gnu",
        bits: 64,
        backend: Backend::Linux("aarch64-linux-gnu.2.28"),
    },
    Target {
        name: "x86_64-unknown-linux-gnu",
        bits: 64,
        backend: Backend::Linux("x86_64-linux-gnu.2.28"),
    },
    Target {
        name: "wasm32-wasip2",
        bits: 32,
        backend: Backend::Wasi,
    },
    Target {
        name: "wasm32-wasip3",
        bits: 32,
        backend: Backend::Wasi,
    },
    Target {
        name: "thumbv6m-none-eabi",
        bits: 32,
        backend: Backend::Thumb,
    },
];
static SELECTED: OnceLock<Target> = OnceLock::new();
fn lookup(name: &str) -> Result<Target, String> {
    TARGETS
        .iter()
        .find(|t| t.name == name)
        .copied()
        .ok_or_else(|| format!("unknown target {name}, see alunan targets"))
}
pub fn select(name: &str) -> Result<(), String> {
    SELECTED
        .set(lookup(name)?)
        .map_err(|_| "target already selected".to_owned())
}
pub fn current() -> Target {
    *SELECTED.get_or_init(|| lookup(NATIVE).expect("supported native toolchain"))
}
pub fn maximum() -> usize {
    usize::MAX >> (usize::BITS - current().bits)
}
pub fn list() {
    for target in TARGETS {
        let tools = match target.backend {
            Backend::Darwin => "check/build/run (xcrun)",
            Backend::Linux(_) => "check/build (zig cc)",
            Backend::Wasi => "core check, component backend unavailable",
            Backend::Thumb => "core check, requires board startup and link layout",
        };
        println!(
            "{}  {}-bit little-endian  {}{}",
            target.name,
            target.bits,
            tools,
            if target.name == NATIVE {
                "  native default"
            } else {
                ""
            }
        );
    }
}
pub fn validate(program: &Program) -> Result<(), String> {
    let target = current();
    if matches!(target.backend, Backend::Darwin | Backend::Linux(_)) {
        if crate::host::native(program) {
            crate::adr_0074_trusted_declarations::admit()?;
        }
        return Ok(());
    }
    let Some(entry) = program.command else {
        return Ok(());
    };
    let root = &program.signatures[entry];
    if !root.params.is_empty() {
        return Err(format!(
            "{} has no launcher for the requested entry arguments",
            target.name
        ));
    }
    let mut pending = vec![entry];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(i) = pending.pop() {
        if !seen.insert(i) {
            continue;
        }
        let body = &program.bodies[i];
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            let op = match inst.op {
                Op::Read(_) => "Stdin",
                Op::Write(_) => "Stdout",
                Op::Call(TargetCall::Operation { service, .. }, ..)
                    if program
                        .aliases
                        .visibility
                        .toolchain(&program.interfaces[service].operations[0].span) =>
                {
                    crate::host::name(&program.interfaces[service].name)
                }
                _ => continue,
            };
            return Err(format!(
                "{} has no binding for {op} required by {}",
                target.name, program.signatures[i].name
            ));
        }
        pending.extend(body.callees().map(|(i, _)| i));
    }
    if root.needs.iter().any(|e| matches!(e, Effect::User(_))) && !crate::host::native(program) {
        return Err(format!("{} has no host service bindings", target.name));
    }
    Ok(())
}
use crate::data::Target as TargetCall;

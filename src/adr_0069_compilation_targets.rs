//! Each compiler invocation selects one ABI. Never infer a target from
//! punctuation in a name or from a package dependency.
use crate::{compiler::Program, data::*, effects::Effect};
use std::sync::OnceLock;

pub const NATIVE: &str = env!("ALUNAN_TARGET");
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinuxAbi {
    Aarch64,
    X86_64,
}

impl LinuxAbi {
    pub fn zig(self) -> &'static str {
        match self {
            Self::Aarch64 => "aarch64-linux-gnu.2.28",
            Self::X86_64 => "x86_64-linux-gnu.2.28",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Darwin,
    Linux(LinuxAbi),
    Wasi(&'static str),
    Thumb,
}
#[derive(Clone, Copy)]
pub struct Target {
    pub name: &'static str,
    pub bits: u32,
    pub backend: Backend,
}
impl Target {
    pub fn supports(self, service: &str) -> bool {
        match self.backend {
            Backend::Darwin | Backend::Linux(_) => !crate::host::chip_service(service),
            Backend::Thumb => crate::host::chip_service(service),
            Backend::Wasi(_) => matches!(
                service,
                "Stdin" | "Stdout" | "WallNow" | "MonoNow" | "Entropy"
            ),
        }
    }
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
        backend: Backend::Linux(LinuxAbi::Aarch64),
    },
    Target {
        name: "x86_64-unknown-linux-gnu",
        bits: 64,
        backend: Backend::Linux(LinuxAbi::X86_64),
    },
    Target {
        name: "wasm32-wasip2",
        bits: 32,
        backend: Backend::Wasi("0.2.12"),
    },
    Target {
        name: "wasm32-wasip3",
        bits: 32,
        backend: Backend::Wasi("0.3.3"),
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
fn installed(tool: &str) -> bool {
    use rustix::fs::{Access, access};
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            let file = dir.join(tool);
            file.is_file() && access(file, Access::EXEC_OK).is_ok()
        })
    })
}

pub fn list() -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for target in TARGETS {
        let tools: &[&str] = match target.backend {
            Backend::Darwin => &["xcrun"],
            Backend::Linux(_) | Backend::Thumb => &["zig"],
            Backend::Wasi(_) => &["zig", "wasm-tools"],
        };
        write!(
            out,
            "{}  {}-bit little-endian  check  build ({})",
            target.name,
            target.bits,
            tools.join(", ")
        )
        .unwrap();
        if target.backend == Backend::Thumb {
            out.push_str(" for virtual Chip A");
        }
        let mut missing = tools
            .iter()
            .copied()
            .filter(|tool| !installed(tool))
            .collect::<Vec<_>>();
        if target.name == NATIVE {
            out.push_str("  run (native default)");
        } else if matches!(target.backend, Backend::Wasi(_)) {
            out.push_str("  run (wasmtime)");
            if !installed("wasmtime") {
                missing.push("wasmtime");
            }
        } else {
            out.push_str("  no runner");
        }
        if !missing.is_empty() {
            write!(out, "  missing from PATH: {}", missing.join(", ")).unwrap();
        }
        out.push('\n');
    }
    out
}
pub fn validate(
    program: &Program,
    sources: &crate::explicit::sources::Sources,
) -> Result<(), String> {
    let target = current();
    if let Some(entry) = program.command {
        validate_entry(program, sources, target, entry)?;
    }
    let concrete =
        crate::host::validate_bindings(program, target).map_err(|e| e.render_files(sources))?;
    if concrete || crate::host::native(program) || matches!(target.backend, Backend::Wasi(_)) {
        crate::adr_0074_trusted_declarations::admit()?;
    }
    Ok(())
}

fn validate_entry(
    program: &Program,
    sources: &crate::explicit::sources::Sources,
    target: Target,
    entry: usize,
) -> Result<(), String> {
    let root = &program.signatures[entry];
    let posix = matches!(target.backend, Backend::Darwin | Backend::Linux(_));
    let missing_launcher = root.params.iter().any(|(_, ty)| {
        if crate::host::device(&program.aliases, *ty).is_some() {
            target.backend != Backend::Thumb
        } else {
            !posix
        }
    });
    let launcher = "no launcher for the requested entry arguments";
    for effect in &root.needs {
        let (op, supported) = match effect {
            Effect::User(i) => {
                let s = &program.interfaces[*i];
                let name = crate::host::name(&s.name);
                let supported = if program.aliases.visibility.toolchain(&s.operations[0].span) {
                    target.supports(name)
                } else {
                    posix
                };
                (name, supported)
            }
            Effect::File(operation, _) => (operation.name(), target.supports(operation.name())),
            Effect::Stdin => ("Stdin", target.supports("Stdin")),
            Effect::Stdout => ("Stdout", target.supports("Stdout")),
            _ => continue,
        };
        if !supported {
            let mut message = format!("{} has no binding for {op} required by main", target.name);
            if missing_launcher {
                message.push_str(&format!(" and {launcher}"));
            }
            return Err(
                crate::host::missing_binding(program, entry, op, message).render_files(sources)
            );
        }
    }
    if missing_launcher {
        return Err(format!("{} has {launcher}", target.name));
    }
    if crate::host::native(program)
        && root
            .params
            .iter()
            .any(|(_, ty)| matches!(ty, Ty::AppendFile(_) | Ty::Capability(..)))
    {
        return Err(
            "native provider needs an explicit launch adapter for file capabilities".into(),
        );
    }
    Ok(())
}

//! A binding keeps the public Rust path and the Alunan import site.
//! The adapter index identifies the declaring package inside one Cargo graph.
use crate::ownership::Access;
mod discovery;
pub use discovery::Document;

#[derive(Clone, Default)]
pub struct Bindings {
    pub allocator: Option<crate::adr_0091_cargo_integration::Allocator>,
    pub dependencies: Vec<Dependency>,
    pub calls: Vec<Import>,
}

#[derive(Clone)]
pub struct Dependency {
    pub adapter: usize,
    pub owner: std::path::PathBuf,
    pub alias: String,
    pub instance: usize,
    pub effect: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Foreign,
    Reviewed,
}

pub const RUST_ERROR: &str = "zzAluLib_core_rust_RustError";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    U32,
    ResultU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteInput {
    Slice(Access),
    Array(usize),
}

impl ByteInput {
    pub fn ty(self) -> crate::data::Ty {
        match self {
            Self::Slice(Access::Shared) | Self::Array(_) => crate::data::Ty::Bytes,
            Self::Slice(Access::Exclusive) => crate::data::Ty::ByteArray,
        }
    }

    pub fn rust_type(self) -> String {
        match self {
            Self::Slice(Access::Shared) => "&[u8]".into(),
            Self::Slice(Access::Exclusive) => "&mut [u8]".into(),
            Self::Array(n) => format!("[u8; {n}]"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature {
    pub input: ByteInput,
    pub output: Output,
}

impl Signature {
    pub fn rust_output(self) -> &'static str {
        match self.output {
            Output::U32 => "u32",
            Output::ResultU32 => "core::result::Result<u32, u32>",
        }
    }
}

impl std::fmt::Display for Signature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.input {
            ByteInput::Slice(Access::Shared) => f.write_str("fn(Bytes)")?,
            ByteInput::Slice(Access::Exclusive) => f.write_str("fn(&mut [u8])")?,
            ByteInput::Array(n) => write!(f, "fn({{ b: Bytes | b.len() == {n} }})")?,
        }
        let output = match self.output {
            Output::U32 => "u32",
            Output::ResultU32 => "Result<u32, RustError>",
        };
        write!(f, " -> {output}")
    }
}

#[derive(Clone)]
pub struct Native {
    pub signature: Signature,
    pub symbol: String,
}

#[derive(Clone)]
pub struct Import {
    pub mode: Mode,
    pub dependency: usize,
    pub path: Vec<String>,
    pub site: String,
    pub native: Option<Native>,
}

impl Bindings {
    pub fn function(&self, name: &str) -> Option<(usize, &Import)> {
        let index = name.strip_prefix("zzAluRustCall")?.parse::<usize>().ok()?;
        Some((index, self.calls.get(index)?))
    }

    pub fn permission(&self, name: &str) -> Option<usize> {
        let index = name.strip_prefix("zzAluForeign")?.parse::<usize>().ok()?;
        Some(self.dependencies.get(index)?.instance)
    }
}

pub fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !matches!(name, "self" | "Self" | "super" | "crate" | "_")
}

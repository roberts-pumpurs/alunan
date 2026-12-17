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
    pub owners: Vec<Owner>,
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
pub enum Payload {
    Owner(OwnerId),
    U32,
    Array(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Value(Payload),
    Result(Payload),
    OptionU8,
}

impl Output {
    pub fn owner(self) -> Option<OwnerId> {
        match self {
            Self::Value(Payload::Owner(id)) | Self::Result(Payload::Owner(id)) => Some(id),
            _ => None,
        }
    }

    pub fn array_len(self) -> Option<usize> {
        match self {
            Self::Value(Payload::Array(n)) | Self::Result(Payload::Array(n)) => Some(n),
            _ => None,
        }
    }

    pub fn rust_type(self, index: usize) -> String {
        let value = |payload| match payload {
            Payload::Owner(_) => format!("Owned{index}"),
            Payload::U32 => "u32".into(),
            Payload::Array(n) => format!("[u8; {n}]"),
        };
        match self {
            Self::Value(p) => value(p),
            Self::Result(p) => format!("core::result::Result<{}, u32>", value(p)),
            Self::OptionU8 => "core::option::Option<u8>".into(),
        }
    }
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

    pub fn rust_type(self, lifetime: &str) -> String {
        match self {
            Self::Slice(Access::Shared) => format!("&{lifetime}[u8]"),
            Self::Slice(Access::Exclusive) => format!("&{lifetime}mut [u8]"),
            Self::Array(n) => format!("[u8; {n}]"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OwnerId(pub usize);

#[derive(Clone)]
pub struct Owner {
    pub instance: usize,
    pub path: Vec<String>,
    pub name: String,
    pub release: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    Invoke(usize),
    Visit { index: usize, slot: usize },
    Release(OwnerId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passing {
    Borrow(Access),
    Consume,
}

impl Passing {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Borrow(Access::Shared) => "&",
            Self::Borrow(Access::Exclusive) => "&mut ",
            Self::Consume => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visitor {
    Bool,
    Result,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature {
    pub visitor: Option<Visitor>,
    pub owner: Option<(OwnerId, Passing)>,
    pub bytes: Option<ByteInput>,
    pub output: Output,
}

impl Signature {
    pub fn owner_type(self) -> Option<OwnerId> {
        self.output.owner().or_else(|| self.owner.map(|(id, _)| id))
    }

    pub fn consumes(self) -> bool {
        matches!(self.owner, Some((_, Passing::Consume)))
    }

    pub fn describe(self, owners: &[Owner]) -> String {
        let mut args = Vec::new();
        if let Some((id, pass)) = self.owner {
            args.push(format!("{}{}", pass.prefix(), owners[id.0].name));
        }
        if let Some(input) = self.bytes {
            args.push(match input {
                ByteInput::Slice(Access::Shared) => "Bytes".into(),
                ByteInput::Slice(Access::Exclusive) => "&mut [u8]".into(),
                ByteInput::Array(n) => format!("{{ b: Bytes | b.len() == {n} }}"),
            });
        }
        if let Some(visitor) = self.visitor {
            let result = match visitor {
                Visitor::Bool => "Bool",
                Visitor::Result => "Result<Bool, RustError>",
            };
            args.push(format!("fn(u32) -> {result} needs E forbids Suspend"));
        }
        if let Some(n) = self.output.array_len() {
            args.push(format!("{{ out: &mut [u8] | out.len() == {n} }}"));
        }
        let value = |payload| match payload {
            Payload::Owner(id) => owners[id.0].name.as_str(),
            Payload::U32 => "u32",
            Payload::Array(_) => "Unit",
        };
        let args = args.join(", ");
        match self.output {
            Output::Value(p) => format!("fn({args}) -> {}", value(p)),
            Output::Result(p) => format!("fn({args}) -> Result<{}, RustError>", value(p)),
            Output::OptionU8 => format!("fn({args}) -> Option<u8>"),
        }
    }
}

#[derive(Clone)]
pub struct Native {
    pub signature: Signature,
    pub symbol: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Specialization {
    Slice(Access),
    Length(usize),
}

impl Specialization {
    pub fn input(self) -> ByteInput {
        match self {
            Self::Slice(access) => ByteInput::Slice(access),
            Self::Length(n) => ByteInput::Array(n),
        }
    }

    pub fn spelling(self) -> String {
        match self {
            Self::Slice(Access::Shared) => "Bytes".into(),
            Self::Slice(Access::Exclusive) => "&mut [u8]".into(),
            Self::Length(n) => n.to_string(),
        }
    }
}

#[derive(Clone)]
pub struct Import {
    pub mode: Mode,
    pub argument: Option<Specialization>,
    pub dependency: usize,
    pub path: Vec<String>,
    pub site: String,
    pub native: Option<Native>,
}

impl Import {
    pub fn visitor(&self) -> Option<Visitor> {
        self.native.as_ref()?.signature.visitor
    }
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

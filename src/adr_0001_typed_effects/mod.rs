use crate::data::{LocalId, Signature, Span, Ty};
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Alloc(Option<usize>),
    Free(Option<usize>),
    Reset,
    Stdout,
    Stderr,
    File(
        crate::adr_0029_scoped_io::append::Operation,
        crate::adr_0031_grant_identity::FileScope,
    ),
    Stdin,
    Stall,
    Suspend,
    Abort,
    Panic,
    Raise(crate::data::Errors),
    User(usize),
    Foreign(usize),
    RustAlloc,
    RustFree,
}

pub struct Service {
    pub callback: bool,
    pub name: String,
    pub operations: Vec<Signature>,
}

pub struct Handler {
    pub captures: Vec<(crate::ownership::Access, Ty)>,
    pub name: String,
    pub effect: Effect,
    // Function indices in the order of the effect's operations.
    pub methods: Vec<usize>,
}

#[derive(Default)]
pub struct Definitions {
    pub generic_functions:
        std::collections::BTreeMap<String, crate::aliases::generics::GenericFunction>,
    pub constants: crate::adr_0035_library_policies::constants::Constants,
    pub methods: Vec<crate::adr_0022_receiver_fields::Method>,
    pub traits: Vec<crate::adr_0006_traits_and_effects::Trait>,
    pub families: crate::adr_0006_traits_and_effects::Families,
    pub aliases: crate::aliases::Aliases,
    pub services: Vec<Service>,
    pub handlers: Vec<Handler>,
}

impl Definitions {
    pub fn effect(&self, name: &str) -> Option<Effect> {
        if let Some(id) = self.aliases.visibility.rust.permission(name) {
            return Some(Effect::Foreign(id));
        }
        match name {
            "Stdin" => Some(Effect::Stdin),
            "Stall" => Some(Effect::Stall),
            "Suspend" => Some(Effect::Suspend),
            "Panic" => Some(Effect::Panic),
            "Abort" => Some(Effect::Abort),
            "Stdout" => Some(Effect::Stdout),
            "Stderr" => Some(Effect::Stderr),
            "zzAluRustAlloc" => Some(Effect::RustAlloc),
            "zzAluRustFree" => Some(Effect::RustFree),
            "Alloc" => Some(Effect::Alloc(None)),
            "Reset" => Some(Effect::Reset),
            "Free" => Some(Effect::Free(None)),
            _ => self
                .services
                .iter()
                .position(|s| s.name == name)
                .map(Effect::User),
        }
    }

    pub fn name(&self, effect: Effect) -> &str {
        match effect {
            Effect::RustAlloc => "Alloc<rust::system>",
            Effect::RustFree => "Free<rust::system>",
            Effect::Alloc(_) => "Alloc",
            Effect::Reset => "Reset",
            Effect::Free(_) => "Free",
            Effect::Stdin => "Stdin",
            Effect::Stall => "Stall",
            Effect::Suspend => "Suspend",
            Effect::Raise(_) => "Raise",
            Effect::Panic => "Panic",
            Effect::Abort => "Abort",
            Effect::Stdout => "Stdout",
            Effect::Stderr => "Stderr",
            Effect::File(op, _) => op.name(),
            Effect::User(index) => &self.services[index].name,
            Effect::Foreign(index) => &self.aliases.visibility.rust.dependencies[index].effect,
        }
    }
}

// The callee receives user services in declaration order, then callbacks.
// Host permissions such as Alloc require no handler slot.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    Parameter(usize),
    Local(usize),
}

#[derive(PartialEq, Eq, Hash)]
pub struct Call {
    pub function: usize,
    pub providers: Vec<Provider>,
}

pub struct Installation {
    pub service: usize,
    pub captures: Vec<LocalId>,
    pub methods: Vec<Call>,
    pub span: Span,
}

#[derive(Default)]
pub struct Grants<'a> {
    pub requests: &'a [&'a crate::adr_0035_library_policies::capabilities::Request<'a>],
    pub writers: &'a [&'a crate::adr_0029_scoped_io::append::Append<'a>],
    pub directories: &'a [&'a dyn crate::adr_0029_scoped_io::append::Directory],
}

#[derive(Clone, Copy)]
pub enum HostService {
    Native,
    Request(crate::data::Errors),
}

impl HostService {
    pub fn bind(defs: &Definitions, index: usize) -> Option<Self> {
        let service = &defs.services[index];
        if service.name.starts_with(crate::host::PREFIX)
            && defs
                .aliases
                .visibility
                .toolchain(&service.operations[0].span)
        {
            return Some(Self::Native);
        }
        let [op] = service.operations.as_slice() else {
            return None;
        };
        if !op.needs.is_empty() || op.result_predicate.is_some() || !op.limits.is_empty() {
            return None;
        }
        defs.request_error(index).map(Self::Request)
    }
}

pub trait HostOutput {
    fn line(&mut self, bytes: &[u8]) -> io::Result<()>;
}

impl<W: Write> HostOutput for W {
    fn line(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write_all(bytes)?;
        self.write_all(b"\n")
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) struct FailingLine(pub usize, pub usize, pub Vec<u8>);

#[cfg(test)]
impl HostOutput for FailingLine {
    fn line(&mut self, data: &[u8]) -> io::Result<()> {
        self.0 += 1;
        if self.0 == self.1 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.2.line(data)
    }
}

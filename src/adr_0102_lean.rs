//! Serialize checked data only. The transition rules live in verification/Alunan.lean.
use crate::{
    adr_0067_modules::declaration_name,
    adr_0069_compilation_targets as targets,
    compiler::Program,
    data::*,
    diagnostic::{Error, Result},
    explicit::sources::Sources,
};
use std::fmt::Write;

fn ty(t: Ty) -> Option<&'static str> {
    match t {
        Ty::Bool => Some(".bool"),
        Ty::U8 => Some(".u8"),
        Ty::U32 => Some(".u32"),
        Ty::U64 => Some(".u64"),
        Ty::Usize => Some(".usize"),
        Ty::Bytes => Some(".bytes"),
        Ty::RustOwner(..)
        | Ty::Enum(..)
        | Ty::Union(..)
        | Ty::Receiver(..)
        | Ty::SelfRef(..)
        | Ty::Fields(..)
        | Ty::Record(..)
        | Ty::Variable
        | Ty::Never
        | Ty::Error(..)
        | Ty::BorrowedError(..)
        | Ty::Text
        | Ty::Arguments
        | Ty::TextParts
        | Ty::Int
        | Ty::ByteArray
        | Ty::SlicePair
        | Ty::ResultPair(..)
        | Ty::RecoveryPair(..)
        | Ty::FieldRef
        | Ty::SelectedField(..)
        | Ty::SelectedStorage(..)
        | Ty::ResultRef
        | Ty::ByteRef(..)
        | Ty::Float
        | Ty::I64
        | Ty::Unit
        | Ty::Optional(..)
        | Ty::Result(..)
        | Ty::Arena
        | Ty::AppendFile(..)
        | Ty::OwnedFile(..)
        | Ty::Capability(..)
        | Ty::AppendDir(..)
        | Ty::Allocator(..)
        | Ty::Buffer(..) => None,
    }
}

// Parameters come first. Number the remaining slots on first use and blocks
// in breadth-first order. Arena allocation order is not part of the subject.
struct Graph<'a> {
    program: &'a Program,
    body: &'a Body,
    slots: la_arena::ArenaMap<LocalId, usize>,
    types: Vec<&'static str>,
    blocks: la_arena::ArenaMap<BlockId, usize>,
    queue: Vec<BlockId>,
    sites: Vec<Span>,
}

impl Graph<'_> {
    fn checked_type(&self, t: Ty, span: &Span) -> Result<&'static str> {
        ty(t).ok_or_else(|| {
            Error::new(
                span.clone(),
                format!(
                    "Lean export does not support type {}",
                    t.name(&self.program.aliases)
                ),
            )
        })
    }

    fn local(&mut self, id: LocalId, span: &Span) -> Result<usize> {
        if let Some(&n) = self.slots.get(id) {
            return Ok(n);
        }
        let n = self.types.len();
        self.types
            .push(self.checked_type(self.body.locals[id].0, span)?);
        self.slots.insert(id, n);
        Ok(n)
    }

    fn block(&mut self, id: BlockId) -> usize {
        if let Some(&n) = self.blocks.get(id) {
            return n;
        }
        let n = self.queue.len();
        self.queue.push(id);
        self.blocks.insert(id, n);
        n
    }

    fn op(&mut self, op: &Op, span: &Span) -> Result<String> {
        let mut slot = |id| self.local(id, span);
        let unsupported =
            |name| Error::new(span.clone(), format!("Lean export does not support {name}"));
        Ok(match *op {
            Op::Constant(n) => format!(".constant {n}"),
            Op::Bytes(ref xs) => format!(".bytes {xs:?}"),
            Op::Copy(x) => format!(".copy {}", slot(x)?),
            Op::Take(x) => format!(".take {}", slot(x)?),
            Op::Len(x) => format!(".len {}", slot(x)?),
            Op::Not(x) => format!(".neg {}", slot(x)?),
            Op::Index(x, k) => format!(".index {} {}", slot(x)?, slot(k)?),
            Op::WrappingAdd(x, y) => format!(".binary .wrappingAdd {} {}", slot(x)?, slot(y)?),
            Op::Binary(b, x, y) => {
                let name = match b {
                    Binary::Add => "add",
                    Binary::Sub => "sub",
                    Binary::Lt => "lt",
                    Binary::Le => "le",
                    Binary::Gt => "gt",
                    Binary::Ge => "ge",
                    Binary::Eq => "eq",
                    Binary::Ne => "ne",
                };
                format!(".binary .{name} {} {}", slot(x)?, slot(y)?)
            }
            Op::Call(ref target, ..) => {
                return Err(unsupported(match target {
                    Target::Abstract(_) => "abstract calls",
                    Target::Function(_) => "function calls",
                    Target::Tail(_) => "tail calls",
                    Target::Operation { .. } => "effect operations",
                }));
            }
            Op::Comptime(..)
            | Op::BorrowPlace(..)
            | Op::ForgetField(..)
            | Op::ForgetCounter
            | Op::CheckDecrease(..)
            | Op::CheckProgress(..)
            | Op::CheckPredicate(..)
            | Op::BoundLiteral(..)
            | Op::BoundLength
            | Op::BoundCall(..)
            | Op::SnapshotLimit(..)
            | Op::AssumeLimit(..)
            | Op::CheckLimit(..)
            | Op::CheckRead(..)
            | Op::CheckEscape(..)
            | Op::CheckCallbackExit(..)
            | Op::ReserveRelease(..)
            | Op::EndGrant(..)
            | Op::EndAllocator(..)
            | Op::CheckLive(..) => {
                return Err(Error::new(
                    span.clone(),
                    "compiler error: residual proof or comptime operation",
                ));
            }
            Op::Bits(..) => return Err(unsupported("bit operations")),
            Op::Convert(..) => return Err(unsupported("numeric conversions")),
            Op::CheckedAdd(..) => return Err(unsupported("checkedAdd")),
            Op::GetByte(..) => return Err(unsupported("getByte")),
            Op::Slice(..) => return Err(unsupported("slicing")),
            Op::Abort => return Err(unsupported("abort")),
            Op::Rust(..) => return Err(unsupported("Rust imports")),
            Op::FloatBinary(..) => return Err(unsupported("floating point")),
            Op::Utf8(..)
            | Op::Utf8Offset(..)
            | Op::Utf8Incomplete(..)
            | Op::SliceText(..)
            | Op::FindText(..)
            | Op::MatchesPath(..)
            | Op::TextParts(..)
            | Op::Concat(..)
            | Op::NoView
            | Op::IsSome(..) => return Err(unsupported("text operations")),
            Op::LendFields(..)
            | Op::StoreField(..)
            | Op::ByteRef(..)
            | Op::FieldAddress(..)
            | Op::LoadRef(..)
            | Op::StoreRef(..)
            | Op::Array(..)
            | Op::FixedArena(..)
            | Op::OpenArena(..)
            | Op::Reset(..)
            | Op::EmptyBuffer
            | Op::MoveBuffer(..)
            | Op::BufferView(..)
            | Op::Clear(..)
            | Op::Swap(..)
            | Op::Append { .. }
            | Op::Free { .. }
            | Op::Store(..)
            | Op::Record(..)
            | Op::Field(..)
            | Op::FieldView(..)
            | Op::Pair(..)
            | Op::Part(..) => return Err(unsupported("aggregate or storage operations")),
            Op::Inject(..)
            | Op::IsMember(..)
            | Op::IsCase(..)
            | Op::Payload(..)
            | Op::ReadSuccess(..)
            | Op::PanicCode(..)
            | Op::SetInfoExit(..)
            | Op::IsInfoExit(..)
            | Op::ScalarError(..)
            | Op::WrapError(..)
            | Op::Recovery(..)
            | Op::PairError(..)
            | Op::UnwrapError(..)
            | Op::Failure(..)
            | Op::Ok(..) => return Err(unsupported("union or result operations")),
            Op::Read(..)
            | Op::Write(..)
            | Op::LendFile(..)
            | Op::FileAppend(..)
            | Op::FileAppendSome(..)
            | Op::SyncFile(..)
            | Op::FileRead(..)
            | Op::OpenFile { .. }
            | Op::CloseFile(..) => return Err(unsupported("I/O")),
        })
    }

    fn encode(&mut self, sig: &Signature) -> Result<String> {
        let body = self.body;
        if !sig.needs.is_empty()
            || !sig.captures.is_empty()
            || !sig.callbacks.is_empty()
            || !body.installations.is_empty()
            || !sig.predicates.is_empty()
            || sig.result_predicate.is_some()
            || !sig.limits.is_empty()
            || sig.result_bound.is_some()
            || sig.slices.is_some()
        {
            return Err(Error::new(
                sig.span.clone(),
                "Lean export requires a pure function without captures or refinements",
            ));
        }
        let result = self.checked_type(sig.result, &sig.span)?;
        for (id, _) in body.locals.iter().take(sig.params.len()) {
            self.local(id, &sig.span)?;
        }
        let params = sig
            .params
            .iter()
            .map(|(_, t)| self.checked_type(*t, &sig.span))
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        self.block(body.entry);
        let mut blocks = Vec::new();
        while let Some(&id) = self.queue.get(blocks.len()) {
            let b = &body.blocks[id];
            let mut code = Vec::new();
            for inst in &b.instructions {
                let span = &body.sites[inst.site];
                let op = self.op(&inst.op, span)?;
                let dest = self.local(inst.dest, span)?;
                self.sites.push(span.clone());
                code.push(format!("⟨{dest}, {op}⟩"));
            }
            let span = &body.sites[b.site];
            self.sites.push(span.clone());
            let exit = match b.exit {
                Exit::Return(Some(x)) => format!(".ret {}", self.local(x, span)?),
                Exit::Jump(b) => format!(".jump {}", self.block(b)),
                Exit::Branch { test, yes, no } => format!(
                    ".branch {} {} {}",
                    self.local(test, span)?,
                    self.block(yes),
                    self.block(no)
                ),
                Exit::Propagate { .. } | Exit::Diverge | Exit::Return(None) => {
                    return Err(Error::new(
                        span.clone(),
                        "Lean export does not support this exit",
                    ));
                }
            };
            blocks.push(format!("⟨[{}], {exit}⟩", code.join(", ")));
        }
        Ok(format!(
            "⟨{}, [{params}], {result}, [{}], [\n  {}]⟩",
            targets::current().bits,
            self.types.join(", "),
            blocks.join(",\n  ")
        ))
    }
}

pub fn export(
    program: &Program,
    sources: &Sources,
    item: &str,
) -> std::result::Result<String, String> {
    let (path, name) = item
        .rsplit_once("::")
        .map_or((None, item), |(path, name)| (Some(path), name));
    let files = sources.diagnostic_sources().collect::<Vec<_>>();
    let file_id = |span: &Span| files.partition_point(|(_, _, base)| *base <= span.start) - 1;
    let mut candidates = program.signatures.iter().enumerate().filter(|(_, sig)| {
        declaration_name(&sig.name) == name
            && path.is_none_or(|p| files[file_id(&sig.span)].0.ends_with(p))
    });
    let (index, sig) = candidates
        .next()
        .ok_or_else(|| format!("no checked function named {item}"))?;
    if candidates.next().is_some() {
        return Err(format!("ambiguous function {item}, select FILE.alu::NAME"));
    }
    let mut graph = Graph {
        program,
        body: &program.bodies[index],
        slots: Default::default(),
        types: vec![],
        blocks: Default::default(),
        queue: vec![],
        sites: vec![sig.span.clone()],
    };
    let data = graph.encode(sig).map_err(|e| e.render_files(sources))?;
    let mut map = String::new();
    let mut previous = None;
    for span in graph.sites {
        let i = file_id(&span);
        let (file, _, base) = files[i];
        if previous != Some(i) {
            writeln!(map, "-- file {:?}", file.as_os_str().as_encoded_bytes()).unwrap();
            previous = Some(i);
        }
        let range = sources.original_span(i, span.start - base..span.end - base);
        writeln!(map, "-- {} {}", range.start, range.end).unwrap();
    }
    let semantic = blake3::hash(format!("Alunan.V1\n{data}").as_bytes());
    let source = blake3::hash(map.as_bytes());
    Ok(format!(
        "import Alunan\nopen Alunan.V1\nnamespace Subject\n-- graph {semantic}\n-- source map {source}\ndef program : Program := {data}\ntheorem checked : program.wellFormed = true := by decide +kernel\nend Subject\n{map}"
    ))
}

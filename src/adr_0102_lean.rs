//! Serialize checked data only. The transition rules live in verification/Alunan.lean.
mod calls;
#[cfg(test)]
mod stream;
use crate::{
    adr_0067_modules::declaration_name,
    adr_0069_compilation_targets as targets,
    compiler::Program,
    data::*,
    diagnostic::{Error, Result},
    explicit::sources::Sources,
    patterns::Case,
};
use calls::{Instance, Selection};
use std::fmt::Write;

fn io_variant(io: crate::recover::IoVariant) -> String {
    let family = if io.member() == Errors::WRITE {
        "write"
    } else {
        "read"
    };
    format!("(.{family} .{})", io.name().1)
}

fn write_failure(aliases: &crate::aliases::Aliases, errors: Errors) -> bool {
    use crate::recover::{CompletedValue, Field, Payload};
    let count = Field::Value(CompletedValue::Scalars(crate::unions::Scalars::one(
        Scalar::Usize,
    )));
    let payload = |second| {
        Some(Payload {
            first: count,
            second,
        })
    };
    aliases.enums().any(|(member, name, variants)| {
        member == errors
            && crate::adr_0067_modules::readable(name) == "WriteFailure"
            && variants == ["Uncertain", "WriteZero"]
            && aliases.payload(member, 0) == payload(Some(Errors::WRITE))
            && aliases.payload(member, 1) == payload(None)
    })
}

fn enum_names(aliases: &crate::aliases::Aliases, errors: Errors) -> Option<String> {
    let (_, name, variants) = aliases.enums().find(|(member, _, _)| *member == errors)?;
    let names = variants
        .iter()
        .map(|name| name.as_bytes())
        .collect::<Vec<_>>();
    Some(format!("{:?} {names:?}", name.as_bytes()))
}

fn fieldless(aliases: &crate::aliases::Aliases, errors: Errors) -> Option<String> {
    aliases.fieldless_enum(errors).then_some(())?;
    enum_names(aliases, errors)
}

enum PayloadFamily {
    Numbered(usize),
    Located(Errors),
}

fn payload_family(aliases: &crate::aliases::Aliases, errors: Errors) -> Option<PayloadFamily> {
    use crate::recover::Field;
    let (_, _, variants) = aliases.enums().find(|(member, _, _)| *member == errors)?;
    let mut payloads = (0..variants.len()).filter_map(|i| Some((i, aliases.payload(errors, i)?)));
    let (index, payload) = payloads.next()?;
    if payloads.next().is_some()
        || !matches!(payload.first, Field::Value(value) if value.shape() == ResultShape::USIZE)
    {
        return None;
    }
    match payload.second {
        None => Some(PayloadFamily::Numbered(index)),
        Some(problem) if variants.len() == 1 && aliases.fieldless_enum(problem) => {
            Some(PayloadFamily::Located(problem))
        }
        Some(_) => None,
    }
}

fn family_type(aliases: &crate::aliases::Aliases, errors: Errors) -> Option<String> {
    let family = payload_family(aliases, errors)?;
    let names = enum_names(aliases, errors)?;
    Some(match family {
        PayloadFamily::Numbered(index) => format!("(.numbered {names} {index})"),
        PayloadFamily::Located(problem) => {
            format!("(.located {names} {})", enum_names(aliases, problem)?)
        }
    })
}

fn word_pair(t: Ty, aliases: &crate::aliases::Aliases) -> bool {
    let Ty::Record(r) = t else { return false };
    let decl = aliases.records.get(r);
    decl.fields.len() == 2
        && decl
            .fields
            .iter()
            .all(|f| f.ty == Ty::Usize && f.requirement.is_none())
}

fn mutable_cell(t: Ty, aliases: &crate::aliases::Aliases) -> Option<&'static str> {
    let record = match t {
        Ty::SelfRef(record, Some(_))
        | Ty::Receiver(_, Some(record), crate::ownership::Access::Exclusive) => record,
        _ => return None,
    };
    let decl = aliases.records.get(record);
    let [field] = decl.fields.as_slice() else {
        return None;
    };
    match (field.ty, &field.requirement) {
        (Ty::Usize, None) => Some(".cell"),
        (Ty::Bool, None) => Some(".boolCell"),
        _ => None,
    }
}

fn byte_cursor(t: Ty, aliases: &crate::aliases::Aliases) -> bool {
    let record = match t {
        Ty::Record(r) => r,
        Ty::SelfRef(r, writes @ Some(_))
            if (0..2).all(|i| {
                aliases.writes.access(writes, i) == crate::ownership::Access::Exclusive
            }) =>
        {
            r
        }
        _ => return false,
    };
    matches!(aliases.records.get(record).fields.as_slice(), [data, at]
        if data.ty == Ty::Bytes && at.ty == Ty::Usize
            && data.requirement.is_none() && at.requirement.is_none())
}

const OPTIONAL_BYTES: Ty = Ty::Optional(OptionItem::View(View::Bytes));

fn ty(t: Ty, aliases: &crate::aliases::Aliases, machine: bool) -> Option<String> {
    match t {
        Ty::Bool => Some(".bool"),
        Ty::U8 => Some(".u8"),
        Ty::Int => Some(".int"),
        Ty::U32 => Some(".u32"),
        Ty::U64 => Some(".u64"),
        Ty::Usize => Some(".usize"),
        Ty::Bytes => Some(".bytes"),
        Ty::Arguments => Some(".arguments"),
        Ty::Unit => Some(".unit"),
        Ty::Enum(id) if machine => {
            let schema = fieldless(aliases, aliases.enum_member(id))?;
            return Some(format!("(.tag {schema})"));
        }
        Ty::Record(r) if machine && word_pair(t, aliases) => {
            return Some(format!(
                "(.wordPair {:?})",
                aliases.records.get(r).name.as_bytes()
            ));
        }
        Ty::Error(member) if machine => {
            if let Some(schema) = fieldless(aliases, member) {
                return Some(format!("(.tag {schema})"));
            }
            return Some(format!("(.cause {})", family_type(aliases, member)?));
        }
        Ty::Optional(OptionItem::U8) => Some(".optionalByte"),
        Ty::Result(payload, errors)
            if matches!(payload, ResultShape::Scalar(_) | ResultShape::OptionalByte)
                || machine
                    && matches!(payload, ResultShape::Record(_) | ResultShape::Payload(_)) =>
        {
            let family = match errors {
                Errors::WRITE => ".write".into(),
                Errors::READ => ".read".into(),
                Errors::MEMORY => ".memory".into(),
                e if e == Errors::READ.union(Errors::WRITE).union(Errors::MEMORY) => {
                    ".stream".into()
                }
                e if e == Errors::READ.union(Errors::BOUNDS).union(Errors::MEMORY) => {
                    ".readBoundsMemory".into()
                }
                Errors::BOUNDS => ".bounds".into(),
                Errors::OVERFLOW => ".overflow".into(),
                e if payload == ResultShape::UNIT && write_failure(aliases, e) => {
                    ".writeFailure".into()
                }
                _ if machine && !aliases.fieldless_enum(errors) => family_type(aliases, errors)?,
                _ => format!("(.declared {})", fieldless(aliases, errors)?),
            };
            return Some(format!(
                "(.result {} {family})",
                ty(payload.ty(), aliases, machine)?
            ));
        }
        Ty::RustOwner(..)
        | Ty::Enum(..)
        | Ty::Union(..)
        | Ty::Receiver(..)
        | Ty::SelfRef(..)
        | Ty::Fields(..)
        | Ty::Record(..)
        | Ty::Parameter(_)
        | Ty::Variable
        | Ty::Never
        | Ty::Error(..)
        | Ty::BorrowedError(..)
        | Ty::Text
        | Ty::TextParts
        | Ty::RecordSlice(_)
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
    .map(str::to_owned)
}

fn capture_type(ty: Ty, span: &Span) -> Result<&'static str> {
    match ty {
        Ty::Usize => Ok(".usize"),
        Ty::ByteArray => Ok(".array"),
        _ => Err(Error::new(
            span.clone(),
            "Lean export only supports handler captures of &mut usize and &mut [u8]",
        )),
    }
}

enum Origin {
    Definition,
    Instruction { block: usize, offset: usize },
    Exit { block: usize },
}

// Parameters come first. Number the remaining slots on first use and blocks
// in breadth-first order. Arena allocation order is not part of the subject.
struct Graph<'a, 's> {
    machine: bool,
    instance: Instance,
    selection: &'s mut Selection<'a>,
    program: &'a Program,
    body: &'a Body,
    slots: la_arena::ArenaMap<LocalId, usize>,
    types: Vec<String>,
    provider_slots: Vec<std::ops::Range<usize>>,
    blocks: la_arena::ArenaMap<BlockId, usize>,
    queue: Vec<BlockId>,
    sites: Vec<(Origin, Span)>,
}

impl Graph<'_, '_> {
    fn checked_type(&self, t: Ty, span: &Span) -> Result<String> {
        ty(t, &self.program.aliases, self.machine).ok_or_else(|| {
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
        let ty = self.body.locals[id].0;
        self.types.push(match ty {
            Ty::ByteArray => ".array".into(),
            OPTIONAL_BYTES => ".optionalBytes".into(),
            Ty::Record(_) if byte_cursor(ty, &self.program.aliases) => ".cursor".into(),
            Ty::SelfRef(..) if byte_cursor(ty, &self.program.aliases) => ".cursorRef".into(),
            t if let Some(cell) = mutable_cell(t, &self.program.aliases) => cell.into(),
            Ty::Error(Errors::WRITE) => ".writeError".into(),
            Ty::Buffer(storage) if storage.view == View::Bytes => ".buffer".into(),
            Ty::Allocator(_) => ".allocator".into(),
            _ => self.checked_type(ty, span)?,
        });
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

    fn op(&mut self, op: &Op, dest: Ty, span: &Span, param_count: usize) -> Result<String> {
        let program = self.program;
        let locals = &self.body.locals;
        let machine = self.machine;
        let aliases = &program.aliases;
        let variant = |t| match t {
            Ty::Error(member) | Ty::Result(_, member)
                if machine && payload_family(aliases, member).is_some() =>
            {
                Some(member)
            }
            _ => None,
        };
        let mut slot = |id| self.local(id, span);
        let unsupported =
            |name| Error::new(span.clone(), format!("Lean export does not support {name}"));
        Ok(match *op {
            Op::Constant(n) if dest == Ty::Int => {
                format!(".signed ({})", dest.signed_value(n).unwrap())
            }
            Op::Constant(n) => format!(".constant {n}"),
            Op::Bytes(ref xs) => format!(".bytes {xs:?}"),
            Op::Copy(x)
                if dest == Ty::Error(Errors::WRITE)
                    && matches!(locals[x].0, Ty::Result(_, Errors::WRITE)) =>
            {
                format!(".writeCause {}", slot(x)?)
            }
            Op::PairError([n, e], c)
                if c.index == 0 && write_failure(&program.aliases, c.member) =>
            {
                format!(".uncertain {} {}", slot(n)?, slot(e)?)
            }
            Op::ScalarError(n, c) if c.index == 1 && write_failure(&program.aliases, c.member) => {
                format!(".writeZero {}", slot(n)?)
            }
            Op::ScalarError(x, c) if variant(dest) == Some(c.member) => {
                format!(".variantCtor {} [{}]", c.index, slot(x)?)
            }
            Op::PairError([x, y], c) if variant(dest) == Some(c.member) => {
                format!(".variantCtor {} [{}, {}]", c.index, slot(x)?, slot(y)?)
            }
            Op::UnwrapError(x, index) if variant(locals[x].0).is_some() => {
                format!(".unwrapField {} {index}", slot(x)?)
            }
            Op::Record(ref fields) if machine && word_pair(dest, aliases) => {
                format!(".wordPair {} {}", slot(fields[0])?, slot(fields[1])?)
            }
            Op::Field(x, index) if machine && word_pair(locals[x].0, aliases) => {
                format!(".wordField {} {index}", slot(x)?)
            }
            Op::Record(ref fields) if byte_cursor(dest, &program.aliases) => {
                format!(".cursor {} {}", slot(fields[0])?, slot(fields[1])?)
            }
            Op::Copy(x) if byte_cursor(dest, &program.aliases) => {
                let src = slot(x)?;
                match (locals[x].0, dest) {
                    (Ty::Record(r), Ty::SelfRef(s, _)) if r == s => (),
                    (t @ Ty::SelfRef(..), _) if t == dest && src < param_count => (),
                    _ => return Err(unsupported("cursor copies or temporary reborrows")),
                }
                format!(".borrow {src}")
            }
            Op::Take(_) if byte_cursor(dest, &program.aliases) => {
                return Err(unsupported("cursor moves"));
            }
            Op::Field(x, 0) if byte_cursor(locals[x].0, &program.aliases) => {
                format!(".cursorData {}", slot(x)?)
            }
            Op::Field(x, 1) if byte_cursor(locals[x].0, &program.aliases) => {
                format!(".cursorOffset {}", slot(x)?)
            }
            Op::StoreField(x, 1, v) if byte_cursor(locals[x].0, &program.aliases) => {
                format!(".setOffset {} {}", slot(x)?, slot(v)?)
            }
            Op::Copy(x) if mutable_cell(dest, &program.aliases).is_some() => {
                format!(".borrow {}", slot(x)?)
            }
            Op::Field(x, 0) if mutable_cell(locals[x].0, &program.aliases).is_some() => {
                format!(".loadField {}", slot(x)?)
            }
            Op::StoreField(x, 0, v) if mutable_cell(locals[x].0, &program.aliases).is_some() => {
                format!(".storeField {} {}", slot(x)?, slot(v)?)
            }
            Op::Copy(x) if dest == Ty::Optional(OptionItem::U8) && locals[x].0 == Ty::U8 => {
                format!(".someByte {}", slot(x)?)
            }
            Op::Copy(x) if dest == OPTIONAL_BYTES && locals[x].0 == Ty::Bytes => {
                format!(".someBytes {}", slot(x)?)
            }
            Op::NoView if dest == OPTIONAL_BYTES => ".noBytes".into(),
            Op::NoView if dest == Ty::Optional(OptionItem::U8) => ".noByte".into(),
            Op::IsSome(x)
                if matches!(locals[x].0, Ty::Optional(OptionItem::U8) | OPTIONAL_BYTES) =>
            {
                format!(".isSome {}", slot(x)?)
            }
            Op::Copy(x)
                if matches!((locals[x].0, dest), (Ty::Result(..), Ty::Result(..)))
                    && locals[x].0 != dest =>
            {
                format!(".copyResult {}", slot(x)?)
            }
            Op::Copy(x)
                if machine
                    && locals[x].0 != dest
                    && matches!((locals[x].0, dest), (Ty::Error(_), _) | (_, Ty::Error(_))) =>
            {
                return Err(unsupported(
                    "conversion between a result and a standalone error",
                ));
            }
            Op::Copy(x) => format!(".copy {}", slot(x)?),
            Op::Take(x) => format!(".take {}", slot(x)?),
            Op::Len(x) => format!(".len {}", slot(x)?),
            Op::Not(x) => format!(".neg {}", slot(x)?),
            Op::Index(x, k) => format!(".index {} {}", slot(x)?, slot(k)?),
            Op::Binary(_, x, _) | Op::WrappingAdd(x, _) | Op::CheckedAdd(x, _)
                if locals[x].0 == Ty::Int =>
            {
                return Err(unsupported("Int binary operations"));
            }
            Op::WrappingAdd(x, y) => format!(".binary .wrappingAdd {} {}", slot(x)?, slot(y)?),
            Op::Binary(b, x, y) => {
                let name = match b {
                    Binary::Add => "add",
                    Binary::Sub => "sub",
                    Binary::Mul => "mul",
                    Binary::Div => "div",
                    Binary::Rem => "rem",
                    Binary::Lt => "lt",
                    Binary::Le => "le",
                    Binary::Gt => "gt",
                    Binary::Ge => "ge",
                    Binary::Eq => "eq",
                    Binary::Ne => "ne",
                };
                format!(".binary .{name} {} {}", slot(x)?, slot(y)?)
            }
            Op::Call(ref target, ref args, _) => {
                if let Target::Operation {
                    service,
                    slot: method,
                    ..
                } = *target
                    && calls::host_stdout(program, service)
                {
                    match program.interfaces[service].operations[method].name.as_str() {
                        "write" => return Ok(format!(".writePrefix {}", slot(args[0])?)),
                        "writeWhenReady" => {
                            return Ok(format!(".writeWhenReady {}", slot(args[0])?));
                        }
                        _ => {}
                    }
                }
                let mut operands = Vec::new();
                let target = self.target(target, &mut operands, span)?;
                for &id in args {
                    operands.push(self.local(id, span)?);
                }
                format!(".call {target} {operands:?}")
            }
            Op::CheckedAdd(x, y) => format!(".binary .checkedAdd {} {}", slot(x)?, slot(y)?),
            Op::GetByte(x, k) => format!(".getByte {} {}", slot(x)?, slot(k)?),
            Op::Ok(x) => format!(".ok {}", slot(x)?),
            Op::Payload(x) | Op::ReadSuccess(x)
                if matches!(
                    locals[x].0,
                    Ty::Optional(OptionItem::U8) | OPTIONAL_BYTES | Ty::Result(..)
                ) =>
            {
                format!(".payload {}", slot(x)?)
            }
            Op::IsCase(x, case) => {
                let errors = match locals[x].0 {
                    Ty::Result(_, errors) => errors,
                    Ty::Error(errors) if variant(locals[x].0).is_some() => errors,
                    _ => return Err(unsupported("this result pattern")),
                };
                let test = match case {
                    Case::Variant(member, i) if variant(locals[x].0) == Some(member) => {
                        format!("(.variant {i})")
                    }
                    Case::Wrapped(c) if variant(locals[x].0) == Some(c.member) => {
                        format!("(.variant {})", c.index)
                    }
                    Case::Ok(None) => ".ok".into(),
                    Case::Ok(Some(value)) => format!("(.boolean {value})"),
                    Case::Err(group) if group == errors => ".error".into(),
                    Case::Err(Errors::BOUNDS) => ".bounds".into(),
                    Case::Io(io) => io_variant(io),
                    Case::OkMember(_) | Case::Variant(..) | Case::Wrapped(_) | Case::Err(_) => {
                        return Err(unsupported("this result pattern"));
                    }
                };
                format!(".isCase {} {test}", slot(x)?)
            }
            Op::Failure(crate::stream::Failure::BoundsError) => ".error .bounds".into(),
            Op::Failure(crate::stream::Failure::Overflow) => ".error .overflow".into(),
            Op::Failure(crate::stream::Failure::OutOfMemory) => ".error .memory".into(),
            Op::Failure(crate::stream::Failure::Variant(member, index))
                if variant(dest) == Some(member) =>
            {
                format!(".variantCtor {index} []")
            }
            Op::Failure(crate::stream::Failure::Variant(member, index))
                if machine && dest == Ty::Error(member) && aliases.fieldless_enum(member) =>
            {
                format!(".constant {index}")
            }
            Op::Failure(crate::stream::Failure::Variant(member, index)) => {
                let schema = fieldless(&program.aliases, member)
                    .ok_or_else(|| unsupported("this error variant"))?;
                format!(".error (.variant {schema} {index})")
            }
            Op::Failure(cause) => {
                let variant = crate::recover::IoVariant::ALL
                    .into_iter()
                    .find(|v| v.1 == cause)
                    .ok_or_else(|| unsupported("this error variant"))?;
                format!(".error {}", io_variant(variant))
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
            Op::Array(crate::moves::ArrayInit::Fill(byte), n) => format!(".fill {byte} {n}"),
            Op::Array(crate::moves::ArrayInit::Copy(src), n) => {
                format!(".copyArray {} {n}", slot(src)?)
            }
            Op::Store(x, k, b) => format!(".storeByte {} {} {}", slot(x)?, slot(k)?, slot(b)?),
            Op::Slice(x, a, b) => format!(".slice {} {} {}", slot(x)?, slot(a)?, slot(b)?),
            Op::Abort => return Err(unsupported("abort")),
            Op::Rust(crate::adr_0092_binding_generation::Operation::Invoke(index), ref args) => {
                let args = args.iter().map(|&x| slot(x)).collect::<Result<Vec<_>>>()?;
                format!(".call {} {args:?}", self.rust_target(index, span)?)
            }
            Op::Rust(..) => return Err(unsupported("Rust imports")),
            Op::FloatBinary(..) => return Err(unsupported("floating point")),
            Op::Utf8(..)
            | Op::Utf8Offset(..)
            | Op::Utf8Incomplete(..)
            | Op::SliceText(..)
            | Op::FindText(..)
            | Op::MatchesPath(..)
            | Op::SliceLiteral(..)
            | Op::Concat(..)
            | Op::NoView
            | Op::IsSome(..) => return Err(unsupported("text operations")),
            Op::Read(x) => format!(".stdin {}", slot(x)?),
            Op::Write(LineOutput::Stdout, x) => format!(".stdout {}", slot(x)?),
            Op::EmptyBuffer => ".emptyBuffer".into(),
            Op::BufferView(x) => format!(".bufferView {}", slot(x)?),
            Op::Clear(place) if place.field.is_none() => format!(".clear {}", slot(place.local)?),
            Op::Append {
                buffer,
                bytes,
                allocator: Some(a),
            } if buffer.field.is_none() => format!(
                ".grow {} {} {}",
                slot(buffer.local)?,
                slot(bytes)?,
                slot(a)?
            ),
            Op::Free { buffer, allocator } => {
                format!(".free {} {}", slot(buffer)?, slot(allocator)?)
            }
            Op::LendFields(..)
            | Op::StoreField(..)
            | Op::ByteRef(..)
            | Op::FieldAddress(..)
            | Op::LoadRef(..)
            | Op::StoreRef(..)
            | Op::FixedArena(..)
            | Op::OpenArena(..)
            | Op::Reset(..)
            | Op::MoveBuffer(..)
            | Op::Clear(..)
            | Op::Swap(..)
            | Op::Append { .. }
            | Op::Record(..)
            | Op::Field(..)
            | Op::FieldView(..)
            | Op::Pair(..)
            | Op::Part(..) => return Err(unsupported("aggregate or storage operations")),
            Op::Inject(..)
            | Op::IsMember(..)
            | Op::Payload(..)
            | Op::ReadSuccess(..)
            | Op::PanicCode(..)
            | Op::SetInfoExit(..)
            | Op::IsInfoExit(..)
            | Op::EnumError(..)
            | Op::ScalarError(..)
            | Op::WrapError(..)
            | Op::Recovery(..)
            | Op::PairError(..)
            | Op::UnwrapError(..) => return Err(unsupported("union or result operations")),
            Op::Write(LineOutput::Stderr, _)
            | Op::LendFile(..)
            | Op::FileAppend(..)
            | Op::FileAppendSome(..)
            | Op::SyncFile(..)
            | Op::FileRead(..)
            | Op::OpenFile { .. }
            | Op::CloseFile(..) => return Err(unsupported("I/O")),
        })
    }

    fn parameters(&self, sig: &Signature) -> Result<String> {
        Ok(sig
            .params
            .iter()
            .map(|(_, t)| self.checked_type(*t, &sig.span))
            .collect::<Result<Vec<_>>>()?
            .join(", "))
    }

    fn bind_parameters(&mut self, sig: &Signature) -> Result<String> {
        // Helpers receive each provider's captures before their own parameters.
        // Methods already have local IDs for their captures in the checked body.
        for provider in &self.instance.providers {
            let start = self.types.len();
            if let Some((owner, index)) = *provider {
                let installer = &self.program.bodies[owner];
                let installation = &installer.installations[index];
                for &id in &installation.captures {
                    self.types
                        .push(capture_type(installer.locals[id].0, &installation.span)?.into());
                }
            }
            self.provider_slots.push(start..self.types.len());
        }
        let mut locals = self.body.locals.iter();
        for (id, local) in locals.by_ref().take(sig.captures.len()) {
            self.slots.insert(id, self.types.len());
            self.types.push(capture_type(local.0, &sig.span)?.into());
        }
        let mut params: Vec<_> = self
            .types
            .iter()
            .map(|t| format!("(.capture {t})"))
            .collect();
        let root = self.instance == self.selection.queue[0];
        let mut allocator = false;
        let mut root_array = false;
        for (id, local) in locals.take(sig.params.len()) {
            match local.0 {
                Ty::Allocator(_) if !allocator => allocator = true,
                Ty::ByteArray if !root => (),
                Ty::ByteArray if self.machine && !root_array => root_array = true,
                Ty::SelfRef(..) if byte_cursor(local.0, &self.program.aliases) => (),
                t if mutable_cell(t, &self.program.aliases).is_some() => (),
                t => {
                    self.checked_type(t, &sig.span)?;
                }
            }
            let slot = self.local(id, &sig.span)?;
            params.push(self.types[slot].clone());
        }
        Ok(params.join(", "))
    }

    fn encode(&mut self, sig: &Signature) -> Result<String> {
        let body = self.body;
        let result = if sig.result == OPTIONAL_BYTES
            && matches!(sig.from.as_slice(), [src] if src.field.is_none()
                && matches!(sig.params[src.param].1, Ty::SelfRef(..))
                && byte_cursor(sig.params[src.param].1, &self.program.aliases))
        {
            ".optionalBytes".into()
        } else {
            self.checked_type(sig.result, &sig.span)?
        };
        let params = self.bind_parameters(sig)?;
        let param_count = self.types.len();
        self.block(body.entry);
        let mut blocks = Vec::new();
        while let Some(&id) = self.queue.get(blocks.len()) {
            let b = &body.blocks[id];
            let block = blocks.len();
            let mut code = Vec::new();
            for (offset, inst) in b.instructions.iter().enumerate() {
                let span = &body.sites[inst.site];
                if body.locals[inst.dest].0 == Ty::ByteArray
                    && !matches!(inst.op, Op::Array(..) | Op::Slice(..))
                {
                    return Err(Error::new(
                        span.clone(),
                        "Lean export does not support mutable array aliases",
                    ));
                }
                let op = self.op(&inst.op, body.locals[inst.dest].0, span, param_count)?;
                let dest = self.local(inst.dest, span)?;
                self.sites
                    .push((Origin::Instruction { block, offset }, span.clone()));
                code.push(format!("⟨{dest}, {op}⟩"));
            }
            let span = &body.sites[b.site];
            self.sites.push((Origin::Exit { block }, span.clone()));
            let exit = match b.exit {
                Exit::Return(Some(x)) if body.locals[x].0 != sig.result => {
                    format!(".retError {}", self.local(x, span)?)
                }
                Exit::Return(Some(x)) => format!(".ret {}", self.local(x, span)?),
                Exit::Jump(b) => format!(".jump {}", self.block(b)),
                Exit::Branch { test, yes, no } => format!(
                    ".branch {} {} {}",
                    self.local(test, span)?,
                    self.block(yes),
                    self.block(no)
                ),
                Exit::Propagate {
                    result,
                    dest,
                    success,
                    failure,
                } => format!(
                    ".propagate {} {} {} {}",
                    self.local(result, span)?,
                    self.local(dest, span)?,
                    self.block(success),
                    self.block(failure)
                ),
                Exit::Return(None) => ".retUnit".into(),
                Exit::Diverge => {
                    return Err(Error::new(
                        span.clone(),
                        "Lean export does not support this exit",
                    ));
                }
            };
            blocks.push(format!("⟨[{}], {exit}⟩", code.join(", ")));
        }
        Ok(format!(
            "⟨[{params}], {result}, [{}], [\n  {}]⟩",
            self.types.join(", "),
            blocks.join(",\n  ")
        ))
    }
}

pub struct Export {
    pub data: String,
    pub map: String,
    pub layouts: Vec<Layout>,
}

pub struct Layout {
    pub function: usize,
    pub blocks: la_arena::ArenaMap<BlockId, usize>,
    pub slots: la_arena::ArenaMap<LocalId, usize>,
}

pub fn locate(
    program: &Program,
    sources: &Sources,
    item: &str,
) -> std::result::Result<usize, String> {
    let (path, name) = item
        .rsplit_once("::")
        .map_or((None, item), |(path, name)| (Some(path), name));
    let files = sources.diagnostic_sources().collect::<Vec<_>>();
    let file_id = |span: &Span| files.partition_point(|(_, _, base)| *base <= span.start) - 1;
    let mut candidates = program.signatures.iter().enumerate().filter(|(_, sig)| {
        declaration_name(&sig.name) == name
            && path.is_none_or(|p| files[file_id(&sig.span)].0.ends_with(p))
    });
    let (index, _) = candidates
        .next()
        .ok_or_else(|| format!("no checked function named {item}"))?;
    if candidates.next().is_some() {
        return Err(format!("ambiguous function {item}, select FILE.alu::NAME"));
    }
    Ok(index)
}

pub fn extract(
    program: &Program,
    sources: &Sources,
    item: &str,
    assumptions: &[String],
) -> std::result::Result<Export, String> {
    extract_with_mode(program, sources, item, assumptions, false)
}

pub fn extract_with_mode(
    program: &Program,
    sources: &Sources,
    item: &str,
    assumptions: &[String],
    machine: bool,
) -> std::result::Result<Export, String> {
    let index = locate(program, sources, item)?;
    let sig = &program.signatures[index];
    let files = sources.diagnostic_sources().collect::<Vec<_>>();
    let file_id = |span: &Span| files.partition_point(|(_, _, base)| *base <= span.start) - 1;
    calls::check_contract(sig, calls::Site::Boundary).map_err(|e| e.render_files(sources))?;
    let mut selection = Selection::new(index, sig, assumptions);
    let mut definitions = Vec::new();
    let mut layouts = Vec::new();
    let mut sites = Vec::new();
    while let Some(instance) = selection.queue.get(definitions.len()).cloned() {
        let sig = &program.signatures[instance.function];
        let mut graph = Graph {
            machine,
            program,
            body: &program.bodies[instance.function],
            instance,
            selection: &mut selection,
            slots: Default::default(),
            types: vec![],
            provider_slots: vec![],
            blocks: Default::default(),
            queue: vec![],
            sites: vec![(Origin::Definition, sig.span.clone())],
        };
        let function = definitions.len();
        definitions.push(graph.encode(sig).map_err(|e| e.render_files(sources))?);
        layouts.push(Layout {
            function: graph.instance.function,
            blocks: graph.blocks,
            slots: graph.slots,
        });
        sites.extend(
            graph
                .sites
                .into_iter()
                .map(|(origin, span)| (function, origin, span)),
        );
    }
    let models = selection.assumptions()?;
    let data = format!(
        "⟨{}, {}, [{}], [{models}]⟩",
        targets::current().bits,
        definitions[0],
        definitions[1..].join(",\n  ")
    );
    let mut map = String::new();
    let mut previous = None;
    for (function, origin, span) in sites {
        let i = file_id(&span);
        let (file, _, base) = files[i];
        if previous != Some(i) {
            writeln!(map, "-- file {:?}", file.as_os_str().as_encoded_bytes()).unwrap();
            previous = Some(i);
        }
        let range = sources.original_span(i, span.start - base..span.end - base);
        match origin {
            Origin::Definition => write!(map, "-- def {function}"),
            Origin::Instruction { block, offset } => {
                write!(map, "-- inst {function} {block} {offset}")
            }
            Origin::Exit { block } => write!(map, "-- exit {function} {block}"),
        }
        .unwrap();
        writeln!(map, " {} {}", range.start, range.end).unwrap();
    }
    Ok(Export { data, map, layouts })
}

impl Export {
    pub fn render(&self) -> String {
        let Self { data, map, .. } = self;
        let semantic = blake3::hash(format!("Alunan.V3\n{data}").as_bytes());
        let source = blake3::hash(map.as_bytes());
        format!(
            "import Alunan\nopen Alunan.V3\nnamespace Subject\n-- graph {semantic}\n-- source map {source}\ndef program : Program := {data}\ntheorem checked : program.wellFormed = true := by decide +kernel\nend Subject\n{map}"
        )
    }
}

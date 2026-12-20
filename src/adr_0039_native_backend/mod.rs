mod emitc;
mod entry;
mod frames;
pub mod llvm;

use crate::{
    compiler::Program,
    data::*,
    effects::{Effect, HostService, Provider},
    patterns::Case,
    stream::Failure,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

fn paired(t: Ty) -> bool {
    matches!(t, Ty::Error(e) | Ty::BorrowedError(e) | Ty::Result(_, e) if e.paired())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RecoveryLayout {
    Pair,
    WithScalar,
    WithBuffer,
}

fn recovery_layout(t: Ty) -> RecoveryLayout {
    if !t.finish_recovery() {
        // Only one alternative is live. A buffer fits in the space
        // already needed for the error and the returned resource.
        RecoveryLayout::Pair
    } else if t.buffer_result() {
        RecoveryLayout::WithBuffer
    } else {
        RecoveryLayout::WithScalar
    }
}

fn union_width(set: crate::unions::Scalars) -> usize {
    if set.members().any(|s| {
        matches!(
            s,
            Scalar::Int | Scalar::I64 | Scalar::U64 | Scalar::Usize | Scalar::Float
        )
    }) {
        8
    } else if set.contains(Scalar::U32) {
        4
    } else {
        1
    }
}

// The interpreter charges the target C array stride, including tail padding.
pub(crate) fn record_layout(
    aliases: &crate::aliases::Aliases,
    record: crate::adr_0035_library_policies::Record,
) -> Option<std::alloc::Layout> {
    use std::alloc::Layout;

    let fields = &aliases.records.get(record).fields;
    if fields.is_empty() {
        return Some(Layout::new::<u8>());
    }
    let word = crate::adr_0069_compilation_targets::current().bits as usize / 8;
    let mut layout = Layout::new::<()>();
    for field in fields {
        let member = match field.ty {
            Ty::Record(inner) => record_layout(aliases, inner)?,
            Ty::Union(set) => {
                let width = union_width(set);
                Layout::from_size_align(width * 2, width).ok()?
            }
            ty => {
                let size = match ty {
                    Ty::Unit | Ty::U8 | Ty::Bool => 1,
                    Ty::Enum(id) if id.variants <= 256 => 1,
                    Ty::Enum(id) if id.variants <= 65536 => 2,
                    Ty::Enum(_) | Ty::Int | Ty::Usize => word,
                    Ty::U32 => 4,
                    Ty::U64 | Ty::I64 | Ty::Float => 8,
                    _ => unreachable!("checked sequence element"),
                };
                Layout::from_size_align(size, size).ok()?
            }
        };
        layout = layout.extend(member).ok()?.0;
    }
    Some(layout.pad_to_align())
}

fn enum_tag(t: Ty) -> Option<u32> {
    match t {
        Ty::Error(e) | Ty::BorrowedError(e) if e.single() => Some(e.tag()),
        Ty::Result(ResultShape::Payload(e), _) => Some(e.tag()),
        _ => None,
    }
}

#[derive(Default)]
struct RecordEnums {
    by_tag: BTreeMap<u32, BTreeSet<usize>>,
}

impl RecordEnums {
    fn tag(&self, t: Ty) -> Option<u32> {
        enum_tag(t).filter(|tag| self.by_tag.contains_key(tag))
    }

    fn ty(&self, t: Ty) -> std::borrow::Cow<'static, str> {
        match self.tag(t) {
            Some(tag) => format!("Enum{tag}").into(),
            None => ty(t),
        }
    }
}

fn ty(t: Ty) -> std::borrow::Cow<'static, str> {
    match t {
        Ty::Fields(r, None) => return format!("P{}", r.id).into(),
        Ty::Fields(r, Some(id)) => return format!("P{}_{id}", r.id).into(),
        Ty::SelfRef(r, Some(_)) => return format!("R{} *", r.id).into(),
        Ty::Record(r) => return format!("R{}", r.id).into(),
        Ty::Receiver(_, Some(r), crate::ownership::Access::Exclusive) => {
            return format!("R{} *", r.id).into();
        }
        Ty::Receiver(_, Some(r), _) | Ty::SelfRef(r, _) => {
            return format!("const R{} *", r.id).into();
        }
        Ty::Receiver(_, None, _) | Ty::Parameter(_) | Ty::Variable => {
            unreachable!("uninstantiated type")
        }
        Ty::SelectedField(scalar, access) => {
            let qualifier = if access == crate::ownership::Access::Shared {
                "const "
            } else {
                ""
            };
            return format!("{qualifier}{} *", ty(scalar.ty())).into();
        }
        Ty::FieldRef | Ty::ResultRef | Ty::SelectedStorage(_, crate::ownership::Access::Shared) => {
            unreachable!("erased field reference")
        }
        Ty::Union(set) => match union_width(set) {
            1 => "ByteUnion",
            4 => "U32Union",
            _ => "ScalarUnion",
        },
        Ty::Never => "void",
        Ty::Bool => "_Bool",
        Ty::Enum(id) if id.variants <= 256 => "uint8_t",
        Ty::Enum(id) if id.variants <= 65536 => "uint16_t",
        Ty::Enum(_) => "size_t",
        Ty::Unit | Ty::U8 => "uint8_t",
        Ty::U32 => "uint32_t",
        Ty::U64 => "uint64_t",
        Ty::I64 => "int64_t",
        Ty::Usize => "size_t",
        Ty::Int => "intptr_t",
        Ty::Float => "double",
        Ty::Optional(OptionItem::U8) => "uint16_t",
        Ty::Optional(_) | Ty::Text | Ty::Bytes => "Bytes",
        Ty::TextParts => "TextParts",
        Ty::RecordSlice(r) => return format!("Parts{}", r.id).into(),
        Ty::Arguments => "Arguments",
        Ty::ByteArray => "Array",
        Ty::SlicePair => "SlicePair",
        Ty::ResultPair(pair) => match pair.types().map(paired) {
            [false, false] => "ResultPair",
            [true, false] => "WideLeftPair",
            [false, true] => "WideRightPair",
            [true, true] => "WidePair",
        },
        Ty::ByteRef(crate::ownership::Access::Shared) => "const uint8_t *",
        Ty::ByteRef(crate::ownership::Access::Exclusive) => "uint8_t *",
        Ty::RecoveryPair(r, _) | Ty::Result(ResultShape::Recovery(r, _), _) => {
            let name = match recovery_layout(t) {
                RecoveryLayout::Pair => "Recovery",
                RecoveryLayout::WithScalar => "WideRecovery",
                RecoveryLayout::WithBuffer => "BufferRecovery",
            };
            return format!("{name}{}", r.id).into();
        }
        Ty::Result(ResultShape::Record(r), e) if e.owns() => {
            return format!("WideRecordResult{}", r.id).into();
        }
        Ty::Result(ResultShape::Record(r), _) => return format!("RecordResult{}", r.id).into(),
        Ty::Result(ResultShape::File(_), e) if e.owns() => "WideOpenResult",
        Ty::Result(ResultShape::File(_), _) => "OpenResult",
        Ty::Result(ResultShape::RustOwner(_), _) => "RustResult",
        Ty::Result(ResultShape::Text, _) => "TextResult",
        Ty::Result(ResultShape::Nested(_, e), _) if e.paired() => "WideNestedResult",
        Ty::Result(ResultShape::Nested(..), _) => "NestedResult",
        Ty::Result(ResultShape::Buffer(_), e) if e.owns() => "WideBufferResult",
        Ty::Result(ResultShape::Buffer(_), _) => "BufferResult",
        Ty::Result(..) | Ty::Error(_) | Ty::BorrowedError(_) if paired(t) => "WideResult",
        Ty::Result(..) | Ty::Error(_) | Ty::BorrowedError(_) => "Result",
        Ty::Buffer(_) | Ty::SelectedStorage(_, crate::ownership::Access::Exclusive) => "Buffer *",
        Ty::AppendFile(s) if s.read_only => "Reader",
        Ty::AppendFile(_) => "Writer",
        Ty::OwnedFile(_) => "OwnedFile",
        Ty::RustOwner(_) => "void *",
        Ty::Capability(..) => "Capability",
        Ty::AppendDir(_) => "Directory",
        Ty::Arena => "Arena *",
        Ty::Allocator(_) => "Allocator *",
    }
    .into()
}

fn local(id: LocalId) -> String {
    format!("v{}", id.into_raw().into_u32())
}
fn label(id: BlockId) -> String {
    format!("b{}", id.into_raw().into_u32())
}
fn provider(p: Provider) -> String {
    match p {
        Provider::Parameter(i) => format!("s{i}"),
        Provider::Local(i) => format!("h{i}"),
    }
}

#[derive(Clone, Copy)]
struct Locals {
    captures: usize,
    mlir: bool,
}

impl Locals {
    fn name(self, id: LocalId) -> String {
        if (id.into_raw().into_u32() as usize) < self.captures {
            format!("(*env->{})", local(id))
        } else if self.mlir {
            // EmitC reserves v1, v2, ... for its own temporaries.
            format!("alu_{}", local(id))
        } else {
            local(id)
        }
    }
}

fn tag(member: Errors) -> String {
    match member {
        Errors::READ => "READ_ERROR",
        Errors::WRITE => "WRITE_ERROR",
        Errors::MEMORY => "OUT_OF_MEMORY",
        Errors::FULL => "FULL",
        Errors::OVERFLOW => "OVERFLOW",
        Errors::PANIC => "PANIC_INFO",
        Errors::BOUNDS => "BOUNDS_ERROR",
        _ => return member.tag().to_string(),
    }
    .into()
}

// A propagation or match can widen or narrow the error set. Copy a
// second field only when both layouts can carry a two-field failure.
fn forward(source: String, from: Ty, to: Ty, enums: &RecordEnums) -> String {
    let ty = |t| enums.ty(t);
    if matches!((from, to), (Ty::Union(_), Ty::Union(_))) && ty(from) != ty(to) {
        return format!("({}){{.tag={source}.tag, .value={source}.value}}", ty(to));
    }
    if !matches!(from, Ty::Result(..) | Ty::Error(_) | Ty::BorrowedError(_)) || ty(from) == ty(to) {
        return source;
    }
    let second = if paired(from) && paired(to) {
        format!(
            ", .next_cause={source}.next_cause, .next_variant={source}.next_variant, .next_member={source}.next_member, .second={source}.second"
        )
    } else {
        String::new()
    };
    format!(
        "({}){{.error = {source}.error, .variant = {source}.variant, .cause = {source}.cause, .cause_variant={source}.cause_variant, .member={source}.member, .value = {source}.value{second}}}",
        ty(to)
    )
}

fn member_test(tag: &str, group: crate::unions::Scalars) -> String {
    group
        .members()
        .map(|s| format!("{tag} == {}", s as u8))
        .collect::<Vec<_>>()
        .join(" || ")
}

fn literal(bytes: &[u8]) -> String {
    let data = bytes
        .iter()
        .map(|b| format!("\\x{b:02x}"))
        .collect::<String>();
    format!("(Bytes){{(const uint8_t *)\"{data}\", {}}}", bytes.len())
}

fn file_failure(failure: &Failure, layout: &str) -> String {
    let Failure::Variant(member, index) = failure else {
        unreachable!()
    };
    format!("({layout}){{.error={},.value={index}}}", tag(*member))
}

fn io_code(failure: Failure) -> &'static str {
    use std::io::ErrorKind::*;
    match failure {
        Failure::ReadCancelled | Failure::WriteCancelled => "IO_CANCELLED",
        Failure::WriteClosed => "IO_CLOSED",
        Failure::LineTooLong => "SIZE_MAX",
        Failure::ReadBinding | Failure::WriteBinding => "IO_BINDING",
        Failure::Read(kind) | Failure::Write(kind) => match kind {
            PermissionDenied => "IO_DENIED",
            WouldBlock => "IO_WOULD_BLOCK",
            InvalidData => "IO_ENCODING",
            BrokenPipe => "IO_PIPE",
            StorageFull => "IO_FULL",
            WriteZero => "IO_ZERO",
            QuotaExceeded => "IO_QUOTA",
            Interrupted => "IO_INTR",
            TimedOut => "IO_TIMEOUT",
            ConnectionReset => "IO_RESET",
            NotConnected => "IO_NOT_CONNECTED",
            Other => "0",
            _ => unreachable!("no constructor for this I/O failure"),
        },
        _ => unreachable!("expected an I/O failure"),
    }
}

// On success the variant slot holds the union member or enum variant.
fn success_fields(value: &str, layout: Ty) -> String {
    match layout {
        Ty::Union(_) => format!(".variant={value}.tag, .value={value}.value"),
        Ty::Error(_) => format!(".variant={value}.variant, .value={value}.value"),
        Ty::Float => format!(".value=float_bits({value})"),
        _ => format!(".value={value}"),
    }
}

fn success_payload(result: &str, dest: Ty, enums: &RecordEnums) -> String {
    if let Some(tag) = enums.tag(dest) {
        return format!("retag{tag}({result}, {tag})");
    }
    match dest {
        Ty::Union(_) => format!(
            "({}){{.tag={result}.variant, .value={result}.value}}",
            ty(dest)
        ),
        Ty::Error(member) | Ty::BorrowedError(member) => format!(
            "(Result){{.error={}, .variant={result}.variant, .value={result}.value}}",
            tag(member)
        ),
        Ty::Float => format!("float_value({result}.value)"),
        _ => format!("{result}.value"),
    }
}

fn statement(
    inst: &Instruction,
    body: &Body,
    names: Locals,
    aliases: &crate::aliases::Aliases,
    enums: &RecordEnums,
) -> String {
    let ty = |t| enums.ty(t);
    let local = |id| names.name(id);
    let scalar_bits = |id: LocalId| {
        if body.locals[id].0 == Ty::Float {
            format!("float_bits({})", local(id))
        } else {
            local(id)
        }
    };
    // A union value and a nested error never occupy the same first field.
    let error_value = |id: LocalId| {
        if let Ty::Record(r) = body.locals[id].0 {
            format!(".r{}={}", r.id, local(id))
        } else if matches!(body.locals[id].0, Ty::Union(_)) {
            let from = local(id);
            format!(".cause={from}.tag, .value={from}.value")
        } else {
            format!(".value={}", scalar_bits(id))
        }
    };
    let storage = |p: Place| {
        let base = local(p.local);
        let Some(i) = p.field else { return base };
        match body.locals[p.local].0 {
            Ty::Fields(..) => format!("{base}.f{i}"),
            Ty::SelfRef(..) => format!("(&{base}->f{i})"),
            _ => format!("(&{base}.f{i})"),
        }
    };
    let dst = local(inst.dest);
    let expr = match &inst.op {
        Op::Comptime(..) => unreachable!("comptime calls folded before execution"),
        Op::Rust(crate::adr_0092_binding_generation::Operation::Release(id), args) => {
            format!("alu_rust_release_{}({})", id.0, local(args[0]))
        }
        Op::Rust(crate::adr_0092_binding_generation::Operation::Visit { index, slot }, args) => {
            format!(
                "alu_rust_{index}({}, s{slot}.ctx0, s{slot}.op0)",
                local(args[0])
            )
        }
        Op::Rust(crate::adr_0092_binding_generation::Operation::Invoke(index), args) => {
            let args = args
                .iter()
                .copied()
                .map(local)
                .collect::<Vec<_>>()
                .join(", ");
            format!("alu_rust_{index}({args})")
        }
        Op::Abort => return format!("_Exit({});", crate::adr_0047_abort::STATUS),
        Op::FixedArena(size) => format!("&(Arena){{storage_{dst}, {size}, 0}}"),
        Op::OpenArena(id) => format!(
            "&(Allocator){{{}, arena_allocate, arena_release}}",
            local(*id)
        ),
        Op::Reset(id) => return format!("arena_reset({}); {dst} = 0;", local(*id)),
        Op::Constant(n) if body.locals[inst.dest].0 == Ty::Float => {
            format!("float_value(UINT64_C({n}))")
        }
        Op::Constant(n) => match body.locals[inst.dest].0.signed_value(*n) {
            Some(i64::MIN) => "INT64_MIN".into(),
            Some(v) if v < 0 => format!("-INT64_C({})", -v),
            Some(v) => format!("INT64_C({v})"),
            None => format!("UINT64_C({n})"),
        },
        Op::Bytes(bytes) => literal(bytes),
        Op::EnumError(x, member) => {
            format!("(Result){{.error={}, .value={}}}", tag(*member), local(*x))
        }
        Op::ScalarError(x, c) => format!(
            "({}){{.error={}, .variant={}, {}}}",
            ty(body.locals[inst.dest].0),
            tag(c.member),
            c.index + 1,
            error_value(*x)
        ),
        Op::WrapError(x, c) => {
            let from = body.locals[*x].0;
            let to = body.locals[inst.dest].0;
            let source = forward(local(*x), from, to, enums);
            let wrap = format!(
                "{dst}.member = {dst}.cause; {dst}.cause_variant = {dst}.variant; {dst}.cause = {dst}.error; {dst}.variant = {}; {dst}.error = {};",
                c.index + 1,
                tag(c.member)
            );
            return if matches!(from, Ty::Error(_)) {
                format!("{dst} = {source}; {wrap}")
            } else {
                format!("{dst} = {source}; if ({dst}.error != OK) {{ {wrap} }}")
            };
        }
        Op::Recovery([owner, reason]) => {
            let reason = local(*reason);
            format!(
                "({}){{.error={reason}.error, .value={reason}.value, .record={}}}",
                ty(body.locals[inst.dest].0),
                local(*owner)
            )
        }
        Op::UnwrapError(x, 0)
            if enums.tag(body.locals[*x].0).is_some()
                && let Ty::Record(r) | Ty::SelfRef(r, _) = body.locals[inst.dest].0 =>
        {
            let borrow = if matches!(body.locals[inst.dest].0, Ty::SelfRef(..)) {
                "&"
            } else {
                ""
            };
            format!("{borrow}{}.r{}", local(*x), r.id)
        }
        Op::UnwrapError(x, 0) if matches!(body.locals[inst.dest].0, Ty::SelfRef(..)) => {
            format!("&{}.record", local(*x))
        }
        Op::UnwrapError(x, 0) if matches!(body.locals[inst.dest].0, Ty::Record(_)) => {
            format!("{}.record", local(*x))
        }
        Op::UnwrapError(x, 1) if body.locals[*x].0.finish_recovery() => {
            let x = local(*x);
            format!(
                "({}){{.error={x}.next_cause, .value={x}.second, .record={x}.record}}",
                ty(body.locals[inst.dest].0)
            )
        }
        Op::UnwrapError(x, 1) if body.locals[*x].0.recovery().is_some() => {
            let x = local(*x);
            format!("(Result){{.error={x}.error, .value={x}.value}}")
        }
        Op::PairError([first_id, b], c) => {
            let (a, b) = (local(*first_id), local(*b));
            let first = match c.payload.first {
                crate::recover::Field::Owner(crate::recover::CleanupOwner::File { .. }) => {
                    format!(".file={a}")
                }
                crate::recover::Field::Owner(crate::recover::CleanupOwner::Record(_)) => {
                    format!(".record={a}")
                }
                crate::recover::Field::Owner(crate::recover::CleanupOwner::Buffer(_)) => {
                    format!(".buffer=*{a}")
                }
                crate::recover::Field::Record(_) => unreachable!("record variants have one field"),
                crate::recover::Field::Value(_) => error_value(*first_id),
                crate::recover::Field::Error(_) => format!(
                    ".cause={a}.error, .cause_variant={a}.variant, .member={a}.cause, .value={a}.value"
                ),
            };
            let extra = if body.locals[inst.dest].0.finish_recovery() {
                format!(".record={b}.record")
            } else {
                format!(".next_variant={b}.variant, .next_member={b}.cause")
            };
            format!(
                "({}){{.error={}, .variant={}, {first}, .next_cause={b}.error, {extra}, .second={b}.value}}",
                ty(body.locals[inst.dest].0),
                tag(c.member),
                c.index + 1
            )
        }
        Op::UnwrapError(x, 0) if matches!(body.locals[inst.dest].0, Ty::Buffer(_)) => {
            format!("&{}.buffer", local(*x))
        }
        // A nested fieldless enum has one statically known family. Its ordinal
        // occupies the payload word. The four-bit union tag cannot hold its ID.
        Op::UnwrapError(x, 0)
            if let Ty::Error(e) | Ty::BorrowedError(e) = body.locals[inst.dest].0
                && aliases.fieldless_enum(e) =>
        {
            format!("(Result){{.error={}, .value={}.value}}", tag(e), local(*x))
        }
        Op::UnwrapError(x, 1) => {
            let from = local(*x);
            format!(
                "(Result){{.error={from}.next_cause, .variant={from}.next_variant, .cause={from}.next_member, .value={from}.second}}"
            )
        }
        Op::UnwrapError(x, 0) if paired(body.locals[inst.dest].0) => {
            let from = local(*x);
            format!(
                "(WideResult){{.error={from}.cause, .variant={from}.cause_variant, .cause={from}.member, .value={from}.value, .next_cause={from}.next_cause, .next_variant={from}.next_variant, .next_member={from}.next_member, .second={from}.second}}"
            )
        }
        Op::UnwrapError(x, _)
            if matches!(
                body.locals[inst.dest].0,
                Ty::Error(_) | Ty::BorrowedError(_)
            ) =>
        {
            let from = local(*x);
            format!(
                "(Result){{.error={from}.cause, .variant={from}.cause_variant, .cause={from}.member, .value={from}.value}}"
            )
        }
        Op::UnwrapError(x, 0) if matches!(body.locals[inst.dest].0, Ty::Union(_)) => {
            let from = local(*x);
            format!(
                "({}){{.tag={from}.cause, .value={from}.value}}",
                ty(body.locals[inst.dest].0)
            )
        }
        Op::UnwrapError(x, _) if body.locals[inst.dest].0 == Ty::Float => {
            format!("float_value({}.value)", local(*x))
        }
        Op::Payload(x) | Op::UnwrapError(x, 0) if body.locals[*x].0.file_result() => {
            format!("{}.file", local(*x))
        }
        Op::UnwrapError(x, _) => format!("{}.value", local(*x)),
        Op::Record(fields) if fields.is_empty() => {
            format!("({}){{0}}", ty(body.locals[inst.dest].0))
        }
        Op::Record(fields) => {
            let init = fields
                .iter()
                .copied()
                .map(|id| {
                    if matches!(body.locals[id].0, Ty::Buffer(_)) {
                        format!("*{}", local(id))
                    } else {
                        local(id)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("({}){{{init}}}", ty(body.locals[inst.dest].0))
        }
        Op::LendFields(src, indices) => {
            let base = local(*src);
            let fields = indices
                .iter()
                .map(|i| match body.locals[*src].0 {
                    Ty::Fields(..) => format!("{base}.f{i}"),
                    Ty::SelfRef(..) => format!("&{base}->f{i}"),
                    _ => format!("&{base}.f{i}"),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("({}){{{fields}}}", ty(body.locals[inst.dest].0))
        }
        Op::FieldAddress(x, i) => {
            let base = local(*x);
            match body.locals[*x].0 {
                Ty::Fields(..) => format!("{base}.f{i}"),
                Ty::SelfRef(..) => format!("&{base}->f{i}"),
                _ => format!("&{base}.f{i}"),
            }
        }
        Op::StoreField(x, i, v) => {
            let base = local(*x);
            let dst = match body.locals[*x].0 {
                Ty::Fields(..) => format!("*{base}.f{i}"),
                Ty::SelfRef(..) => format!("{base}->f{i}"),
                _ => format!("{base}.f{i}"),
            };
            return format!("{dst} = {};", local(*v));
        }
        Op::FieldView(x, i) => {
            let base = local(*x);
            let field = match body.locals[*x].0 {
                Ty::Fields(..) => format!("{base}.f{i}->"),
                Ty::SelfRef(..) => format!("{base}->f{i}."),
                _ => format!("{base}.f{i}."),
            };
            format!("(Bytes){{{field}data, {field}len}}")
        }
        Op::Field(x, i) if matches!(body.locals[*x].0, Ty::Fields(..)) => {
            format!("*{}.f{i}", local(*x))
        }
        Op::Field(x, i) if matches!(body.locals[*x].0, Ty::SelfRef(..)) => {
            format!("{}->f{i}", local(*x))
        }
        Op::Field(x, i) if matches!(body.locals[inst.dest].0, Ty::Buffer(_)) => {
            format!("&{}.f{i}", local(*x))
        }
        Op::Field(x, i) => format!("{}.f{i}", local(*x)),
        Op::Copy(x)
            if matches!(body.locals[inst.dest].0, Ty::Receiver(..) | Ty::SelfRef(..))
                && matches!(body.locals[*x].0, Ty::Record(_)) =>
        {
            format!("&{}", local(*x))
        }
        Op::Copy(x) => forward(
            local(*x),
            body.locals[*x].0,
            body.locals[inst.dest].0,
            enums,
        ),
        Op::Take(x) | Op::MoveBuffer(x) => local(*x),
        Op::Payload(x) if body.locals[*x].0.nested_result() => format!("{}.inner", local(*x)),
        Op::Payload(x) if matches!(body.locals[inst.dest].0, Ty::SelfRef(..)) => {
            format!("&{}.record", local(*x))
        }
        Op::Payload(x) if body.locals[*x].0.rust_owner().is_some() => {
            format!("{}.owner", local(*x))
        }
        Op::Payload(x) if body.locals[*x].0.record_result() => format!("{}.record", local(*x)),
        Op::Payload(x) if body.locals[*x].0.buffer_result() => format!("&{}.buffer", local(*x)),
        Op::Payload(x) if body.locals[*x].0.text_result() => format!("{}.text", local(*x)),
        Op::NoView if body.locals[inst.dest].0 == Ty::Optional(OptionItem::U8) => {
            OptionItem::NO_BYTE.to_string()
        }
        Op::IsSome(x) if body.locals[*x].0 == Ty::Optional(OptionItem::U8) => {
            format!("{} != {}", local(*x), OptionItem::NO_BYTE)
        }
        Op::NoView => "(Bytes){NULL, 0}".into(),
        Op::IsSome(x) => format!("{}.data != NULL", local(*x)),
        Op::Payload(x) if matches!(body.locals[*x].0, Ty::Optional(_)) => local(*x),
        Op::SliceText(x, a, b) => {
            format!("slice_text({}, {}, {})", local(*x), local(*a), local(*b))
        }
        Op::MatchesPath(x, y) => format!("path_matches({}, {})", local(*x), local(*y)),
        Op::FindText(x, y) => format!("find_text({}, {})", local(*x), local(*y)),
        Op::Utf8(x) => format!("validate_utf8({})", local(*x)),
        Op::Utf8Incomplete(x) => format!("{}.error == UTF8_INCOMPLETE", local(*x)),
        Op::Payload(x) | Op::ReadSuccess(x) => {
            success_payload(&local(*x), body.locals[inst.dest].0, enums)
        }
        Op::Utf8Offset(x) | Op::PanicCode(x) => format!("{}.value", local(*x)),
        Op::Inject(id, member) => format!(
            "({}){{.tag={}, .value={}}}",
            ty(body.locals[inst.dest].0),
            *member as u8,
            scalar_bits(*id)
        ),
        Op::IsMember(id, group) => member_test(&format!("{}.tag", local(*id)), *group),
        Op::SetInfoExit(x, kind) => {
            let variant = u8::from(*kind == InfoExit::Raise);
            format!(
                "(Result){{.error=PANIC_INFO, .variant={variant}, .value={}.value}}",
                local(*x)
            )
        }
        Op::IsInfoExit(x, kind) => {
            let variant = u8::from(*kind == InfoExit::Raise);
            let x = local(*x);
            format!("{x}.error == PANIC_INFO && {x}.variant == {variant}")
        }
        Op::IsCase(x, case) => {
            let input = body.locals[*x].0;
            let x = local(*x);
            match case {
                Case::OkMember(group) if matches!(input, Ty::Result(ResultShape::Union(set), _) if set == *group) =>
                {
                    format!("{x}.error == OK")
                }
                Case::OkMember(group) => format!(
                    "{x}.error == OK && ({})",
                    member_test(&format!("{x}.variant"), *group)
                ),
                Case::Ok(None) => format!("{x}.error == OK"),
                Case::Ok(Some(b)) => format!("{x}.error == OK && {x}.value == {}", *b as u8),
                Case::Wrapped(c) => format!(
                    "{x}.error == {} && {x}.variant == {}",
                    tag(c.member),
                    c.index + 1
                ),
                Case::Io(io) => {
                    let classify = if io.member() == Errors::READ {
                        "read_cause"
                    } else {
                        "write_cause"
                    };
                    format!(
                        "{x}.error == {} && {classify}({x}.value) == {}",
                        tag(io.member()),
                        io_code(io.1)
                    )
                }
                Case::Variant(e, index) => {
                    format!(
                        "{x}.error == {} && {x}.variant == 0 && {x}.value == {index}",
                        tag(*e)
                    )
                }
                Case::Err(e) if matches!(input, Ty::Result(_, all) if *e == all) => {
                    format!("{x}.error != OK")
                }
                Case::Err(group) => group
                    .iter()
                    .map(|member| {
                        if member == Errors::UTF8 {
                            format!("({x}.error == UTF8_INVALID || {x}.error == UTF8_INCOMPLETE)")
                        } else {
                            format!("{x}.error == {}", tag(member))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" || "),
            }
        }
        Op::CheckedAdd(a, b) => {
            let max = match body.locals[*a].0 {
                Ty::U32 => "UINT32_MAX",
                Ty::U64 => "UINT64_MAX",
                Ty::Usize => "SIZE_MAX",
                _ => unreachable!("checkedAdd requires a counter"),
            };
            format!("checked_add({}, {}, {max})", local(*a), local(*b))
        }
        Op::Convert(_, x) => format!("({}){}", ty(body.locals[inst.dest].0), local(*x)),
        Op::Bits(bits, a, b) => {
            let width = body.locals[*a].0.unsigned_bits().unwrap();
            let x = local(*a);
            let y = local(*b);
            match bits {
                Bits::And => format!("{x} & {y}"),
                Bits::Or => format!("{x} | {y}"),
                Bits::Xor => format!("{x} ^ {y}"),
                Bits::Left => format!("{x} << {y}"),
                Bits::Right => format!("{x} >> {y}"),
                Bits::RotateLeft => {
                    let mask = width - 1;
                    format!("({x} << ({y} & {mask})) | ({x} >> ((0u - {y}) & {mask}))")
                }
            }
        }
        Op::WrappingAdd(a, b) => format!("{} + {}", local(*a), local(*b)),
        Op::GetByte(bytes, i) => format!("get_byte({}, {})", local(*bytes), local(*i)),
        Op::Len(x) => format!("{}.len", local(*x)),
        Op::Index(x, i) if body.locals[*x].0 == Ty::Arguments => {
            format!("argument({}, {})", local(*x), local(*i))
        }
        // Fixed arenas can start a record at any byte offset. Copy into the
        // typed local without forming a misaligned pointer to the record.
        Op::Index(x, i) if matches!(body.locals[*x].0, Ty::RecordSlice(_)) => {
            return format!(
                "memcpy(&{dst}, (const uint8_t *){}.data + {} * sizeof({dst}), sizeof({dst}));",
                local(*x),
                local(*i)
            );
        }
        Op::Index(x, i) => format!("{}.data[{}]", local(*x), local(*i)),
        Op::ByteRef(x, ByteIndex::First) => format!("{}.data", local(*x)),
        Op::ByteRef(x, ByteIndex::At(i)) => format!("{}.data + {}", local(*x), local(*i)),
        Op::LoadRef(x) => format!("*{}", local(*x)),
        Op::StoreRef(x, byte) => return format!("*{} = {};", local(*x), local(*byte)),
        Op::Store(x, i, value) if matches!(body.locals[*value].0, Ty::Record(_)) => {
            let item = local(*value);
            return format!(
                "memcpy({}->data + {} * sizeof({item}), &{item}, sizeof({item}));",
                local(*x),
                local(*i)
            );
        }
        Op::Store(x, i, b) => {
            return format!("{}.data[{}] = {};", local(*x), local(*i), local(*b));
        }
        Op::Array(init, n) => {
            let populate = match init {
                crate::moves::ArrayInit::Fill(byte) => {
                    format!("memset(storage_{dst}, {byte}, {n})")
                }
                crate::moves::ArrayInit::Copy(src) => {
                    format!("memcpy(storage_{dst}, {}.data, {n})", local(*src))
                }
            };
            return format!("{populate}; {dst} = (Array){{storage_{dst}, {n}}};");
        }
        Op::Pair([a, b]) if matches!(body.locals[inst.dest].0, Ty::ResultPair(_)) => format!(
            "({}){{.p0={}, .p1={}}}",
            ty(body.locals[inst.dest].0),
            local(*a),
            local(*b)
        ),
        Op::Pair([a, b]) => format!(
            "({}){{.parts={{{}, {}}}}}",
            ty(body.locals[inst.dest].0),
            local(*a),
            local(*b)
        ),
        Op::Part(pair, index) if matches!(body.locals[*pair].0, Ty::ResultPair(_)) => {
            format!("{}.p{index}", local(*pair))
        }
        Op::Part(pair, index) => format!("{}.parts[{index}]", local(*pair)),
        Op::Slice(x, start, end) => format!(
            "({}){{{}.data + {}, {} - {}}}",
            ty(body.locals[inst.dest].0),
            local(*x),
            local(*start),
            local(*end),
            local(*start)
        ),
        Op::SliceLiteral(parts) if parts.is_empty() => {
            format!("({}){{NULL,0}}", ty(body.locals[inst.dest].0))
        }
        Op::SliceLiteral(parts) => {
            let slice = body.locals[inst.dest].0;
            let element = slice.literal_element().unwrap();
            let entries = parts
                .iter()
                .copied()
                .map(local)
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "({}){{({}[]){{{entries}}}, {}}}",
                ty(slice),
                ty(element),
                parts.len()
            )
        }
        Op::Concat(parts, a) => format!("concat_text({}, {})", local(*parts), local(*a)),
        Op::EmptyBuffer => {
            return format!("storage_{dst} = empty_buffer(); {dst} = &storage_{dst};");
        }
        Op::BufferView(x) => format!(
            "({}){{{}->data, {}->len}}",
            ty(body.locals[inst.dest].0),
            local(*x),
            local(*x)
        ),
        Op::Swap([a, b]) => {
            let (a, b) = (storage(*a), storage(*b));
            return format!("{{ Buffer saved = *{a}; *{a} = *{b}; *{b} = saved; }} {dst} = 0;");
        }
        Op::Clear(x) => return format!("{}->len = 0; {dst} = 0;", storage(*x)),
        Op::Free { buffer, allocator } => {
            return format!(
                "release({}, {}); {dst} = 0;",
                local(*buffer),
                local(*allocator)
            );
        }
        Op::Append {
            buffer,
            bytes,
            allocator: Some(a),
        } if matches!(body.locals[*bytes].0, Ty::Record(_)) => {
            let item = local(*bytes);
            format!(
                "append_record({}, &{item}, sizeof({item}), {})",
                storage(*buffer),
                local(*a)
            )
        }
        Op::Append {
            buffer,
            bytes,
            allocator,
        } => format!(
            "append({}, {}, {})",
            storage(*buffer),
            local(*bytes),
            allocator.map(local).unwrap_or_else(|| "NULL".into())
        ),
        Op::Binary(op @ (Binary::Div | Binary::Rem), x, y)
            if crate::adr_0069_compilation_targets::current().backend
                == crate::adr_0069_compilation_targets::Backend::Thumb =>
        {
            let width = body.locals[*x].0.unsigned_bits().unwrap();
            let remainder = u8::from(*op == Binary::Rem);
            format!(
                "alu_divide{width}({}, {}, {remainder})",
                local(*x),
                local(*y)
            )
        }
        Op::FloatBinary(op, x, y) | Op::Binary(op, x, y) => {
            format!("{} {} {}", local(*x), op.symbol(), local(*y))
        }
        Op::Not(x) => format!("!{}", local(*x)),
        Op::Call(Target::Abstract(_), ..) => unreachable!("abstract method in reachable code"),
        Op::Call(Target::Tail(next), args, _) => {
            let values = args
                .iter()
                .copied()
                .map(local)
                .collect::<Vec<_>>()
                .join(", ");
            // Directly after a label Clang parses the attribute as part
            // of a declaration. A compound statement keeps it on return.
            return format!("{{ __attribute__((musttail)) return f{next}({values}); }}");
        }
        Op::Call(Target::Function(call), args, _) => {
            let mut values = args.iter().copied().map(local).collect::<Vec<_>>();
            for p in &call.providers {
                values.push(provider(*p));
            }
            format!("f{}({})", call.function, values.join(", "))
        }
        Op::Call(
            Target::Operation {
                provider: p, slot, ..
            },
            args,
            _,
        ) => {
            let service = provider(*p);
            let mut values = vec![format!("{service}.ctx{slot}")];
            values.extend(args.iter().copied().map(local));
            format!("{service}.op{slot}({})", values.join(", "))
        }
        Op::Read(x) => format!("input.call(input.context, {})", local(*x)),
        Op::LendFile(file) if body.locals[*file].0.file_policy().unwrap().read_only => {
            let f = local(*file);
            if body.locals[*file].0.file_result() {
                format!("{f}.file.reader")
            } else {
                format!("{f}.reader")
            }
        }
        Op::LendFile(file) if body.locals[*file].0.file_result() => {
            format!("{}.file.writer", local(*file))
        }
        Op::LendFile(file) => format!("{}.writer", local(*file)),
        Op::OpenFile {
            dir,
            path,
            pattern,
            denied,
        } => {
            let path = local(*path);
            let denial = file_failure(denied, "OpenResult");
            let open = format!("open_append({}, {path}, {denial})", local(*dir));
            match pattern {
                PathCheck::Proven => open,
                PathCheck::Checked(_) => unreachable!("checked open before erasure"),
                PathCheck::Raw(None) => unreachable!("unspecialized directory open"),
                PathCheck::Raw(Some((_, rule))) => format!(
                    "path_matches({}, {path}) ? {open} : {denial}",
                    literal(rule)
                ),
            }
        }
        Op::CloseFile(file, failed) => {
            let f = local(*file);
            format!("close_file({f}, {})", file_failure(failed, "Result"))
        }
        Op::FileAppendSome(file, data) => {
            format!("append_some({}, {})", local(*file), local(*data))
        }
        Op::SyncFile(file, failed) => {
            format!(
                "sync_file({}, {})",
                local(*file),
                file_failure(failed, "Result")
            )
        }
        Op::FileRead(file, Some(offset), data) => {
            format!(
                "read_regular_at({}.context, {}, {})",
                local(*file),
                local(*offset),
                local(*data)
            )
        }
        Op::FileRead(file, None, data) | Op::FileAppend(file, data) => {
            let f = local(*file);
            format!("{f}.call({f}.context, {})", local(*data))
        }
        Op::Write(channel, x) => {
            let writer = match channel {
                LineOutput::Stdout => "output",
                LineOutput::Stderr => "diagnostics",
            };
            format!("{writer}.call({writer}.context, {})", local(*x))
        }
        Op::Ok(x) if let Some(tag) = enums.tag(body.locals[inst.dest].0) => {
            format!("retag{tag}({}, OK)", local(*x))
        }
        Op::Ok(x) if body.locals[inst.dest].0.text_result() => {
            format!("(TextResult){{.error=OK,.text={}}}", local(*x))
        }
        Op::Ok(x)
            if let Ty::Result(inner @ ResultShape::Nested(..), _) = body.locals[inst.dest].0 =>
        {
            // A catch removes the outer error member from the inner result.
            // That member may have been the only two-field variant.
            let value = forward(local(*x), body.locals[*x].0, inner.ty(), enums);
            format!(
                "({}){{.error=OK, .inner={value}}}",
                ty(body.locals[inst.dest].0)
            )
        }
        Op::Ok(x) if body.locals[inst.dest].0.file_result() => {
            format!("({}){{.file={}}}", ty(body.locals[inst.dest].0), local(*x))
        }
        Op::Ok(x) if body.locals[inst.dest].0.record_result() => format!(
            "({}){{.error=OK, .record={}}}",
            ty(body.locals[inst.dest].0),
            local(*x)
        ),
        Op::Ok(x) if body.locals[inst.dest].0.buffer_result() => {
            format!(
                "({}){{.error=OK, .buffer=*{}}}",
                ty(body.locals[inst.dest].0),
                local(*x)
            )
        }
        Op::Ok(x) => format!(
            "({}){{{}}}",
            ty(body.locals[inst.dest].0),
            success_fields(&local(*x), body.locals[*x].0)
        ),
        Op::Failure(failure) => {
            let variant_tag;
            let payload;
            let (kind, code) = match failure {
                Failure::Utf8 { offset, incomplete } => {
                    payload = offset.to_string();
                    (
                        if *incomplete {
                            "UTF8_INCOMPLETE"
                        } else {
                            "UTF8_INVALID"
                        },
                        payload.as_str(),
                    )
                }
                Failure::Panic(code) => {
                    payload = code.to_string();
                    ("PANIC_INFO", payload.as_str())
                }
                Failure::Variant(member, index) => {
                    variant_tag = tag(*member);
                    payload = index.to_string();
                    (variant_tag.as_str(), payload.as_str())
                }
                Failure::Read(_)
                | Failure::ReadCancelled
                | Failure::LineTooLong
                | Failure::ReadBinding => ("READ_ERROR", io_code(*failure)),
                Failure::Write(_)
                | Failure::WriteCancelled
                | Failure::WriteClosed
                | Failure::WriteBinding => ("WRITE_ERROR", io_code(*failure)),
                Failure::OutOfMemory => ("OUT_OF_MEMORY", "0"),
                Failure::Full => ("FULL", "0"),
                Failure::Overflow => ("OVERFLOW", "0"),
                Failure::BoundsError => ("BOUNDS_ERROR", "0"),
            };
            format!(
                "({}){{.error={kind}, .value={code}}}",
                ty(body.locals[inst.dest].0)
            )
        }
        Op::CheckEscape(..)
        | Op::CheckCallbackExit(_)
        | Op::ReserveRelease(_)
        | Op::EndGrant(_)
        | Op::EndAllocator(_)
        | Op::CheckLive(_)
        | Op::CheckDecrease(_)
        | Op::CheckProgress(_)
        | Op::CheckRead(..)
        | Op::BoundLiteral(_)
        | Op::BoundLength
        | Op::BoundCall(..)
        | Op::SnapshotLimit(_)
        | Op::AssumeLimit(..)
        | Op::CheckLimit(..)
        | Op::BorrowPlace(_)
        | Op::ForgetField(..)
        | Op::ForgetCounter
        | Op::CheckPredicate(..) => {
            unreachable!("proof instructions erased")
        }
    };
    if body.locals[inst.dest].0 == Ty::Never {
        return format!("{expr};");
    }
    if matches!(inst.op, Op::Call(..)) && matches!(body.locals[inst.dest].0, Ty::Buffer(_)) {
        return format!("storage_{dst} = {expr}; {dst} = &storage_{dst};");
    }
    format!("{dst} = {expr};")
}

fn propagated(body: &Body, result: LocalId, dest: LocalId, x: &str, enums: &RecordEnums) -> String {
    if body.locals[result].0.rust_owner().is_some() {
        format!("{x}.owner")
    } else if body.locals[result].0.text_result() {
        format!("{x}.text")
    } else if body.locals[result].0.file_result() {
        format!("{x}.file")
    } else if body.locals[result].0.record_result() {
        format!("{x}.record")
    } else if body.locals[result].0.buffer_result() {
        format!("&{x}.buffer")
    } else if body.locals[result].0.nested_result() {
        format!("{x}.inner")
    } else {
        success_payload(x, body.locals[dest].0, enums)
    }
}

fn exit(e: &Exit, result: Ty, names: Locals, body: &Body, enums: &RecordEnums) -> String {
    let local = |id| names.name(id);
    match *e {
        Exit::Diverge => ";".into(),
        Exit::Return(Some(x)) if matches!(result, Ty::Buffer(_)) => {
            format!("return *{};", local(x))
        }
        Exit::Return(Some(x)) => format!(
            "return {};",
            forward(local(x), body.locals[x].0, result, enums)
        ),
        Exit::Return(None) if result == Ty::Unit => "return 0;".into(),
        Exit::Return(None) => "abort();".into(),
        Exit::Jump(next) => format!("goto {};", label(next)),
        Exit::Branch { test, yes, no } => format!(
            "if ({}) goto {}; else goto {};",
            local(test),
            label(yes),
            label(no)
        ),
        Exit::Propagate {
            result,
            dest,
            success,
            failure,
        } => {
            let x = local(result);
            let payload = propagated(body, result, dest, &x, enums);
            format!(
                "if ({x}.error != OK) goto {}; {} = {payload}; goto {};",
                label(failure),
                local(dest),
                label(success)
            )
        }
    }
}

fn services(sig: &Signature) -> impl Iterator<Item = usize> + '_ {
    sig.needs
        .iter()
        .filter_map(|effect| match effect {
            Effect::User(id) => Some(*id),
            _ => None,
        })
        .chain(sig.callbacks.iter().map(|cb| cb.service))
}

// Buffer parameters are pointers to caller slots. Return the header
// itself so no pointer into the callee frame can escape.
fn return_type(result: Ty, enums: &RecordEnums) -> std::borrow::Cow<'static, str> {
    match result {
        Ty::Buffer(_) => "Buffer".into(),
        other => enums.ty(other),
    }
}

fn prototype(sig: &Signature, i: usize, method: bool, enums: &RecordEnums) -> String {
    adapter_prototype(sig, i, method, 0, enums)
}
fn adapter_prototype(
    sig: &Signature,
    i: usize,
    method: bool,
    bound: usize,
    enums: &RecordEnums,
) -> String {
    let i = adapter(i, bound);
    let mut args = Vec::new();
    if method {
        args.push("void *context".to_owned());
    }
    for (n, (_, t)) in sig.params.iter().enumerate().skip(bound) {
        args.push(format!("{} v{}", enums.ty(*t), n + sig.captures.len()));
    }
    if !method {
        for (slot, id) in services(sig).enumerate() {
            args.push(format!("S{id} s{slot}"));
        }
    }
    if args.is_empty() {
        args.push("void".into());
    }
    let result = if sig.result == Ty::Never {
        "_Noreturn void".into()
    } else {
        return_type(sig.result, enums)
    };
    let prefix = if method { "method" } else { "f" };
    format!("static {result} {prefix}{i}({})", args.join(", "))
}

// Each operation receives its own typed environment. An installation
// stores addresses of caller slots and the providers visible outside it.
fn interfaces(
    c: &mut String,
    program: &Program,
    methods: &BTreeSet<usize>,
    required: &BTreeSet<usize>,
    enums: &RecordEnums,
) {
    for &i in required {
        let service = &program.interfaces[i];
        // Execution promises affect substitution, but introduce no ABI field.
        if service.callback
            && let Some(j) = required.range(..i).find(|&&j| {
                let other = &program.interfaces[j];
                let op = &service.operations[0];
                other.callback
                    && op.needs == other.operations[0].needs
                    && op.matches_operation(&other.operations[0])
            })
        {
            writeln!(c, "typedef S{j} S{i};").unwrap();
            continue;
        }
        writeln!(c, "// {}\ntypedef struct {{", service.name).unwrap();
        for (slot, op) in service.operations.iter().enumerate() {
            let mut args = vec![std::borrow::Cow::Borrowed("void *")];
            args.extend(op.params.iter().map(|(_, t)| enums.ty(*t)));
            writeln!(
                c,
                "    void *ctx{slot}; {} (*op{slot})({}); // {}",
                return_type(op.result, enums),
                args.join(", "),
                op.name
            )
            .unwrap();
        }
        writeln!(c, "}} S{i};").unwrap();
    }
    for &i in methods {
        let f = &program.signatures[i];
        if f.captures.is_empty() && services(f).next().is_none() {
            continue;
        }
        c.push_str("typedef struct {\n");
        for (n, (_, t)) in f.captures.iter().enumerate() {
            writeln!(c, "    {} *v{n};", enums.ty(*t)).unwrap();
        }
        for (slot, id) in services(f).enumerate() {
            writeln!(c, "    S{id} s{slot};").unwrap();
        }
        writeln!(c, "}} E{i};").unwrap();
    }
}

fn adapter(i: usize, bound: usize) -> String {
    if bound == 0 {
        i.to_string()
    } else {
        format!("{i}_bind{bound}")
    }
}

fn installations(c: &mut String, body: &Body, names: Locals, program: &Program) {
    for (slot, installer) in body.installations.iter().enumerate() {
        let mut methods = Vec::new();
        for call in &installer.methods {
            let bound = if program.interfaces[installer.service].callback {
                installer.captures.len()
            } else {
                0
            };
            let i = adapter(call.function, bound);
            let mut fields = installer
                .captures
                .iter()
                .map(|&id| {
                    let field = if matches!(body.locals[id].0, Ty::OwnedFile(_)) {
                        ".writer"
                    } else {
                        ""
                    };
                    format!("&{}{field}", names.name(id))
                })
                .collect::<Vec<_>>();
            fields.extend(call.providers.iter().copied().map(provider));
            if fields.is_empty() {
                methods.push(format!("NULL, method{i}"));
            } else {
                writeln!(c, "    E{i} e{slot}_{i} = {{{}}};", fields.join(", ")).unwrap();
                methods.push(format!("&e{slot}_{i}, method{i}"));
            }
        }
        writeln!(
            c,
            "    S{} h{slot} = {{{}}};",
            installer.service,
            methods.join(", ")
        )
        .unwrap();
    }
}

#[derive(Default)]
pub struct OutboundSlots {
    pub thread: usize,
    pub task: usize,
}

pub fn outbound_slots(program: &Program, entry: usize) -> OutboundSlots {
    let mut task = 0;
    let thread = frames::peak(program, entry, |p, i, called| {
        let sig = &p.signatures[i];
        if !p.aliases.visibility.toolchain(&sig.span) {
            return called;
        }
        match sig.name.as_str() {
            crate::host::CONNECTION_RESULTS | crate::host::RESOLVED_RESULTS => called + 1,
            // The visitor runs on a separate stack with its own socket loans.
            crate::host::SERVE => {
                task = task.max(called);
                0
            }
            _ => called,
        }
    });
    OutboundSlots { thread, task }
}

pub fn emit(program: &Program, source: &str) -> Result<String, String> {
    generate(program, source, None)
}

pub struct Mlir {
    pub module: String,
    runtime: String,
}

impl Mlir {
    pub fn translate(mut self) -> Result<String, String> {
        self.runtime.push_str("#include <stdbool.h>\n");
        self.runtime.push_str(&emitc::translate(&self.module)?);
        Ok(self.runtime)
    }
}

pub fn mlir(program: &Program, source: &str) -> Result<Mlir, String> {
    let mut module = String::from("module {\n");
    let runtime = generate(program, source, Some(&mut module))?;
    module.push_str("}\n");
    Ok(Mlir { module, runtime })
}

fn host_adapter(sig: &Signature, program: &Program) -> bool {
    let visibility = &program.aliases.visibility;
    crate::host::line(sig, visibility)
        || (visibility.toolchain(&sig.span)
            && matches!(
                sig.name.as_str(),
                crate::host::CONNECTION_RESULTS
                    | crate::host::RESOLVED_RESULTS
                    | crate::host::SERVE
                    | crate::host::PARALLEL
            ))
}

fn generate(
    program: &Program,
    source: &str,
    mut module: Option<&mut String>,
) -> Result<String, String> {
    let entry = program.command.ok_or(crate::compiler::ENTRY_ERROR)?;
    let used = crate::host::reachable(program, entry)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut methods = BTreeSet::new();
    let mut callbacks = BTreeSet::new();
    for &i in &used {
        for h in &program.bodies[i].installations {
            for call in &h.methods {
                if program.interfaces[h.service].callback {
                    callbacks.insert((call.function, h.captures.len()));
                } else {
                    methods.insert(call.function);
                }
            }
        }
    }
    use crate::adr_0069_compilation_targets::{Backend, current};
    let mut c = String::new();
    if matches!(current().backend, Backend::Thumb | Backend::Wasi(_)) {
        c.push_str("#define ALU_FREESTANDING\n");
    }
    let serving = used.iter().any(|&i| {
        program.signatures[i].name == crate::host::SERVE
            && program
                .aliases
                .visibility
                .toolchain(&program.signatures[i].span)
    });
    if serving && current().backend == Backend::Darwin {
        c.push_str("#define _XOPEN_SOURCE 700\n#define _DARWIN_C_SOURCE\n");
    }
    crate::host::file_statuses(program, &mut c);
    c.push_str(include_str!("runtime.c"));
    let rust = &program.aliases.visibility.rust;
    if !rust.owners.is_empty() {
        c.push_str("typedef struct { RESULT_HEADER; union { void *owner; uint64_t value; }; } RustResult;\n");
    }
    for (i, owner) in rust.owners.iter().enumerate() {
        let symbol = &owner.release;
        writeln!(c,"extern void {symbol}(void *);\nstatic uint8_t alu_rust_release_{i}(void *ptr) {{ {symbol}(ptr); return 0; }}").unwrap();
    }
    for (index, import) in rust.calls.iter().enumerate() {
        use crate::{
            adr_0092_binding_generation::{
                ByteInput, Output, Payload as RustPayload, RUST_ERROR, Visitor,
            },
            ownership::Access,
        };
        let native = import
            .native
            .as_ref()
            .ok_or("missing checked Rust binding")?;
        let symbol = &native.symbol;
        let mut view = Vec::new();
        let mut params = Vec::new();
        let mut args = Vec::new();
        if native.signature.owner.is_some() {
            view.push("void *owner");
            params.push("void *");
            args.push("owner");
        }
        if let Some(input) = native.signature.bytes {
            let (v, p, a) = match input {
                ByteInput::Slice(Access::Shared) => (
                    "Bytes bytes",
                    "const uint8_t *, size_t",
                    "bytes.data, bytes.len",
                ),
                ByteInput::Slice(Access::Exclusive) => {
                    ("Array bytes", "uint8_t *, size_t", "bytes.data, bytes.len")
                }
                ByteInput::Array(_) => ("Bytes bytes", "const uint8_t *", "bytes.data"),
            };
            view.push(v);
            params.push(p);
            args.push(a);
        }
        let visitor_args;
        match native.signature.visitor {
            None => (),
            Some(Visitor::Bool) => {
                view.extend(["void *context", "_Bool (*emit)(void *, uint32_t)"]);
                params.extend(["void *", "_Bool (*)(void *, uint32_t)"]);
                args.extend(["context", "emit"]);
            }
            Some(Visitor::Result) => {
                view.extend(["void *context", "Result (*emit)(void *, uint32_t)"]);
                params.extend(["void *", "uint8_t (*)(void *, uint32_t, uint32_t *)"]);
                writeln!(c, r#"typedef struct {{ void *context; Result (*emit)(void *, uint32_t); }} Visit{index};
static uint8_t respond{index}(void *raw, uint32_t value, uint32_t *code) {{
    Visit{index} *v = raw;
    Result reply = v->emit(v->context, value);
    if (reply.error == OK) return reply.value ? 1 : 0;
    *code = (uint32_t)reply.value;
    return 2;
}}"#).unwrap();
                // The compound literal remains live until this wrapper returns.
                visitor_args = format!("&(Visit{index}){{context, emit}}, respond{index}");
                args.push(&visitor_args);
            }
        }
        let prototype = |args: &[&str]| {
            if args.is_empty() {
                "void".into()
            } else {
                args.join(", ")
            }
        };
        if native.signature.output.array_len().is_some() {
            view.push("Array out");
            params.push("uint8_t *");
            args.push("out.data");
        }
        let view = prototype(&view);
        match native.signature.output {
            Output::Value(payload) => {
                let (ret, wrapper, before, after) = match payload {
                    RustPayload::U32 => ("uint32_t", "uint32_t", "return ", ""),
                    RustPayload::Owner(_) => ("void *", "void *", "return ", ""),
                    RustPayload::Array(_) => ("void", "uint8_t", "", " return 0;"),
                };
                let params = prototype(&params);
                let args = args.join(", ");
                writeln!(c,"extern {ret} {symbol}({params});\nstatic {wrapper} alu_rust_{index}({view}) {{ {before}{symbol}({args});{after} }}").unwrap();
            }
            Output::OptionU8 => {
                params.push("uint8_t *");
                args.push("&byte");
                let params = params.join(", ");
                let args = args.join(", ");
                let none = OptionItem::NO_BYTE;
                writeln!(
                    c,
                    r#"extern uint8_t {symbol}({params});
static uint16_t alu_rust_{index}({view}) {{
    uint8_t byte;
    switch ({symbol}({args})) {{
    case 0: return {none};
    case 1: return byte;
    default: abort();
    }}
}}"#
                )
                .unwrap();
            }
            Output::Result(payload) => {
                let (result, value, slot) = match payload {
                    RustPayload::Owner(_) => {
                        params.push("void **");
                        args.push("&ok");
                        ("RustResult", ".owner = ok", "void *ok;")
                    }
                    RustPayload::U32 => {
                        params.push("uint32_t *");
                        args.push("&ok");
                        ("Result", ".value = ok", "uint32_t ok;")
                    }
                    RustPayload::Array(_) => ("Result", ".value = 0", ""),
                };
                params.push("uint32_t *");
                args.push("&err");
                let params = params.join(", ");
                let args = args.join(", ");
                let (member, variant) = program
                    .aliases
                    .variant(RUST_ERROR, "Code", &(0..0))
                    .map_err(|e| e.message)?;
                let error = tag(member);
                let variant = variant + 1;
                writeln!(
                    c,
                    r#"extern uint8_t {symbol}({params});
static {result} alu_rust_{index}({view}) {{
    {slot}
    uint32_t err;
    switch ({symbol}({args})) {{
    case 0: return ({result}){{{value}}};
    case 1: return ({result}){{.error = {error}, .variant = {variant}, .value = err}};
    default: abort();
    }}
}}"#
                )
                .unwrap();
            }
        }
    }
    writeln!(c,"_Static_assert(sizeof(void*) == {} && sizeof(size_t) == sizeof(void*) && sizeof(intptr_t) == sizeof(void*) && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__, \"unexpected target layout\");",crate::adr_0069_compilation_targets::current().bits/8).unwrap();
    // An installation needs its interface even if the body never
    // requests it. Abstract policy interfaces have no runtime users.
    let required = used
        .iter()
        .flat_map(|&i| {
            services(&program.signatures[i])
                .chain(program.bodies[i].installations.iter().map(|h| h.service))
        })
        .collect::<BTreeSet<_>>();
    let signatures = required
        .iter()
        .flat_map(|&i| &program.interfaces[i].operations)
        .chain(used.iter().map(|&i| &program.signatures[i]));
    let parameters =
        signatures.flat_map(|sig| sig.params.iter().map(|(_, ty)| *ty).chain([sig.result]));
    let locals = used
        .iter()
        .flat_map(|&i| program.bodies[i].locals.values().map(|l| l.0));
    let mut values = BTreeSet::new();
    let mut members = BTreeSet::new();
    let mut slices = BTreeSet::new();
    let mut results = BTreeSet::new();
    let mut recoveries = BTreeSet::new();
    let mut projections = BTreeSet::new();
    let mut capability = false;
    let mut directory = false;
    let mut arena = false;
    let mut sequence = false;
    let mut union = false;
    let mut float = false;
    for layout in locals.chain(parameters) {
        if let Some(tag) = enum_tag(layout) {
            members.insert(tag);
        }
        capability |= matches!(layout, Ty::Capability(..));
        directory |= matches!(layout, Ty::AppendDir(_)) || layout.owns_file();
        arena |= layout == Ty::Arena;
        sequence |= matches!(layout, Ty::Buffer(s) if matches!(s.view, View::Records(_)));
        union |= matches!(layout, Ty::Union(_));
        float |= layout == Ty::Float;
        if let Ty::RecordSlice(record) = layout {
            values.insert(record.id);
            slices.insert(record.id);
        } else if let Ty::Result(ResultShape::Record(record), errors) = layout {
            results.insert((record.id, errors.owns()));
            values.insert(record.id);
        } else if let Some(record) = layout.recovery() {
            recoveries.insert((record.id, recovery_layout(layout)));
            values.insert(record.id);
        } else if let Ty::Fields(record, writes) = layout {
            projections.insert((record.id, writes));
        } else if let Some(record) = layout.record() {
            values.insert(record.id);
        }
    }
    let mut enums = RecordEnums::default();
    for (member, _, variants) in program.aliases.enums() {
        if !members.contains(&member.tag()) || program.aliases.leaf(member) {
            continue;
        }
        for index in 0..variants.len() {
            if let Some(payload) = program.aliases.payload(member, index)
                && let crate::recover::Field::Record(r) = payload.first
            {
                enums.by_tag.entry(member.tag()).or_default().insert(r.id);
                values.insert(r.id);
            }
        }
    }
    // Fields resolve before their enclosing declaration. Walk backwards
    // to include layouts used only inside another value or permission.
    for (i, record) in program.aliases.records.all().enumerate().rev() {
        if values.contains(&i)
            || projections
                .range((i, None)..=(i, Some(usize::MAX)))
                .next()
                .is_some()
        {
            for field in &record.fields {
                if let Ty::Record(nested) = field.ty {
                    values.insert(nested.id);
                }
            }
        }
    }
    if union
        || program
            .aliases
            .records
            .all()
            .any(|r| r.fields.iter().any(|f| matches!(f.ty, Ty::Union(_))))
    {
        c.push_str("typedef struct { uint8_t value, tag; } ByteUnion;\n");
        c.push_str("typedef struct { uint32_t value; uint8_t tag; } U32Union;\n");
        c.push_str("typedef struct { uint64_t value; uint8_t tag; } ScalarUnion;\n");
    }
    if float {
        c.push_str(include_str!("float.c"));
    }
    if capability {
        c.push_str(
            "typedef struct { void *context; int (*call)(void *, Bytes, Bytes); } Capability;\n",
        );
    }
    if directory {
        c.push_str(include_str!("directory.c"));
    }
    if sequence {
        c.push_str(include_str!("sequence.c"));
    }
    if arena {
        c.push_str(include_str!("arena.c"));
    }
    for (i, record) in program.aliases.records.all().enumerate() {
        let r = program.aliases.records.by_id(i);
        let mut types = values
            .contains(&i)
            .then_some(Ty::Record(r))
            .into_iter()
            .chain(
                projections
                    .range((i, None)..=(i, Some(usize::MAX)))
                    .map(|&(_, writes)| Ty::Fields(r, writes)),
            )
            .peekable();
        if types.peek().is_none() {
            continue;
        }
        writeln!(c, "// {}", record.name).unwrap();
        for layout in types {
            c.push_str("typedef struct {\n");
            if record.fields.is_empty() {
                c.push_str("    uint8_t unit;\n");
            }
            for (index, field) in record.fields.iter().enumerate() {
                // A returned owner must carry its own Buffer header.
                let field_ty = if matches!(field.ty, Ty::Buffer(_)) {
                    "Buffer".into()
                } else {
                    ty(field.ty)
                };
                if let Ty::Fields(_, writes) = layout {
                    let qualifier = if program.aliases.writes.access(writes, index)
                        == crate::ownership::Access::Shared
                    {
                        "const "
                    } else {
                        ""
                    };
                    writeln!(c, "    {qualifier}{field_ty} *f{index}; // {}", field.name).unwrap();
                } else {
                    writeln!(c, "    {field_ty} f{index}; // {}", field.name).unwrap();
                }
            }
            writeln!(c, "}} {};", ty(layout)).unwrap();
            if matches!(layout, Ty::Record(_)) && slices.contains(&i) {
                writeln!(
                    c,
                    "typedef struct {{ const void *data; size_t len; }} Parts{i};"
                )
                .unwrap();
            }
            if matches!(layout, Ty::Record(_)) && program.aliases.visibility.toolchain(&record.span)
            {
                match record.name.as_str() {
                    crate::host::STREAM => writeln!(c, "typedef R{i} TcpStream;").unwrap(),
                    crate::host::SENSOR => {
                        writeln!(c, "#define ALU_SENSOR\ntypedef R{i} SensorPort;").unwrap()
                    }
                    crate::host::EVENTS => {
                        writeln!(c, "#define ALU_EVENTS\ntypedef R{i} Events;").unwrap()
                    }
                    crate::host::IRQ0 => {
                        writeln!(c, "#define ALU_IRQ0\ntypedef R{i} Irq0;").unwrap()
                    }
                    crate::host::LAMP => {
                        writeln!(c, "#define ALU_LAMP\ntypedef R{i} Lamp;").unwrap()
                    }
                    _ => {}
                }
            }
            if matches!(layout, Ty::Record(_)) && recoveries.contains(&(i, RecoveryLayout::Pair)) {
                writeln!(
                    c,
                    "typedef struct {{ uint32_t error; union {{ Buffer buffer; struct {{ uint64_t value; R{i} record; }}; }}; }} Recovery{i};"
                )
                .unwrap();
            }
            if matches!(layout, Ty::Record(_))
                && recoveries.contains(&(i, RecoveryLayout::WithBuffer))
            {
                writeln!(c, "typedef struct {{ RESULT_HEADER; union {{ uint64_t value; Buffer buffer; }}; uint64_t second; R{i} record; }} BufferRecovery{i};").unwrap();
            }
            if matches!(layout, Ty::Record(_))
                && recoveries.contains(&(i, RecoveryLayout::WithScalar))
            {
                writeln!(c, "typedef struct {{ RESULT_HEADER; uint64_t value, second; R{i} record; }} WideRecovery{i};").unwrap();
            }
            if matches!(layout, Ty::Record(_)) && results.contains(&(i, false)) {
                writeln!(c, "typedef struct {{ RESULT_HEADER; union {{ struct {{ uint64_t value, second; }}; R{i} record; }}; }} RecordResult{i};").unwrap();
            }
            if matches!(layout, Ty::Record(_)) && results.contains(&(i, true)) {
                // Cleanup carries both the record and the second payload.
                writeln!(c, "typedef struct {{ RESULT_HEADER; union {{ uint64_t value; R{i} record; }}; uint64_t second; }} WideRecordResult{i};").unwrap();
            }
        }
    }
    for (tag, records) in &enums.by_tag {
        c.push_str("typedef struct { RESULT_HEADER; union { struct { uint64_t value, second; };");
        for id in records {
            write!(c, " R{id} r{id};").unwrap();
        }
        writeln!(c, " }}; }} Enum{tag};").unwrap();
        writeln!(c, "static Enum{tag} retag{tag}(Enum{tag} v, uint8_t error) {{ v.error = error; return v; }}").unwrap();
    }
    let operations = || {
        used.iter()
            .flat_map(|&i| program.bodies[i].blocks.values())
            .flat_map(|b| &b.instructions)
            .map(|i| &i.op)
    };
    if operations().any(|op| {
        matches!(
            op,
            Op::MatchesPath(..)
                | Op::OpenFile {
                    pattern: PathCheck::Raw(..),
                    ..
                }
        )
    }) {
        c.push_str(include_str!("path.c"));
    }
    if operations().any(|op| matches!(op, Op::Concat(..))) {
        c.push_str(include_str!("strings.c"));
    }
    if operations().any(|op| matches!(op, Op::Utf8(_))) {
        c.push_str(include_str!("utf8.c"));
    }
    if operations().any(|op| matches!(op, Op::SliceText(..) | Op::FindText(..))) {
        c.push_str(include_str!("text.c"));
    }
    let peak = frames::peak(program, entry, |p, i, called| {
        frames::frame(&p.bodies[i]).saturating_add(called)
    });
    if serving {
        writeln!(
            c,
            "#define ALU_FRAME_BYTES {peak}\nstatic _Thread_local uint8_t *next_frame;"
        )
        .unwrap();
    }
    let provider = crate::host::emit(program, entry, &used, &mut c);
    let native = provider.is_some() && !matches!(current().backend, Backend::Wasi(_));
    let bindings = provider.unwrap_or_default();
    let reserve = peak > 1024 * 1024 || peak > 0 && (serving || current().bits == 32);
    if reserve && native && matches!(current().backend, Backend::Darwin | Backend::Linux(_)) {
        writeln!(c, "static _Thread_local uint8_t arrays[{peak}];").unwrap();
        if !serving {
            c.push_str("static _Thread_local uint8_t *next_frame;\n");
        }
    } else if reserve {
        writeln!(
            c,
            "static uint8_t arrays[{peak}];\nstatic uint8_t *next_frame = arrays;"
        )
        .unwrap();
    }
    interfaces(
        &mut c,
        program,
        &methods
            .iter()
            .copied()
            .chain(callbacks.iter().filter(|(_, n)| *n == 0).map(|(i, _)| *i))
            .collect(),
        &required,
        &enums,
    );
    let lines = source
        .match_indices('\n')
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let line = |span: &Span| {
        program
            .aliases
            .visibility
            .location(span, 1 + lines.partition_point(|i| *i < span.start))
    };
    for &i in &used {
        writeln!(
            c,
            "{};",
            prototype(&program.signatures[i], i, methods.contains(&i), &enums)
        )
        .unwrap();
    }
    // A named function can also be called directly. An adapter unpacks
    // the callback's enclosing handlers without changing its normal ABI.
    for (i, bound) in callbacks {
        let sig = &program.signatures[i];
        let id = adapter(i, bound);
        if bound > 0 {
            c.push_str("typedef struct {\n");
            for (n, (_, t)) in sig.params[..bound].iter().enumerate() {
                writeln!(c, "    {} const *v{n};", enums.ty(*t)).unwrap();
            }
            for (slot, service) in services(sig).enumerate() {
                writeln!(c, "    S{service} s{slot};").unwrap();
            }
            writeln!(c, "}} E{id};").unwrap();
        }
        let mut args = (0..sig.params.len())
            .map(|n| {
                if n < bound {
                    format!("*((E{id} *)context)->v{n}")
                } else {
                    format!("v{n}")
                }
            })
            .collect::<Vec<_>>();
        args.extend(
            services(sig)
                .enumerate()
                .map(|(slot, _)| format!("((E{id} *)context)->s{slot}")),
        );
        let ret = if sig.result == Ty::Never {
            ""
        } else {
            "return "
        };
        writeln!(
            c,
            "{} {{ {ret}f{i}({}); }}",
            adapter_prototype(sig, i, true, bound, &enums),
            args.join(", ")
        )
        .unwrap();
    }
    let writes_line = operations().any(|op| matches!(op, Op::Write(..)));
    for i in used {
        let sig = &program.signatures[i];
        let body = &program.bodies[i];
        let connection = matches!(
            sig.name.as_str(),
            crate::host::CONNECTION_RESULTS | crate::host::RESOLVED_RESULTS
        ) && program.aliases.visibility.toolchain(&sig.span);
        if connection {
            // Call through the exact function pointer type. The provider
            // sees only the packed result and borrows this context until close.
            let service = sig.callbacks[0].service;
            let result = program.interfaces[service].operations[0].result;
            writeln!(
                c,
                "static Result connected{i}(void *ctx, const TcpStream *stream) {{
    S{service} *visit = ctx;
    {} value = visit->op0(visit->ctx0, stream);
    return (Result){{{}}};
}}",
                ty(result),
                success_fields("value", result)
            )
            .unwrap();
        }
        if module.is_none() || host_adapter(sig, program) {
            writeln!(
                c,
                "\n// {} at line {}\n{} {{",
                sig.name,
                line(&sig.span),
                prototype(&program.signatures[i], i, methods.contains(&i), &enums)
            )
            .unwrap();
        }
        let declarations = c.len();
        if connection {
            let slot = services(sig).count() - 1;
            let (action, peers) = if sig.name == crate::host::RESOLVED_RESULTS {
                (current().backend.adapter("Resolve", "lookup")?, "")
            } else {
                (
                    current().backend.adapter("NetConnect", "open")?,
                    ", &numeric_peer, 1",
                )
            };
            writeln!(c, "    return {action}(&s{slot}, connected{i}{peers});\n}}").unwrap();
            continue;
        }
        if sig.name == crate::host::SERVE && program.aliases.visibility.toolchain(&sig.span) {
            let slot = services(sig).count() - 1;
            let action = current().backend.adapter("NetAccept", "next")?;
            writeln!(c, "    return {action}(s{slot}.ctx0, s{slot}.op0);\n}}").unwrap();
            continue;
        }
        if crate::host::line(sig, &program.aliases.visibility) {
            c.push_str(include_str!("../adr_0071_host_environments/line.inc"));
            c.push_str("}\n");
            continue;
        }
        let names = Locals {
            captures: sig.captures.len(),
            mlir: module.is_some(),
        };
        let local = |id| names.name(id);
        if crate::host::trusted(sig, &program.aliases.visibility) {
            let slot = services(sig).count() - 1;
            if sig.name == crate::host::PARALLEL {
                let action = current().backend.adapter("Threads", "parallel")?;
                writeln!(c, "    return {action}(s{slot}.ctx0, s{slot}.op0);\n}}").unwrap();
                continue;
            }
            // Wrap only the callback. Emit the ordinary checked body and its cleanup.
            let (method, job) = match sig.name.as_str() {
                crate::host::SPLIT => ("splitOnWorkers", "SplitJob"),
                crate::host::PARTITION => ("partitionOnWorkers", "PartitionJob"),
                crate::host::CUT => ("cutOnWorkers", "CutJob"),
                crate::host::MUTATE => ("mutateOnWorker", "MutableByteJob"),
                _ => ("consumeOnWorker", "ByteJob"),
            };
            let action = current().backend.adapter("Threads", method)?;
            writeln!(
                c,
                "    {job} job = {{.context=s{slot}.ctx0, .invoke=s{slot}.op0}};"
            )
            .unwrap();
            if sig.name == crate::host::CUT {
                writeln!(c, "    job.cuts = {};", local(LocalId::from_raw(1.into()))).unwrap();
            }
            writeln!(c, "    s{slot}.ctx0 = &job; s{slot}.op0 = {action};").unwrap();
        }
        let captures = sig.captures.len();
        if methods.contains(&i) && (captures > 0 || services(sig).next().is_some()) {
            writeln!(c, "    E{i} *env = context;").unwrap();
            for (slot, id) in services(sig).enumerate() {
                writeln!(c, "    S{id} s{slot} = env->s{slot};").unwrap();
            }
        }
        for (id, l) in body.locals.iter().skip(captures + sig.params.len()) {
            if let Some(&result) = body.borrowed_buffers.get(id) {
                writeln!(
                    c,
                    "    Buffer *{} = &{}.buffer;",
                    local(id),
                    names.name(result)
                )
                .unwrap();
            } else if l.0 != Ty::Never {
                writeln!(c, "    {} {};", enums.ty(l.0), local(id)).unwrap();
            }
        }
        let frame = reserve && frames::frame(body) > 0;
        if frame {
            if native {
                c.push_str("    if (!next_frame) next_frame = arrays;\n");
            }
            c.push_str("    uint8_t *frame = next_frame;\n");
        }
        let mut offset = 0;
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            match inst.op {
                Op::Array(_, n) | Op::FixedArena(n) if frame => {
                    writeln!(
                        c,
                        "    uint8_t *storage_{} = frame + {offset};",
                        local(inst.dest)
                    )
                    .unwrap();
                    offset += n.max(1);
                }
                Op::Array(_, n) | Op::FixedArena(n) => {
                    writeln!(c, "    uint8_t storage_{}[{}];", local(inst.dest), n.max(1)).unwrap()
                }
                Op::EmptyBuffer | Op::Call(..)
                    if matches!(body.locals[inst.dest].0, Ty::Buffer(_)) =>
                {
                    writeln!(c, "    Buffer storage_{};", local(inst.dest)).unwrap()
                }
                _ => {}
            }
        }
        if frame {
            writeln!(c, "    next_frame = frame + {offset};").unwrap();
        }
        installations(&mut c, body, names, program);
        if let Some(ir) = module.as_deref_mut() {
            let setup = c.split_off(declarations);
            emitc::Function {
                body,
                names,
                enums: &enums,
                program,
                frame,
            }
            .write(ir, i, methods.contains(&i), &setup, &line);
            continue;
        }
        writeln!(c, "    goto {};", label(body.entry)).unwrap();
        for (id, block) in body.blocks.iter() {
            writeln!(c, "{}:", label(id)).unwrap();
            let tail = block
                .instructions
                .last()
                .is_some_and(|i| matches!(i.op, Op::Call(Target::Tail(_), ..)));
            for inst in &block.instructions {
                if frame && matches!(inst.op, Op::Call(Target::Tail(_), ..)) {
                    c.push_str("    next_frame = frame;\n");
                }
                writeln!(
                    c,
                    "    {} // line {}",
                    statement(inst, body, names, &program.aliases, &enums),
                    line(&body.sites[inst.site])
                )
                .unwrap();
            }
            if tail {
                continue;
            }
            if frame && matches!(block.exit, Exit::Return(_)) {
                c.push_str("    next_frame = frame;\n");
            }
            writeln!(
                c,
                "    {} // line {}",
                exit(&block.exit, sig.result, names, body, &enums),
                line(&body.sites[block.site])
            )
            .unwrap();
        }
        c.push_str("}\n");
    }
    let mut args = Vec::<String>::new();
    let mut files = vec![];
    let mut denied = String::new();
    let mut grants = Vec::new();
    for (_, ty) in &program.signatures[entry].params {
        match ty {
            Ty::SelfRef(record, Some(_)) => args.push(format!("&(R{}){{0}}", record.id)),
            Ty::Arguments => args.push("(Arguments){argv, (size_t)argc}".into()),
            Ty::Allocator(_) => args.push("&system_allocator".into()),
            Ty::AppendFile(_) => {
                let name = format!("file{}", files.len());
                files.push(format!("Writer {name}"));
                denied.push_str(", (Writer){NULL, denied}");
                args.push(name);
            }
            Ty::Capability(..) => {
                let name = format!("cap{}", files.len());
                files.push(format!("Capability {name}"));
                denied.push_str(", (Capability){0}");
                args.push(name);
            }
            Ty::AppendDir(scope) if native => {
                let index = grants.len();
                let open = if scope.read_only {
                    current().backend.adapter("FsOpenRead", "openRead")?
                } else {
                    current().backend.adapter("FsOpenAppend", "openAppend")?
                };
                grants.push(crate::host::directory_key(program, *scope));
                args.push(format!("(Directory){{&root{index}, {open}}}"));
            }
            Ty::AppendDir(_) => {
                let name = format!("dir{}", files.len());
                files.push(format!("Directory {name}"));
                denied.push_str(", (Directory){0}");
                args.push(name);
            }
            _ => unreachable!("checked command parameter"),
        }
    }
    for (id, service) in services(&program.signatures[entry]).zip(&program.services) {
        match service {
            HostService::Native => {
                let service = &program.interfaces[id];
                let fields = service
                    .operations
                    .iter()
                    .enumerate()
                    .map(|(slot, _)| {
                        if let Some(entry) = bindings.get(&(id, slot)) {
                            format!("NULL, {entry}")
                        } else {
                            "NULL, NULL".to_owned()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                args.push(format!("(S{id}){{{fields}}}"));
            }
            HostService::Request(error) => {
                writeln!(c, "static Result request{id}(void *ctx, Capability cap, Bytes key, Bytes data) {{\n    if (!cap.call || cap.call(cap.context, key, data)) return (Result){{.error={}}};\n    return (Result){{0}};\n}}", tag(*error)).unwrap();
                args.push(format!("(S{id}){{NULL, request{id}}}"));
            }
        }
    }
    let (ret, end) = match program.signatures[entry].result {
        Ty::Never => ("", ""),
        Ty::Unit => ("", " return 0;"),
        _ => (
            "intptr_t status = ",
            " return status >= 0 && status <= 255 ? (int)status : 2;",
        ),
    };
    if current().backend == Backend::Thumb {
        if !native {
            return Err(
                "thumbv6m-none-eabi requires an admitted board startup and link layout".into(),
            );
        }
        writeln!(
            c,
            "static int command(void) {{ {ret}f{entry}({});{end} }}",
            args.join(", ")
        )
        .unwrap();
        c.push_str(include_str!("../adr_0071_host_environments/startup.c"));
    } else if let Backend::Wasi(version) = current().backend {
        writeln!(
            c,
            "static int command(void) {{ {ret}f{entry}({}); finish_wasi();{end} }}",
            args.join(", ")
        )
        .unwrap();
        writeln!(c, "__attribute__((export_name(\"wasi:cli/run@{version}#run\"))) int run(void) {{ return command() != 0; }}").unwrap();
    } else if native {
        if !files.is_empty() {
            return Err(
                "native provider needs an explicit launch adapter for file capabilities".into(),
            );
        }
        entry::native_command(
            &mut c,
            entry,
            program.signatures[entry].result,
            &grants,
            &args,
        );
    } else if files.is_empty() {
        let setup = if writes_line {
            "signal(SIGPIPE, SIG_IGN);"
        } else {
            ""
        };
        writeln!(
            c,
            "int main(int argc, char **argv) {{\n    {setup}\n    {ret}f{entry}({});{end}\n}}",
            args.join(", ")
        )
        .unwrap();
    } else {
        writeln!(
            c,
            "int alunan_command(int argc, char **argv, {}) {{\n    {ret}f{entry}({});{end}\n}}",
            files.join(", "),
            args.join(", ")
        )
        .unwrap();
        c.push_str("#ifndef ALUNAN_EMBEDDED\nstatic Result denied(void *ctx, Bytes data) { return (Result){.error=WRITE_ERROR, .value=EACCES}; }\n");

        writeln!(c, "int main(int argc, char **argv) {{\n    signal(SIGPIPE, SIG_IGN);\n    return alunan_command(argc, argv{denied});\n}}\n#endif").unwrap();
    }
    Ok(c)
}

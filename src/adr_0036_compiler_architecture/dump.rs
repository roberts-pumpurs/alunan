//! Text view of the same checked blocks the two execution paths consume.
use super::Program;
use crate::{
    data::*,
    effects::{Call, Provider},
    moves::ArrayInit,
};
use std::fmt::Write;

fn local(id: LocalId) -> String {
    format!("v{}", id.into_raw().into_u32())
}

fn block(id: BlockId) -> String {
    format!("b{}", id.into_raw().into_u32())
}

fn provider(p: Provider) -> String {
    match p {
        Provider::Local(i) => format!("h{i}"),
        Provider::Parameter(i) => format!("p{i}"),
    }
}

fn locals(ids: &[LocalId]) -> String {
    ids.iter()
        .copied()
        .map(local)
        .collect::<Vec<_>>()
        .join(", ")
}

fn exit(edge: &Exit) -> String {
    match *edge {
        Exit::Diverge => "unreachable".into(),
        Exit::Return(None) => "return ()".into(),
        Exit::Return(Some(value)) => format!("return {}", local(value)),
        Exit::Jump(to) => format!("jump {}", block(to)),
        Exit::Branch { test, yes, no } => {
            format!("if {} then {} else {}", local(test), block(yes), block(no))
        }
        Exit::Propagate {
            result,
            dest,
            success,
            failure,
        } => format!(
            "try {} -> ok {} in {}, err {}",
            local(result),
            local(dest),
            block(success),
            block(failure)
        ),
    }
}

impl Program {
    fn call_name(&self, call: &Call) -> String {
        let target = &self.signatures[call.function].name;
        let mut name = format!("{target}#{}", call.function);
        if !call.providers.is_empty() {
            let bindings = call
                .providers
                .iter()
                .copied()
                .map(provider)
                .collect::<Vec<_>>();
            write!(name, "[{}]", bindings.join(", ")).unwrap();
        }
        name
    }

    fn operation(&self, inst: &Instruction, body: &Body) -> String {
        let ty = body.locals[inst.dest].0;
        let storage = |p: Place| {
            let name = local(p.local);
            if let Some(i) = p.field {
                let r = body.locals[p.local].0.record().unwrap();
                format!("{name}.{}", self.aliases.records.get(r).fields[i].name)
            } else {
                name
            }
        };
        match &inst.op {
            Op::Bytes(bytes) if ty == Ty::Text => {
                format!("{:?}", std::str::from_utf8(bytes).unwrap())
            }
            Op::Copy(x) if ty == Ty::Bytes && body.locals[*x].0 == Ty::Text => {
                format!("bytes({})", local(*x))
            }
            Op::Call(target, args, _) => {
                let callee = match target {
                    Target::Abstract(name) => format!("trait {name}"),
                    Target::Tail(i) => format!("tail call {}#{i}", self.signatures[*i].name),
                    Target::Function(call) => format!("call {}", self.call_name(call)),
                    Target::Operation {
                        service,
                        slot,
                        provider: p,
                    } => {
                        let interface = &self.interfaces[*service];
                        format!(
                            "request {}.{} via {}",
                            interface.name,
                            interface.operations[*slot].name,
                            provider(*p)
                        )
                    }
                };
                format!("{callee}({})", locals(args))
            }
            Op::Constant(n) if ty == Ty::Float => format!("{:?}", f64::from_bits(*n as u64)),
            Op::Constant(n) => ty
                .signed_value(*n)
                .map_or_else(|| n.to_string(), |v| v.to_string()),
            Op::Bytes(bytes) => format!("b\"{}\"", bytes.escape_ascii()),
            Op::Copy(x) if matches!(ty, Ty::Receiver(..)) => format!("&{}", local(*x)),
            Op::LendFields(src, _) => {
                format!("borrow {} as {}", local(*src), ty.name(&self.aliases))
            }
            Op::Record(values) => {
                let t = &self.aliases.records.get(ty.record().unwrap());
                let fields = t
                    .fields
                    .iter()
                    .zip(values)
                    .map(|(f, x)| format!("{}: {}", f.name, local(*x)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{} {{ {fields} }}", t.name)
            }
            Op::FieldAddress(x, index) => {
                let record = body.locals[*x].0.record().unwrap();
                let mode = if matches!(
                    ty,
                    Ty::SelfRef(_, Some(_))
                        | Ty::SelectedField(_, crate::ownership::Access::Exclusive)
                        | Ty::SelectedStorage(_, crate::ownership::Access::Exclusive)
                ) {
                    "mut "
                } else {
                    ""
                };
                format!(
                    "&{mode}{}.{}",
                    local(*x),
                    self.aliases.records.get(record).fields[*index].name
                )
            }
            Op::StoreField(x, index, v) => {
                let r = body.locals[*x].0.record().unwrap();
                format!(
                    "{}.{} = {}",
                    local(*x),
                    self.aliases.records.get(r).fields[*index].name,
                    local(*v)
                )
            }
            Op::Field(x, index) | Op::FieldView(x, index) => {
                let record = body.locals[*x].0.record().unwrap();
                let suffix = match inst.op {
                    Op::FieldView(..) if ty == Ty::Text => ".asStr()",
                    Op::FieldView(..) => ".bytes()",
                    _ => "",
                };
                format!(
                    "{}.{}{suffix}",
                    local(*x),
                    self.aliases.records.get(record).fields[*index].name
                )
            }
            Op::Copy(x) => format!("copy {}", local(*x)),
            Op::Take(x) | Op::MoveBuffer(x) => format!("move {}", local(*x)),
            Op::Inject(x, s) => format!("union {} as {}", local(*x), s.ty().name(&self.aliases)),
            Op::IsMember(x, s) => {
                format!("{} is {}", local(*x), s.shape().ty().name(&self.aliases))
            }
            Op::IsCase(x, c) => format!(
                "{} is {}",
                local(*x),
                c.name(
                    &self.aliases,
                    matches!(body.locals[*x].0, Ty::Error(_) | Ty::BorrowedError(_))
                )
            ),
            Op::EnumError(x, member) => {
                format!("Err({} {})", member.name(&self.aliases), local(*x))
            }
            Op::ScalarError(x, c) => format!("{}({})", c.name(&self.aliases), local(*x)),
            Op::WrapError(x, c) => format!("{}.mapErr({})", local(*x), c.name(&self.aliases)),
            Op::Recovery([a, b]) => format!("Err(({}, {}))", local(*a), local(*b)),
            Op::PairError([a, b], c) => {
                format!("{}({}, {})", c.name(&self.aliases), local(*a), local(*b))
            }
            Op::UnwrapError(x, index) => format!("error payload {}[{index}]", local(*x)),
            Op::ReadSuccess(x) => format!("read-success {}", local(*x)),
            Op::Payload(x) => format!("payload {}", local(*x)),
            Op::NoView => "None".into(),
            Op::IsSome(x) => format!("{} is Some", local(*x)),
            Op::SliceText(x, a, b) => {
                format!("sliceText({}, {}, {})", local(*x), local(*a), local(*b))
            }
            Op::MatchesPath(x, y) => format!("matchesPath({}, {})", local(*x), local(*y)),
            Op::FindText(x, y) => format!("findText({}, {})", local(*x), local(*y)),
            Op::Utf8(x) => format!("utf8({})", local(*x)),
            Op::Utf8Offset(x) => format!("{}.offset()", local(*x)),
            Op::Utf8Incomplete(x) => format!("{}.incomplete()", local(*x)),
            Op::SetInfoExit(x, InfoExit::Panic) => format!("panic({})", local(*x)),
            Op::SetInfoExit(x, InfoExit::Raise) => format!("Raise.raise({})", local(*x)),
            Op::IsInfoExit(x, InfoExit::Panic) => format!("{} is Panic", local(*x)),
            Op::IsInfoExit(x, InfoExit::Raise) => format!("{} is Raise<PanicInfo>", local(*x)),
            Op::PanicCode(x) => format!("{}.code()", local(*x)),
            Op::Len(x) => format!("{}.len()", local(*x)),
            Op::Index(x, i) => format!("{}[{}]", local(*x), local(*i)),
            Op::ByteRef(x, ByteIndex::First) => format!("{}.ptr", local(*x)),
            Op::ByteRef(x, ByteIndex::At(i)) => format!("borrow {}[{}]", local(*x), local(*i)),
            Op::LoadRef(x) => format!("{}.*", local(*x)),
            Op::StoreRef(x, v) => format!("{}.* = {}", local(*x), local(*v)),
            Op::FixedArena(size) => format!("Arena.fixed({size})"),
            Op::OpenArena(id) => format!("allocator({})", local(*id)),
            Op::Reset(id) => format!("{}.reset()", local(*id)),
            Op::Array(ArrayInit::Fill(byte), size) => format!("[{byte}u8; {size}]"),
            Op::Array(ArrayInit::Copy(x), _) => format!("copy array {}", local(*x)),
            Op::Store(x, i, v) => format!("{}[{}] = {}", local(*x), local(*i), local(*v)),
            Op::Slice(x, a, b) => format!("slice {}[{}..{}]", local(*x), local(*a), local(*b)),
            Op::Pair(parts) => format!("({})", locals(parts)),
            Op::Part(x, i) => format!("{}.{i}", local(*x)),
            Op::FloatBinary(op, x, y) | Op::Binary(op, x, y) => {
                format!("{} {} {}", local(*x), op.symbol(), local(*y))
            }
            Op::Not(x) => format!("!{}", local(*x)),
            Op::CheckedAdd(x, y) => format!("checkedAdd({}, {})", local(*x), local(*y)),
            Op::Convert(op, x) => format!("{}({})", op.name(), local(*x)),
            Op::Bits(op, x, y) => format!("{}({}, {})", op.name(), local(*x), local(*y)),
            Op::WrappingAdd(x, y) => format!("wrappingAdd({}, {})", local(*x), local(*y)),
            Op::GetByte(x, i) => format!("getByte({}, {})", local(*x), local(*i)),
            Op::SliceLiteral(items) => format!("&[{}]", locals(items)),
            Op::Concat(parts, alloc) => {
                format!("String.concat({}, {})", local(*parts), local(*alloc))
            }
            Op::EmptyBuffer => format!("{}.empty()", ty.storage().unwrap().name()),
            Op::BufferView(x) if ty == Ty::ByteArray => format!("{}.bytesMut()", local(*x)),
            Op::BufferView(x) if ty == Ty::Text => format!("{}.asStr()", local(*x)),
            Op::BufferView(x) if matches!(ty, Ty::RecordSlice(_)) => {
                format!("{}.items()", local(*x))
            }
            Op::BufferView(x) => format!("{}.bytes()", local(*x)),
            Op::Swap([a, b]) => format!("swap({}, {})", storage(*a), storage(*b)),
            Op::Clear(x) => format!("{}.clear()", storage(*x)),
            Op::Append {
                buffer,
                bytes,
                allocator,
            } if body.locals[*bytes].0 == Ty::Text => match allocator {
                Some(a) => format!(
                    "{}.appendGrowing({}, {})",
                    storage(*buffer),
                    local(*bytes),
                    local(*a)
                ),
                None => format!(
                    "{}.appendWithinCapacity({})",
                    storage(*buffer),
                    local(*bytes)
                ),
            },
            Op::Append {
                buffer,
                bytes,
                allocator: Some(a),
            } => format!(
                "appendGrowing({}, {}, {})",
                storage(*buffer),
                local(*bytes),
                local(*a)
            ),
            Op::Append {
                buffer,
                bytes,
                allocator: None,
            } => format!(
                "appendWithinCapacity({}, {})",
                storage(*buffer),
                local(*bytes)
            ),
            Op::Free { buffer, allocator } => format!(
                "{}.free(move {}, {})",
                body.locals[*buffer].0.storage().unwrap().name(),
                local(*buffer),
                local(*allocator)
            ),
            Op::Read(x) => format!("Stdin.read({})", local(*x)),
            Op::OpenFile { dir, path, .. } => {
                format!(
                    "{}.{}({})",
                    local(*dir),
                    if body.locals[*dir].0.file_policy().unwrap().read_only {
                        "openRead"
                    } else {
                        "openAppend"
                    },
                    local(*path)
                )
            }
            Op::LendFile(f) if body.locals[*f].0.file_result() => {
                format!("borrow Ok file from {}", local(*f))
            }
            Op::LendFile(f) => format!("&mut {}", local(*f)),
            Op::CloseFile(f, _) => format!(
                "{}File.close(move {})",
                if body.locals[*f].0.file_policy().unwrap().read_only {
                    "Read"
                } else {
                    "Append"
                },
                local(*f)
            ),
            Op::FileRead(f, Some(offset), x) => {
                format!("{}.readAt({}, {})", local(*f), local(*offset), local(*x))
            }
            Op::FileRead(f, None, x) => format!("{}.read({})", local(*f), local(*x)),
            Op::FileAppendSome(f, x) => format!("{}.appendSome({})", local(*f), local(*x)),
            Op::SyncFile(f, _) => format!("{}.sync()", local(*f)),
            Op::FileAppend(f, x) => format!("{}.append({})", local(*f), local(*x)),
            Op::Write(channel, x) => format!("{channel:?}.line({})", local(*x)),
            Op::Ok(x) => format!("Ok({})", local(*x)),
            Op::Failure(crate::stream::Failure::Variant(e, n)) => {
                crate::patterns::Case::Variant(*e, *n)
                    .name(&self.aliases, matches!(ty, Ty::Error(_)))
            }
            Op::Failure(reason) => format!("Err({reason:?})"),
            Op::Comptime(..) => unreachable!("comptime calls folded before execution"),
            Op::Rust(
                crate::adr_0092_binding_generation::Operation::Visit { index, slot },
                args,
            ) => {
                format!("rust visit {index}({}, callback {slot})", locals(args))
            }
            Op::Rust(crate::adr_0092_binding_generation::Operation::Invoke(index), args) => {
                format!("rust {index}({})", locals(args))
            }
            Op::Rust(crate::adr_0092_binding_generation::Operation::Release(_), args) => {
                format!("rust release({})", locals(args))
            }
            Op::Abort => "abort()".into(),
            Op::CheckDecrease(_)
            | Op::CheckProgress(_)
            | Op::CheckPredicate(..)
            | Op::BoundLiteral(_)
            | Op::BoundLength
            | Op::BoundCall(..)
            | Op::SnapshotLimit(_)
            | Op::AssumeLimit(..)
            | Op::CheckLimit(..)
            | Op::CheckRead(..)
            | Op::CheckEscape(..)
            | Op::CheckCallbackExit(_)
            | Op::ReserveRelease(_)
            | Op::EndGrant(_)
            | Op::EndAllocator(_)
            | Op::CheckLive(_)
            | Op::BorrowPlace(_)
            | Op::ForgetField(..)
            | Op::ForgetCounter => unreachable!("proof instructions erased"),
        }
    }

    pub fn dump(&self, source: &str) -> String {
        let starts: Vec<_> = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        let location = |span: &Span| {
            let line = starts.partition_point(|&start| start <= span.start);
            let col = source[starts[line - 1]..span.start].chars().count() + 1;
            let location = self.aliases.visibility.location(span, line);
            format!("@{location}:{col}")
        };
        let mut out = String::new();
        for (index, (sig, body)) in self.signatures.iter().zip(&self.bodies).enumerate() {
            let args = sig
                .captures
                .iter()
                .chain(&sig.params)
                .enumerate()
                .map(|(i, (name, t))| {
                    let kind = if i < sig.captures.len() {
                        "capture "
                    } else {
                        ""
                    };
                    format!(
                        "{kind}v{i} {name}: {}",
                        t.scoped_name(&self.aliases, &sig.file_parameters)
                    )
                })
                .collect::<Vec<_>>();
            writeln!(
                out,
                "fn {}#{index}({}) -> {}  {}",
                sig.name,
                args.join(", "),
                sig.result.scoped_name(&self.aliases, &sig.file_parameters),
                location(&sig.span)
            )
            .unwrap();
            let services = sig
                .needs
                .iter()
                .filter_map(|effect| match effect {
                    crate::effects::Effect::User(id) => Some(self.interfaces[*id].name.as_str()),
                    _ => None,
                })
                .chain(sig.callbacks.iter().map(|callback| callback.name.as_str()));
            for (i, service) in services.enumerate() {
                writeln!(out, "  p{i} = {service}").unwrap();
            }
            for (i, h) in body.installations.iter().enumerate() {
                let methods = h
                    .methods
                    .iter()
                    .map(|m| self.call_name(m))
                    .collect::<Vec<_>>();
                writeln!(
                    out,
                    "  h{i} = {}({}) with {}  {}",
                    self.interfaces[h.service].name,
                    locals(&h.captures),
                    methods.join(", "),
                    location(&h.span)
                )
                .unwrap();
            }
            for (view, owner) in body.borrowed_buffers.iter() {
                writeln!(
                    out,
                    "  {} borrows payload of {}",
                    local(view),
                    local(*owner)
                )
                .unwrap();
            }
            for (id, b) in body.blocks.iter() {
                writeln!(out, "{}:", block(id)).unwrap();
                for inst in &b.instructions {
                    writeln!(
                        out,
                        "  {}: {} = {}  {}",
                        local(inst.dest),
                        body.locals[inst.dest].0.name(&self.aliases),
                        self.operation(inst, body),
                        location(&body.sites[inst.site])
                    )
                    .unwrap();
                }
                writeln!(
                    out,
                    "  {}  {}",
                    exit(&b.exit),
                    location(&body.sites[b.site])
                )
                .unwrap();
            }
            out.push('\n');
        }
        out
    }
}

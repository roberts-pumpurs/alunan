use super::Program;
use crate::adr_0047_abort::Aborted;
use crate::{
    allocation::{Allocator, Buffer},
    data::*,
    effects::{Call, Effect, HostOutput, HostService, Provider},
    stream::Failure,
};
use std::io;

// Booleans and bytes use the same scalar slots as offsets. The checker
// establishes their types before the interpreter sees a program.
enum Value<'a> {
    Scalar(usize),
    Bytes(&'a [u8]),
    Arguments(&'a [&'a [u8]]),
    Array(Box<[u8]>),
    SlicePair([(usize, usize, usize); 2]),
    Buffer(Buffer),
    OwnedSuccess(Buffer),
    Allocator(usize),
    Slice {
        array: usize,
        start: usize,
        end: usize,
    },
    Result(Result<usize, Failure>),
    NestedSuccess(Result<usize, Failure>),
}
impl Value<'_> {
    fn copy(&self) -> Self {
        match *self {
            Self::Scalar(n) => Self::Scalar(n),
            Self::SlicePair(parts) => Self::SlicePair(parts),
            Self::Bytes(b) => Self::Bytes(b),
            Self::Arguments(a) => Self::Arguments(a),
            Self::Slice { array, start, end } => Self::Slice { array, start, end },
            Self::Result(r) => Self::Result(r),
            Self::NestedSuccess(r) => Self::NestedSuccess(r),
            Self::Array(_) | Self::Allocator(_) | Self::Buffer(_) | Self::OwnedSuccess(_) => {
                unreachable!("checked noncopyable resource")
            }
        }
    }

    fn allocator(&self) -> usize {
        let Self::Allocator(id) = self else {
            unreachable!("checked allocator")
        };
        *id
    }

    fn buffer(&mut self) -> &mut Buffer {
        let (Self::Buffer(buf) | Self::OwnedSuccess(buf)) = self else {
            unreachable!("checked buffer")
        };
        buf
    }

    fn scalar(&self) -> usize {
        let Self::Scalar(x) = self else {
            unreachable!("checked scalar")
        };
        *x
    }
    fn bytes<'a>(&'a self, stack: &'a [Value<'_>]) -> &'a [u8] {
        match self {
            Self::Bytes(x) => x,
            Self::Array(x) => x,
            Self::Buffer(buffer) | Self::OwnedSuccess(buffer) => buffer.bytes(),
            Self::Slice { array, start, end } => &stack[*array].bytes(stack)[*start..*end],
            _ => unreachable!("checked bytes"),
        }
    }
    fn take_owned(&mut self) -> Self {
        std::mem::replace(self, Self::Scalar(0))
    }

    fn result(&self) -> Result<usize, Failure> {
        if matches!(self, Self::OwnedSuccess(_) | Self::NestedSuccess(_)) {
            return Ok(0);
        }
        let Self::Result(r) = self else {
            unreachable!("checked Result")
        };
        *r
    }
}

// Each slot was bound during lowering. Forwarded slots follow the caller's
// frame back to the installation. A method runs in that enclosing scope.
struct Scope<'a> {
    parent: Option<&'a Scope<'a>>,
    base: usize,
    bindings: Vec<usize>,
    providers: &'a [Provider],
    body: &'a Body,
}

impl Scope<'_> {
    // Captures point into the installer. Arguments point into the caller.
    // Lowering snapshots mutable scalar reads before evaluating later args.
    fn slot(&self, id: LocalId) -> usize {
        let i = self.body.storage(id).into_raw().into_u32() as usize;
        self.bindings.get(i).copied().unwrap_or(self.base + i)
    }

    fn method(
        &self,
        mut provider: Provider,
        operation: usize,
    ) -> Result<(&Self, &Call, &[LocalId]), usize> {
        let mut scope = self;
        loop {
            match provider {
                Provider::Local(index) => {
                    let handler = &scope.body.installations[index];
                    return Ok((scope, &handler.methods[operation], &handler.captures));
                }
                Provider::Parameter(index) => {
                    let Some(parent) = scope.parent else {
                        return Err(index);
                    };
                    provider = scope.providers[index];
                    scope = parent;
                }
            }
        }
    }
}

struct Io<'a> {
    input: &'a mut dyn io::Read,
    output: &'a mut dyn HostOutput,
    diagnostics: &'a mut dyn HostOutput,
}

fn writable<'a>(stack: &'a mut [Value<'_>], slot: usize) -> &'a mut [u8] {
    // Slice creation flattens every derived offset to its backing array.
    let (parent, range) = match stack[slot] {
        Value::Slice { array, start, end } => (array, start..end),
        Value::Array(ref bytes) => (slot, 0..bytes.len()),
        _ => unreachable!("checked mutable byte view"),
    };
    let Value::Array(bytes) = &mut stack[parent] else {
        unreachable!("checked byte array")
    };
    &mut bytes[range]
}

impl Io<'_> {
    fn request(
        &mut self,
        service: HostService,
        arg: usize,
        stack: &mut [Value<'_>],
    ) -> Result<usize, Failure> {
        match service {
            HostService::Input => crate::stream::read(self.input, writable(stack, arg)),
            HostService::Output | HostService::Diagnostics => {
                let writer = if matches!(service, HostService::Output) {
                    &mut self.output
                } else {
                    &mut self.diagnostics
                };
                writer
                    .line(stack[arg].bytes(stack))
                    .map(|()| 0)
                    .map_err(|e| Failure::Write(e.kind()))
            }
        }
    }
}

pub struct Reporter<'p> {
    program: &'p Program,
    entry: usize,
}

impl Reporter<'_> {
    #[cfg(test)]
    pub fn report(
        &self,
        line: &[u8],
        pattern: &[u8],
        output: &mut dyn HostOutput,
    ) -> Result<bool, io::ErrorKind> {
        self.report_outcome(line, pattern, output).unwrap()
    }

    pub fn report_outcome(
        &self,
        line: &[u8],
        pattern: &[u8],
        output: &mut dyn HostOutput,
    ) -> Result<Result<bool, io::ErrorKind>, Aborted> {
        Ok(self
            .program
            .execute(
                self.entry,
                Scope {
                    parent: None,
                    base: 0,
                    bindings: vec![],
                    providers: &[],
                    body: &self.program.bodies[self.entry],
                },
                &mut vec![Value::Bytes(line), Value::Bytes(pattern)],
                &mut [],
                &mut Io {
                    input: &mut io::empty(),
                    output,
                    diagnostics: &mut io::sink(),
                },
            )?
            .result()
            .map(|n| n != 0)
            .map_err(|error| match error {
                Failure::Write(kind) => kind,
                _ => unreachable!("checked WriteError result"),
            }))
    }
}

impl Program {
    #[cfg(test)]
    pub fn command(
        &self,
        argv: &[&[u8]],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
        diagnostics: &mut dyn HostOutput,
        allocator: &mut dyn Allocator,
    ) -> Option<u8> {
        self.command_outcome(argv, input, output, diagnostics, allocator)
            .map(Result::unwrap)
    }

    pub fn command_outcome(
        &self,
        argv: &[&[u8]],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
        diagnostics: &mut dyn HostOutput,
        allocator: &mut dyn Allocator,
    ) -> Option<Result<u8, Aborted>> {
        let entry = self.command?;
        let mut stack = vec![Value::Arguments(argv)];
        if self.signatures[entry].params.len() == 2 {
            stack.push(Value::Allocator(0));
        }
        let scope = Scope {
            parent: None,
            base: 0,
            bindings: vec![],
            providers: &[],
            body: &self.bodies[entry],
        };
        let result = self.execute(
            entry,
            scope,
            &mut stack,
            &mut [allocator],
            &mut Io {
                input,
                output,
                diagnostics,
            },
        );
        Some(result.map(|v| v.scalar() as u8))
    }

    #[cfg(test)]
    pub fn stream(
        &self,
        pattern: &[u8],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
    ) -> Option<Result<bool, Failure>> {
        self.stream_with_allocators(
            pattern,
            input,
            output,
            &mut [&mut crate::allocation::System],
        )
    }

    #[cfg(test)]
    pub fn stream_with_allocators(
        &self,
        pattern: &[u8],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
        allocators: &mut [&mut dyn Allocator],
    ) -> Option<Result<bool, Failure>> {
        self.stream_outcome(pattern, input, output, allocators)
            .map(Result::unwrap)
    }

    pub fn stream_outcome(
        &self,
        pattern: &[u8],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
        allocators: &mut [&mut dyn Allocator],
    ) -> Option<Result<Result<bool, Failure>, Aborted>> {
        let entry = self.signatures.iter().position(|f| {
            f.name == "main"
                && matches!(f.params.first(), Some((_, Ty::Bytes)))
                && f.params[1..]
                    .iter()
                    .all(|(_, t)| matches!(t, Ty::Allocator(_)))
                && f.params.len() - 1 <= allocators.len()
                && matches!(f.result, Ty::Result(Success::BOOL, _))
        })?;
        let mut stack = vec![Value::Bytes(pattern)];
        stack.extend((0..self.signatures[entry].params.len() - 1).map(Value::Allocator));
        let scope = Scope {
            parent: None,
            base: 0,
            bindings: vec![],
            providers: &[],
            body: &self.bodies[entry],
        };
        Some(
            self.execute(
                entry,
                scope,
                &mut stack,
                allocators,
                &mut Io {
                    input,
                    output,
                    diagnostics: &mut io::sink(),
                },
            )
            .map(|v| v.result().map(|n| n != 0)),
        )
    }

    pub fn reporter(&self) -> Result<Reporter<'_>, &'static str> {
        let entry = self
            .signatures
            .iter()
            .position(|f| f.name == "main")
            .or_else(|| self.signatures.iter().position(|f| f.name == "report"))
            .ok_or("run requires a main or report function")?;
        let sig = &self.signatures[entry];
        if !sig.callbacks.is_empty()
            || !sig
                .params
                .iter()
                .map(|(_, ty)| *ty)
                .eq([Ty::Bytes, Ty::Bytes])
            || sig.result != Ty::REPORT
        {
            return Err(
                "run expects a streaming main with a pattern and at most one allocator, or (Bytes, Bytes) -> Result<Bool, WriteError>",
            );
        }
        if sig.needs.contains(&Effect::Stdin) {
            return Err(
                "stdin requires a streaming main(Bytes) -> Result<Bool, ReadError | WriteError>",
            );
        }
        if sig.needs.iter().any(|e| matches!(e, Effect::User(_))) {
            return Err("run requires a handler for each user-defined effect at the entry point");
        }
        Ok(Reporter {
            program: self,
            entry,
        })
    }

    fn execute<'a>(
        &'a self,
        index: usize,
        mut scope: Scope<'_>,
        stack: &mut Vec<Value<'a>>,
        allocators: &mut [&mut dyn Allocator],
        io: &mut Io<'_>,
    ) -> Result<Value<'a>, Aborted> {
        let body = &self.bodies[index];
        stack.resize_with(scope.base + body.locals.len(), || Value::Scalar(0));
        // A tail call can replace scalar parameters. They belong to this
        // frame, even when two arguments came from one slot in the caller.
        for (i, slot) in scope
            .bindings
            .iter_mut()
            .enumerate()
            .skip(self.signatures[index].captures.len())
        {
            if let Value::Scalar(n) = stack[*slot] {
                *slot = scope.base + i;
                stack[*slot] = Value::Scalar(n);
            }
        }
        let mut block = body.entry;
        let result = 'run: loop {
            let code = &body.blocks[block];
            for instr in &code.instructions {
                let get = |id: LocalId| &stack[scope.slot(id)];
                let value = match &instr.op {
                    Op::Abort => return Err(Aborted),
                    Op::Bytes(bytes) => Value::Bytes(bytes),
                    Op::Constant(n) => Value::Scalar(*n),
                    Op::Copy(x) | Op::Take(x) if body.locals[*x].0.buffer_result() => {
                        stack[scope.slot(*x)].take_owned()
                    }
                    Op::Copy(x) | Op::Take(x) => get(*x).copy(),
                    Op::IsCase(id, case) => Value::Scalar(case.matches(get(*id).result()) as usize),
                    Op::Payload(id) if body.locals[*id].0.nested_result() => {
                        let Value::NestedSuccess(inner) = get(*id) else {
                            unreachable!("checked nested success")
                        };
                        Value::Result(*inner)
                    }
                    Op::Payload(id) if body.locals[*id].0.buffer_result() => {
                        let Value::OwnedSuccess(owner) = stack[scope.slot(*id)].take_owned() else {
                            unreachable!("checked successful buffer")
                        };
                        Value::Buffer(owner)
                    }
                    Op::PanicCode(id) => {
                        let Err(Failure::Panic(code)) = get(*id).result() else {
                            unreachable!("checked PanicInfo")
                        };
                        Value::Scalar(usize::from(code))
                    }
                    Op::Payload(id) => {
                        Value::Scalar(get(*id).result().expect("checked success arm"))
                    }
                    Op::EmptyBuffer => Value::Buffer(Buffer::default()),
                    Op::MoveBuffer(id) => {
                        Value::Buffer(std::mem::take(stack[scope.slot(*id)].buffer()))
                    }
                    Op::BufferView(id) => Value::Slice {
                        array: scope.slot(*id),
                        start: 0,
                        end: get(*id).bytes(stack).len(),
                    },
                    Op::Clear(id) => {
                        stack[scope.slot(*id)].buffer().clear();
                        Value::Scalar(0)
                    }
                    Op::Free { buffer, allocator } => {
                        let index = get(*allocator).allocator();
                        std::mem::take(stack[scope.slot(*buffer)].buffer()).free(allocators[index]);
                        Value::Scalar(0)
                    }
                    Op::Append {
                        buffer,
                        bytes,
                        allocator,
                    } => {
                        let slot = scope.slot(*buffer);
                        let index = allocator.map(|id| get(id).allocator());
                        let mut dest = std::mem::take(stack[slot].buffer());
                        let source = stack[scope.slot(*bytes)].bytes(stack);
                        let result = match index {
                            Some(i) => dest.append(source, Some(allocators[i])),
                            None => dest.append(source, None),
                        };
                        *stack[slot].buffer() = dest;
                        Value::Result(result.map(|()| 0))
                    }
                    Op::CheckDecrease(_)
                    | Op::CheckPredicate(..)
                    | Op::CheckEscape(..)
                    | Op::CheckCallbackExit(_)
                    | Op::ReserveRelease(_)
                    | Op::CheckLive(_)
                    | Op::ForgetCounter
                    | Op::BoundLiteral(_)
                    | Op::BoundCall(..)
                    | Op::SnapshotLimit(_)
                    | Op::AssumeLimit(..)
                    | Op::CheckLimit(..)
                    | Op::CheckRead(..) => unreachable!("proof instructions erased"),
                    Op::Read(into) => {
                        Value::Result(io.request(HostService::Input, scope.slot(*into), stack))
                    }
                    Op::LoadByte(id) => Value::Scalar(get(*id).bytes(stack)[0] as usize),
                    Op::StoreByte(id, value) => {
                        let byte = get(*value).scalar() as u8;
                        writable(stack, scope.slot(*id))[0] = byte;
                        Value::Scalar(0)
                    }
                    Op::SlicePair(parts) => Value::SlicePair(parts.map(|id| {
                        let Value::Slice { array, start, end } = *get(id) else {
                            unreachable!("checked slice return")
                        };
                        (array, start, end)
                    })),
                    Op::Part(id, index) => {
                        let Value::SlicePair(parts) = *get(*id) else {
                            unreachable!("checked pair")
                        };
                        let (array, start, end) = parts[*index];
                        Value::Slice { array, start, end }
                    }
                    Op::Slice(source, ..) | Op::ByteRef(source, _) => {
                        let (start, end) = match instr.op {
                            Op::Slice(_, a, b) => (get(a).scalar(), get(b).scalar()),
                            Op::ByteRef(_, ByteIndex::First) => (0, 1),
                            Op::ByteRef(_, ByteIndex::At(i)) => {
                                let start = get(i).scalar();
                                (start, start + 1)
                            }
                            _ => unreachable!(),
                        };
                        // A returned view may outlive local aliases in this frame.
                        // Store its range relative to the original owner.
                        match *get(*source) {
                            Value::Bytes(bytes) => Value::Bytes(&bytes[start..end]),
                            Value::Slice {
                                array, start: base, ..
                            } => Value::Slice {
                                array,
                                start: base + start,
                                end: base + end,
                            },
                            Value::Array(_) => Value::Slice {
                                array: scope.slot(*source),
                                start,
                                end,
                            },
                            _ => unreachable!("checked byte slice"),
                        }
                    }
                    Op::Array(init, size) => Value::Array(match init {
                        crate::moves::ArrayInit::Fill(byte) => {
                            vec![*byte; *size].into_boxed_slice()
                        }
                        crate::moves::ArrayInit::Copy(src) => get(*src).bytes(stack).into(),
                    }),
                    Op::Store(array, index, value) => {
                        let i = get(*index).scalar();
                        let byte = get(*value).scalar() as u8;
                        writable(stack, scope.slot(*array))[i] = byte;
                        Value::Scalar(0)
                    }
                    Op::Len(x) => Value::Scalar(match get(*x) {
                        Value::Arguments(argv) => argv.len(),
                        other => other.bytes(stack).len(),
                    }),
                    Op::CheckedAdd(a, b) => Value::Result(
                        get(*a)
                            .scalar()
                            .checked_add(get(*b).scalar())
                            .ok_or(Failure::Overflow),
                    ),
                    Op::WrappingAdd(a, b) => {
                        Value::Scalar(get(*a).scalar().wrapping_add(get(*b).scalar()))
                    }
                    Op::GetByte(bytes, i) => Value::Result(
                        get(*bytes)
                            .bytes(stack)
                            .get(get(*i).scalar())
                            .copied()
                            .map(usize::from)
                            .ok_or(Failure::BoundsError),
                    ),
                    Op::Index(bytes, i) => match get(*bytes) {
                        Value::Arguments(argv) => Value::Bytes(argv[get(*i).scalar()]),
                        other => Value::Scalar(other.bytes(stack)[get(*i).scalar()] as usize),
                    },
                    Op::Not(x) => Value::Scalar((get(*x).scalar() == 0) as usize),
                    Op::Binary(op, a, b) => {
                        let (x, y) = (get(*a).scalar(), get(*b).scalar());
                        Value::Scalar(match op {
                            Binary::Add => x + y,
                            Binary::Sub => x - y,
                            Binary::Lt => (x < y) as usize,
                            Binary::Le => (x <= y) as usize,
                            Binary::Gt => (x > y) as usize,
                            Binary::Ge => (x >= y) as usize,
                            Binary::Eq => (x == y) as usize,
                            Binary::Ne => (x != y) as usize,
                        })
                    }
                    Op::Call(target, args, _) => {
                        let (parent, call, state) = match target {
                            Target::Function(call) => (&scope, call, &[][..]),
                            Target::Operation { provider, slot, .. } => {
                                match scope.method(*provider, *slot) {
                                    Ok(method) => method,
                                    Err(index) => {
                                        let result = io.request(
                                            self.services[index],
                                            scope.slot(args[0]),
                                            stack,
                                        );
                                        stack[scope.slot(instr.dest)] = Value::Result(result);
                                        continue;
                                    }
                                }
                            }
                        };
                        let bindings = state
                            .iter()
                            .map(|&id| parent.slot(id))
                            .chain(args.iter().map(|&id| scope.slot(id)))
                            .collect::<Vec<_>>();
                        let child = Scope {
                            base: stack.len(),
                            bindings,
                            parent: Some(parent),
                            providers: &call.providers,
                            body: &self.bodies[call.function],
                        };
                        self.execute(call.function, child, stack, allocators, io)?
                    }
                    Op::Failure(kind) => Value::Result(Err(*kind)),
                    Op::Ok(value) if body.locals[instr.dest].0.nested_result() => {
                        Value::NestedSuccess(get(*value).result())
                    }
                    Op::Ok(value) if matches!(body.locals[*value].0, Ty::Buffer(_)) => {
                        Value::OwnedSuccess(std::mem::take(stack[scope.slot(*value)].buffer()))
                    }
                    Op::Ok(value) => Value::Result(Ok(get(*value).scalar())),
                    Op::Write(line) => {
                        Value::Result(io.request(HostService::Output, scope.slot(*line), stack))
                    }
                };
                stack[scope.slot(instr.dest)] = value;
            }
            let get = |id: LocalId| &stack[scope.slot(id)];
            block = match code.exit {
                Exit::Diverge => unreachable!("a Never call cannot return"),
                Exit::Return(value) => {
                    if let Some(id) = value
                        && body.locals[id].0.holds_buffer()
                    {
                        break 'run stack[scope.slot(id)].take_owned();
                    }
                    break 'run value.map_or(Value::Scalar(0), |id| get(id).copy());
                }
                Exit::Jump(target) => target,
                Exit::Branch { test, yes, no } => {
                    if get(test).scalar() != 0 {
                        yes
                    } else {
                        no
                    }
                }
                Exit::Propagate {
                    result,
                    dest,
                    success,
                    failure,
                } => match get(result).result() {
                    Ok(n) => {
                        stack[scope.slot(dest)] = if body.locals[result].0.buffer_result() {
                            let Value::OwnedSuccess(owner) = stack[scope.slot(result)].take_owned()
                            else {
                                unreachable!("checked successful buffer")
                            };
                            Value::Buffer(owner)
                        } else if let Value::NestedSuccess(inner) = get(result) {
                            Value::Result(*inner)
                        } else {
                            Value::Scalar(n)
                        };
                        success
                    }
                    Err(_) => failure,
                },
            };
        };
        stack.truncate(scope.base);
        Ok(result)
    }
}

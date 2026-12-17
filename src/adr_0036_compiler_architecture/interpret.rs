pub(crate) mod replay;
use super::Program;
use crate::adr_0029_scoped_io::append::{self, Append, Directory, File, denied};
use crate::adr_0047_abort::Aborted;
use crate::{
    allocation::{Allocator, Buffer, Fixed, Sequence},
    data::*,
    effects::{Call, Grants, HostOutput, HostService, Provider},
    stream::Failure,
};
use std::io;

// The first field of a pair is either the completed value or the work error.
#[derive(Clone, Copy, Debug)]
enum Fault {
    Plain(Failure),
    RaisedInfo(u8),
    Fields(Errors, usize, Result<Payload, Cause>, Option<Cause>),
    WrappedPair(Errors, usize, Errors, usize, Payload, Cause),
    Cleanup(Errors, usize, Cause),
}

#[derive(Clone, Copy, Debug)]
enum Cause {
    Plain(Failure),
    Scalar(Errors, usize, Payload),
}

impl Cause {
    fn load(self) -> Fault {
        match self {
            Self::Plain(e) => Fault::Plain(e),
            Self::Scalar(member, index, value) => Fault::Fields(member, index, Ok(value), None),
        }
    }
}

impl Fault {
    fn cause(self) -> Cause {
        match self {
            Self::Plain(_) | Self::RaisedInfo(_) => Cause::Plain(self.outer()),
            Self::Fields(member, index, first, None) => {
                Cause::Scalar(member, index, Payload::nested(first))
            }
            _ => unreachable!("checked error cause"),
        }
    }

    fn outer(self) -> Failure {
        match self {
            Self::Plain(error) => error,
            Self::RaisedInfo(code) => Failure::Panic(code),
            Self::Cleanup(member, index, _)
            | Self::Fields(member, index, ..)
            | Self::WrappedPair(member, index, ..) => Failure::Variant(member, index),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Payload {
    Scalar(usize),
    Union(Scalar, usize),
}

impl Payload {
    // The projected type supplies a fieldless enum's declaration.
    fn nested(first: Result<Self, Cause>) -> Self {
        match first {
            Ok(value) => value,
            Err(Cause::Plain(Failure::Variant(_, ordinal))) => Self::Scalar(ordinal),
            _ => unreachable!("checked nested payload"),
        }
    }

    fn save(value: &Value<'_>) -> Self {
        match value {
            Value::Union(member, n) => Self::Union(*member, *n),
            _ => Self::Scalar(value.scalar()),
        }
    }

    fn load<'a>(self) -> Value<'a> {
        match self {
            Self::Union(member, n) => Value::Union(member, n),
            Self::Scalar(n) => Value::Scalar(n),
        }
    }
}

type SavedResult = Result<Payload, Fault>;

pub(crate) struct RecordValue<'a>(Box<[Value<'a>]>);

enum Block<'a> {
    Bytes(Buffer),
    Records(Sequence<'a>),
}

impl Default for Block<'_> {
    fn default() -> Self {
        Self::Bytes(Buffer::default())
    }
}

impl Block<'_> {
    fn free(self, allocator: &mut dyn Allocator) {
        match self {
            Self::Bytes(bytes) => bytes.free(allocator),
            Self::Records(records) => records.free(allocator),
        }
    }
}

// Booleans and bytes use the same scalar slots as offsets. The checker
// establishes their types before the interpreter sees a program.
enum Value<'a> {
    NoView,
    Scalar(usize),
    Union(Scalar, usize),
    Bytes(&'a [u8]),
    Parts(usize, &'a [LocalId]),
    Arguments(&'a [&'a [u8]]),
    Array(Box<[u8]>),
    SlicePair([(usize, usize, usize); 2]),
    Record(Box<[Value<'a>]>),
    RecordVariant(Errors, usize, Box<[Value<'a>]>),
    RecordVariantSuccess(Errors, usize, Box<[Value<'a>]>),
    Receiver(usize),
    FieldAddress(usize, usize),
    Fields(usize, &'a [usize]),
    ResultPair([SavedResult; 2]),
    Buffer(Block<'a>),
    OwnedSuccess(Block<'a>),
    OwnedFailure(Block<'a>, Fault, Option<Box<[Value<'a>]>>),
    RecordFailure(Box<[Value<'a>]>, Fault),
    FileFailure(&'a dyn File, Fault),
    Arena(Fixed),
    LocalAllocator(usize),
    Allocator(usize),
    AppendFile(&'a Append<'a>),
    Capability(Option<&'a crate::adr_0035_library_policies::capabilities::Request<'a>>),
    Directory(Option<&'a dyn Directory>),
    File(&'a dyn File),
    FieldView {
        slot: usize,
        field: usize,
        start: usize,
        end: usize,
    },
    Slice {
        array: usize,
        start: usize,
        end: usize,
    },
    Result(Result<usize, Fault>),
    NestedSuccess(SavedResult),
}
impl<'v> Value<'v> {
    fn subview(&self, slot: usize, start: usize, end: usize) -> Self {
        // A returned view may outlive local aliases in this frame.
        // Store its range relative to the original owner.
        match *self {
            Value::Bytes(bytes) => Value::Bytes(&bytes[start..end]),
            Value::FieldView {
                slot,
                field,
                start: base,
                ..
            } => Value::FieldView {
                slot,
                field,
                start: base + start,
                end: base + end,
            },
            Value::Slice {
                array, start: base, ..
            } => Value::Slice {
                array,
                start: base + start,
                end: base + end,
            },
            Value::Array(_) => Value::Slice {
                array: slot,
                start,
                end,
            },
            _ => unreachable!("checked byte slice"),
        }
    }

    fn copy(&self) -> Self {
        match *self {
            Self::NoView => Self::NoView,
            Self::Union(s, n) => Self::Union(s, n),
            Self::Scalar(n) => Self::Scalar(n),
            Self::SlicePair(parts) => Self::SlicePair(parts),
            Self::Receiver(slot) => Self::Receiver(slot),
            Self::FieldAddress(slot, i) => Self::FieldAddress(slot, i),
            Self::Fields(slot, indices) => Self::Fields(slot, indices),
            Self::Record(ref fields) => Self::Record(fields.iter().map(Self::copy).collect()),
            Self::RecordVariant(member, index, ref fields) => {
                Self::RecordVariant(member, index, fields.iter().map(Self::copy).collect())
            }
            Self::RecordVariantSuccess(member, index, ref fields) => {
                Self::RecordVariantSuccess(member, index, fields.iter().map(Self::copy).collect())
            }
            Self::ResultPair(parts) => Self::ResultPair(parts),
            Self::Bytes(b) => Self::Bytes(b),
            Self::Parts(base, parts) => Self::Parts(base, parts),
            Self::Arguments(a) => Self::Arguments(a),
            Self::FieldView {
                slot,
                field,
                start,
                end,
            } => Self::FieldView {
                slot,
                field,
                start,
                end,
            },
            Self::Slice { array, start, end } => Self::Slice { array, start, end },
            Self::Result(r) => Self::Result(r),
            Self::NestedSuccess(r) => Self::NestedSuccess(r),
            Self::Array(_)
            | Self::Arena(_)
            | Self::LocalAllocator(_)
            | Self::AppendFile(_)
            | Self::Capability(_)
            | Self::Directory(_)
            | Self::File(_)
            | Self::Allocator(_)
            | Self::Buffer(_)
            | Self::OwnedSuccess(_)
            | Self::FileFailure(..)
            | Self::RecordFailure(..)
            | Self::OwnedFailure(..) => {
                unreachable!("checked noncopyable resource")
            }
        }
    }

    fn arena(&self) -> &Fixed {
        let Self::Arena(pool) = self else {
            unreachable!("checked arena")
        };
        pool
    }

    fn with_allocator<T>(
        &self,
        stack: &[Value<'_>],
        host: &mut [&mut dyn Allocator],
        use_allocator: impl FnOnce(&mut dyn Allocator) -> T,
    ) -> T {
        match self {
            Self::Allocator(id) => use_allocator(host[*id]),
            Self::LocalAllocator(slot) => use_allocator(&mut stack[*slot].arena()),
            _ => unreachable!("checked allocator"),
        }
    }

    fn scalar(&self) -> usize {
        let Self::Scalar(x) = self else {
            unreachable!("checked scalar")
        };
        *x
    }

    fn block(&self) -> &Block<'v> {
        let (Self::Buffer(block) | Self::OwnedSuccess(block) | Self::OwnedFailure(block, ..)) =
            self
        else {
            unreachable!("checked buffer")
        };
        block
    }

    fn block_mut(&mut self) -> &mut Block<'v> {
        let (Self::Buffer(buf) | Self::OwnedSuccess(buf) | Self::OwnedFailure(buf, ..)) = self
        else {
            unreachable!("checked buffer")
        };
        buf
    }

    fn len(&self) -> usize {
        match self {
            Self::Parts(_, parts) => parts.len(),
            Self::Arguments(argv) => argv.len(),
            Self::Slice { start, end, .. } | Self::FieldView { start, end, .. } => end - start,
            Self::Bytes(x) => x.len(),
            Self::Array(x) => x.len(),
            _ => match self.block() {
                Block::Bytes(buf) => buf.bytes().len(),
                Block::Records(seq) => seq.items().len(),
            },
        }
    }

    fn view<'a>(&self, stack: &'a [Self]) -> (&'a Self, std::ops::Range<usize>) {
        match *self {
            Self::FieldView {
                slot,
                field,
                start,
                end,
            } => {
                let (Self::Record(fields) | Self::RecordFailure(fields, _)) = &stack[slot] else {
                    unreachable!("checked storage field")
                };
                (&fields[field], start..end)
            }
            Self::Slice { array, start, end } => (&stack[array], start..end),
            _ => unreachable!("checked storage view"),
        }
    }

    fn bytes<'a>(&'a self, stack: &'a [Self]) -> &'a [u8] {
        match self {
            Self::Bytes(x) => x,
            Self::Array(x) => x,
            Self::FieldView { .. } | Self::Slice { .. } => {
                let (owner, range) = self.view(stack);
                &owner.bytes(stack)[range]
            }
            _ => match self.block() {
                Block::Bytes(buf) => buf.bytes(),
                Block::Records(_) => unreachable!("checked bytes"),
            },
        }
    }

    fn take_owned(&mut self) -> Self {
        std::mem::replace(self, Self::Scalar(0))
    }

    fn take_record(&mut self) -> RecordValue<'v> {
        let Self::Record(fields) = self.take_owned() else {
            unreachable!("checked sequence element")
        };
        RecordValue(fields)
    }

    fn plain(result: Result<usize, Failure>) -> Self {
        Self::Result(result.map_err(Fault::Plain))
    }

    fn save_result(&self) -> SavedResult {
        match self {
            Self::Union(..) => Ok(Payload::save(self)),
            _ => self.result().map(Payload::Scalar),
        }
    }

    fn load_result(result: SavedResult) -> Self {
        match result {
            Ok(Payload::Scalar(n)) => Self::Result(Ok(n)),
            Ok(Payload::Union(member, n)) => Self::Union(member, n),
            Err(error) => Self::Result(Err(error)),
        }
    }

    fn nested_success(&self) -> Option<Self> {
        match self {
            Self::NestedSuccess(inner) => Some(Self::load_result(*inner)),
            Self::RecordVariantSuccess(member, index, fields) => Some(Self::RecordVariant(
                *member,
                *index,
                fields.iter().map(Self::copy).collect(),
            )),
            _ => None,
        }
    }

    fn result(&self) -> Result<usize, Fault> {
        // A successful view, union or owner uses its ordinary representation.
        if matches!(
            self,
            Self::Bytes(_)
                | Self::Union(..)
                | Self::Slice { .. }
                | Self::FieldView { .. }
                | Self::OwnedSuccess(_)
                | Self::Record(_)
                | Self::File(_)
                | Self::NestedSuccess(_)
                | Self::RecordVariantSuccess(..)
        ) {
            return Ok(0);
        }
        if let Self::RecordVariant(member, index, _) = self {
            return Err(Fault::Plain(Failure::Variant(*member, *index)));
        }
        if let Self::OwnedFailure(_, error, _)
        | Self::RecordFailure(_, error)
        | Self::FileFailure(_, error) = self
        {
            return Err(*error);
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

fn field_slot(stack: &[Value<'_>], mut slot: usize, mut field: usize) -> (usize, usize) {
    loop {
        match &stack[slot] {
            Value::Receiver(parent) => slot = *parent,
            Value::Fields(parent, indices) => {
                field = indices[field];
                slot = *parent;
            }
            Value::Record(_)
            | Value::RecordVariant(..)
            | Value::RecordFailure(..)
            | Value::FieldAddress(..) => {
                return (slot, field);
            }
            _ => unreachable!("checked struct"),
        }
    }
}

fn field_at<'a, 'v>(stack: &'a mut [Value<'v>], slot: usize, field: usize) -> &'a mut Value<'v> {
    let (slot, field) = field_slot(stack, slot, field);
    let record = match stack[slot] {
        Value::FieldAddress(parent, index) => field_at(stack, parent, index),
        _ => &mut stack[slot],
    };
    let (Value::Record(fields)
    | Value::RecordVariant(_, _, fields)
    | Value::RecordFailure(fields, _)) = record
    else {
        unreachable!("checked struct")
    };
    &mut fields[field]
}

fn field_view<'a>(stack: &[Value<'a>], slot: usize, field: usize) -> Value<'a> {
    let (slot, field) = field_slot(stack, slot, field);
    let (Value::Record(fields) | Value::RecordFailure(fields, _)) = &stack[slot] else {
        unreachable!("checked storage field")
    };
    Value::FieldView {
        slot,
        field,
        start: 0,
        end: fields[field].len(),
    }
}

fn storage_at<'a, 'v>(
    stack: &'a mut [Value<'v>],
    slot: usize,
    field: Option<usize>,
) -> &'a mut Block<'v> {
    let (slot, field) = match (field, &stack[slot]) {
        (Some(i), _) => field_slot(stack, slot, i),
        (None, Value::FieldAddress(owner, index)) => (*owner, *index),
        (None, _) => return stack[slot].block_mut(),
    };
    let (Value::Record(fields) | Value::RecordFailure(fields, _)) = &mut stack[slot] else {
        unreachable!("checked storage field")
    };
    fields[field].block_mut()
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

impl HostService {
    fn request(
        self,
        args: &[LocalId],
        scope: &Scope,
        stack: &[Value<'_>],
    ) -> Result<usize, Failure> {
        match self {
            HostService::Native => unreachable!("native services select the native runner"),
            HostService::Request(error) => {
                let Value::Capability(send) = stack[scope.slot(args[0])] else {
                    unreachable!("checked capability")
                };
                let bytes = |i| stack[scope.slot(args[i])].bytes(stack);
                if send.is_some_and(|call| call(bytes(1), bytes(2)).is_ok()) {
                    Ok(0)
                } else {
                    Err(Failure::Variant(error, 0))
                }
            }
        }
    }
}

#[cfg(test)]
pub struct Reporter<'p> {
    program: &'p Program,
    entry: usize,
}

#[cfg(test)]
impl Reporter<'_> {
    pub fn report(
        &self,
        first: &[u8],
        second: &[u8],
        output: &mut dyn HostOutput,
    ) -> Result<bool, io::ErrorKind> {
        self.program
            .execute(
                self.entry,
                Scope {
                    parent: None,
                    base: 0,
                    bindings: vec![],
                    providers: &[],
                    body: &self.program.bodies[self.entry],
                },
                &mut vec![Value::Bytes(first), Value::Bytes(second)],
                &mut [],
                &mut Io {
                    input: &mut io::empty(),
                    output,
                    diagnostics: &mut io::sink(),
                },
            )
            .unwrap()
            .result()
            .map(|n| n != 0)
            .map_err(|error| match error.outer() {
                Failure::Write(kind) => kind,
                Failure::WriteClosed => io::Error::from(rustix::io::Errno::BADF).kind(),
                Failure::WriteBinding => io::ErrorKind::InvalidData,
                Failure::WriteCancelled => io::Error::from(rustix::io::Errno::CANCELED).kind(),
                _ => unreachable!("checked WriteError result"),
            })
    }
}

#[derive(Default)]
struct Work<'a> {
    tcp: Option<replay::Tcp<'a>>,
    steps: usize,
    depth: usize,
    exhausted: bool,
}

impl Work<'_> {
    fn charge(&mut self, n: usize) -> Result<(), Aborted> {
        if n > self.steps || self.depth == 0 {
            self.exhausted = true;
            return Err(Aborted);
        }
        self.steps -= n;
        Ok(())
    }
}

impl Program {
    fn sync_failure(&self, error: io::Error, failed: Failure, site: &Span) -> Failure {
        if !self.aliases.visibility.modular {
            return failed;
        }
        use io::ErrorKind::*;
        use rustix::io::Errno;
        let cause = match error.kind() {
            StorageFull => "NoSpace",
            QuotaExceeded => "Quota",
            PermissionDenied => "Denied",
            Interrupted => "Interrupted",
            Unsupported | InvalidInput => "Unsupported",
            _ if error.raw_os_error() == Some(Errno::NOTSUP.raw_os_error()) => "Unsupported",
            _ if error.raw_os_error() == Some(Errno::BADF.raw_os_error()) => "BindingError",
            _ => "Io",
        };
        let (family, index) = self
            .aliases
            .variant("SyncError", cause, site)
            .expect("std::fs::SyncError");
        Failure::Variant(family, index)
    }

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
        self.command_with_grants(
            argv,
            input,
            output,
            diagnostics,
            allocator,
            Grants::default(),
        )
    }

    pub fn command_with_grants(
        &self,
        argv: &[&[u8]],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
        diagnostics: &mut dyn HostOutput,
        allocator: &mut dyn Allocator,
        grants: Grants<'_>,
    ) -> Option<Result<u8, Aborted>> {
        let entry = self.command?;
        let mut stack = Vec::new();
        let mut requests = grants.requests.iter().copied();
        let mut writers = grants.writers.iter().copied();
        let mut directories = grants.directories.iter().copied();
        for (_, ty) in &self.signatures[entry].params {
            stack.push(match ty {
                Ty::Arguments => Value::Arguments(argv),
                Ty::Allocator(_) => Value::Allocator(0),
                Ty::Capability(..) => Value::Capability(requests.next()),
                Ty::AppendDir(_) => Value::Directory(directories.next()),
                Ty::AppendFile(_) => Value::AppendFile(writers.next().unwrap_or(&denied)),
                _ => unreachable!("checked command parameter"),
            });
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
        Some(result.map(|v| u8::try_from(v.scalar()).unwrap_or(2)))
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
        let entry = self.signatures.iter().position(|f| f.name == "run")?;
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
            .unwrap()
            .result()
            .map(|n| n != 0)
            .map_err(Fault::outer),
        )
    }

    #[cfg(test)]
    pub fn reporter(&self, name: &str) -> Reporter<'_> {
        let entry = self.signatures.iter().position(|f| f.name == name).unwrap();
        Reporter {
            program: self,
            entry,
        }
    }

    fn execute<'a>(
        &'a self,
        index: usize,
        scope: Scope<'_>,
        stack: &mut Vec<Value<'a>>,
        allocators: &mut [&mut dyn Allocator],
        io: &mut Io<'_>,
    ) -> Result<Value<'a>, Aborted> {
        self.interpret::<false, false>(index, scope, stack, allocators, io, &mut Work::default())
            .map(|(value, _)| value)
    }

    fn interpret<'scope, 'a: 'scope, const BOUNDED: bool, const REPLAY: bool>(
        &'a self,
        index: usize,
        mut scope: Scope<'scope>,
        stack: &mut Vec<Value<'a>>,
        allocators: &mut [&mut dyn Allocator],
        io: &mut Io<'_>,
        work: &mut Work<'_>,
    ) -> Result<(Value<'a>, BlockId), Aborted> {
        let mut body = &self.bodies[index];
        if BOUNDED || REPLAY {
            work.charge(body.locals.len())?;
            work.depth -= 1;
        }
        stack.resize_with(scope.base + body.locals.len(), || Value::Scalar(0));
        // A tail call can replace scalar parameters. They belong to this
        // frame, even when two arguments came from one slot in the caller.
        for (i, slot) in scope
            .bindings
            .iter_mut()
            .enumerate()
            .skip(self.signatures[index].captures.len())
        {
            // Text part arrays refer to frame-relative text slots.
            if matches!(stack[*slot], Value::Scalar(_))
                || self.signatures[index].params[i - self.signatures[index].captures.len()].1
                    == Ty::Text
            {
                let value = stack[*slot].copy();
                *slot = scope.base + i;
                stack[*slot] = value;
            }
        }
        let mut block = body.entry;
        let result = 'run: loop {
            let code = &body.blocks[block];
            if BOUNDED || REPLAY {
                work.charge(1 + code.instructions.len())?;
            }
            for instr in &code.instructions {
                // A type argument might not satisfy the input contract.
                // Bound the work and check arithmetic and indexing here.
                if BOUNDED
                    && !matches!(
                        instr.op,
                        Op::Constant(_)
                            | Op::Bytes(_)
                            | Op::Len(_)
                            | Op::MatchesPath(..)
                            | Op::Index(..)
                            | Op::Slice(..)
                            | Op::Copy(_)
                            | Op::Record(_)
                            | Op::Field(..)
                            | Op::LendFields(..)
                            | Op::Not(_)
                            | Op::Binary(..)
                            | Op::FloatBinary(..)
                            | Op::Bits(..)
                            | Op::Convert(..)
                            | Op::WrappingAdd(..)
                            | Op::Call(Target::Function(_) | Target::Tail(_), ..)
                    )
                {
                    return Err(Aborted);
                }
                let get = |id: LocalId| &stack[scope.slot(id)];
                let value = match &instr.op {
                    Op::Comptime(..) => unreachable!("comptime calls folded before execution"),
                    Op::Rust(..)
                    | Op::FixedArena(_)
                    | Op::OpenFile { .. }
                    | Op::Read(_)
                    | Op::Write(..)
                        if REPLAY =>
                    {
                        return Err(Aborted);
                    }
                    Op::Rust(..) => unreachable!("Rust imports require native execution"),
                    Op::Abort => return Err(Aborted),
                    Op::Bytes(bytes) => Value::Bytes(bytes),
                    Op::Record(values) => Value::Record(
                        values
                            .iter()
                            .map(|&id| {
                                let value = &mut stack[scope.slot(id)];
                                if matches!(
                                    body.locals[id].0,
                                    Ty::Buffer(_) | Ty::Record(_) | Ty::OwnedFile(_)
                                ) {
                                    value.take_owned()
                                } else {
                                    value.copy()
                                }
                            })
                            .collect(),
                    ),
                    Op::Field(src, index)
                        if matches!(
                            body.locals[instr.dest].0,
                            Ty::Buffer(_) | Ty::Record(_) | Ty::OwnedFile(_)
                        ) =>
                    {
                        let Value::Record(fields) = &mut stack[scope.slot(*src)] else {
                            unreachable!("checked struct split")
                        };
                        fields[*index].take_owned()
                    }
                    Op::LendFields(src, indices) => Value::Fields(scope.slot(*src), indices),
                    Op::FieldView(src, index) => field_view(stack, scope.slot(*src), *index),
                    Op::Field(src, index) => field_at(stack, scope.slot(*src), *index).copy(),
                    Op::StoreField(src, index, rhs) => {
                        let value = get(*rhs).copy();
                        *field_at(stack, scope.slot(*src), *index) = value;
                        Value::Scalar(0)
                    }
                    Op::Constant(n) => Value::Scalar(*n),
                    Op::Copy(x)
                        if matches!(
                            body.locals[instr.dest].0,
                            Ty::Receiver(..) | Ty::SelfRef(..)
                        ) && matches!(body.locals[*x].0, Ty::Record(_)) =>
                    {
                        Value::Receiver(scope.slot(*x))
                    }
                    Op::Copy(x) if matches!(body.locals[*x].0, Ty::Record(r) if r.has_storage()) => {
                        stack[scope.slot(*x)].take_owned()
                    }
                    Op::Take(x) if matches!(body.locals[*x].0, Ty::Record(_)) => {
                        stack[scope.slot(*x)].take_owned()
                    }
                    Op::Copy(x) | Op::Take(x)
                        if (body.locals[*x].0.owns_file()
                            || matches!(
                                body.locals[*x].0,
                                Ty::RecoveryPair(..) | Ty::Result(..)
                            ) && body.locals[*x].0.holds_buffer())
                            && !matches!(body.locals[instr.dest].0, Ty::BorrowedError(_)) =>
                    {
                        stack[scope.slot(*x)].take_owned()
                    }
                    Op::Copy(x) | Op::Take(x) => get(*x).copy(),
                    Op::Inject(id, member) => Value::Union(*member, get(*id).scalar()),
                    Op::IsMember(id, member) => Value::Scalar(usize::from(
                        matches!(get(*id), Value::Union(s, _) if member.contains(*s)),
                    )),
                    Op::Payload(id) if matches!(body.locals[instr.dest].0, Ty::Union(_)) => {
                        get(*id).copy()
                    }
                    Op::Payload(id) if let Value::Union(_, n) = get(*id) => Value::Scalar(*n),
                    Op::IsCase(id, case) => {
                        let value = get(*id);
                        let tag = match value {
                            Value::Union(s, _) => Some(*s),
                            _ => None,
                        };
                        Value::Scalar(
                            case.matches(value.result().map_err(Fault::outer), tag) as usize
                        )
                    }
                    Op::Payload(id) if let Some(inner) = get(*id).nested_success() => inner,
                    Op::Payload(id) | Op::UnwrapError(id, 0)
                        if matches!(body.locals[instr.dest].0, Ty::SelfRef(..)) =>
                    {
                        Value::Receiver(scope.slot(*id))
                    }
                    Op::Payload(id)
                        if body.locals[*id].0.record_result()
                            || body.locals[*id].0.file_result() =>
                    {
                        stack[scope.slot(*id)].take_owned()
                    }
                    Op::Payload(id) if body.locals[*id].0.buffer_result() => {
                        let Value::OwnedSuccess(owner) = stack[scope.slot(*id)].take_owned() else {
                            unreachable!("checked successful buffer")
                        };
                        Value::Buffer(owner)
                    }
                    Op::NoView if body.locals[instr.dest].0 == Ty::Optional(OptionItem::U8) => {
                        Value::Scalar(OptionItem::NO_BYTE)
                    }
                    Op::IsSome(id) if body.locals[*id].0 == Ty::Optional(OptionItem::U8) => {
                        Value::Scalar(usize::from(get(*id).scalar() != OptionItem::NO_BYTE))
                    }
                    Op::NoView => Value::NoView,
                    Op::IsSome(id) => {
                        Value::Scalar(usize::from(!matches!(get(*id), Value::NoView)))
                    }
                    Op::Payload(id) if matches!(body.locals[*id].0, Ty::Optional(_)) => {
                        get(*id).copy()
                    }
                    Op::SliceText(text, a, b) => {
                        let source = get(*text);
                        let start = get(*a).scalar();
                        let end = get(*b).scalar();
                        if crate::adr_0025_bytes_and_text::range(source.bytes(stack), start, end) {
                            source.subview(scope.slot(*text), start, end)
                        } else {
                            Value::NoView
                        }
                    }
                    Op::MatchesPath(rule, path) => {
                        let (rule, path) = (get(*rule).bytes(stack), get(*path).bytes(stack));
                        if BOUNDED || REPLAY {
                            work.charge(rule.len() + path.len())?;
                        }
                        Value::Scalar(usize::from(append::matches(rule, path)))
                    }
                    Op::FindText(text, pattern) => {
                        let source = get(*text);
                        let needle = get(*pattern).bytes(stack);
                        let offset = if needle.is_empty() {
                            Some(0)
                        } else {
                            source
                                .bytes(stack)
                                .windows(needle.len())
                                .position(|piece| piece == needle)
                        };
                        offset.map_or(Value::NoView, |start| {
                            source.subview(scope.slot(*text), start, start + needle.len())
                        })
                    }
                    Op::Utf8(id) => match std::str::from_utf8(get(*id).bytes(stack)) {
                        Ok(_) => get(*id).copy(),
                        Err(error) => Value::plain(Err(Failure::Utf8 {
                            offset: error.valid_up_to(),
                            incomplete: error.error_len().is_none(),
                        })),
                    },
                    Op::Utf8Offset(id) | Op::Utf8Incomplete(id) => {
                        let Err(Failure::Utf8 { offset, incomplete }) =
                            get(*id).result().map_err(Fault::outer)
                        else {
                            unreachable!("checked Utf8Error")
                        };
                        Value::Scalar(if matches!(instr.op, Op::Utf8Offset(_)) {
                            offset
                        } else {
                            usize::from(incomplete)
                        })
                    }
                    Op::Payload(id) if body.locals[*id].0.text_result() => get(*id).copy(),
                    Op::IsInfoExit(id, kind) => {
                        let found = matches!(
                            (get(*id).result(), kind),
                            (Err(Fault::Plain(Failure::Panic(_))), InfoExit::Panic)
                                | (Err(Fault::RaisedInfo(_)), InfoExit::Raise)
                        );
                        Value::Scalar(usize::from(found))
                    }
                    Op::SetInfoExit(id, kind) => {
                        let Failure::Panic(code) = get(*id).result().unwrap_err().outer() else {
                            unreachable!("checked PanicInfo")
                        };
                        Value::Result(Err(match kind {
                            InfoExit::Panic => Fault::Plain(Failure::Panic(code)),
                            InfoExit::Raise => Fault::RaisedInfo(code),
                        }))
                    }
                    Op::PanicCode(id) => {
                        let Err(Failure::Panic(code)) = get(*id).result().map_err(Fault::outer)
                        else {
                            unreachable!("checked PanicInfo")
                        };
                        Value::Scalar(usize::from(code))
                    }
                    Op::ReadSuccess(id) | Op::Payload(id) => {
                        Value::Scalar(get(*id).result().expect("checked success arm"))
                    }
                    Op::SliceLiteral(parts) => Value::Parts(scope.base, parts),
                    Op::Concat(id, alloc) => {
                        let Value::Parts(base, parts) = *get(*id) else {
                            unreachable!("checked text parts")
                        };
                        let pieces = parts
                            .iter()
                            .map(|id| stack[base + id.into_raw().into_u32() as usize].bytes(stack));
                        match get(*alloc)
                            .with_allocator(stack, allocators, |a| Buffer::concat(pieces, a))
                        {
                            Ok(buffer) => Value::OwnedSuccess(Block::Bytes(buffer)),
                            Err(e) => Value::plain(Err(e)),
                        }
                    }
                    Op::FixedArena(size) => Value::Arena(Fixed::new(*size)),
                    Op::OpenArena(pool) => Value::LocalAllocator(scope.slot(*pool)),
                    Op::Reset(pool) => {
                        get(*pool).arena().reset();
                        Value::Scalar(0)
                    }
                    Op::EmptyBuffer => {
                        let storage = body.locals[instr.dest].0.storage().unwrap();
                        Value::Buffer(match storage.view {
                            View::Records(element) => {
                                let layout = crate::adr_0039_native_backend::record_layout(
                                    &self.aliases,
                                    element.record(),
                                )
                                .ok_or(Aborted)?;
                                Block::Records(Sequence::new(layout.size()))
                            }
                            View::Bytes | View::Text => Block::default(),
                        })
                    }
                    Op::MoveBuffer(id) => {
                        Value::Buffer(std::mem::take(stack[scope.slot(*id)].block_mut()))
                    }
                    Op::BufferView(id) => match *get(*id) {
                        Value::FieldAddress(slot, index) => field_view(stack, slot, index),
                        _ => Value::Slice {
                            array: scope.slot(*id),
                            start: 0,
                            end: get(*id).len(),
                        },
                    },
                    Op::Swap([a, b]) => {
                        let mut saved =
                            std::mem::take(storage_at(stack, scope.slot(a.local), a.field));
                        std::mem::swap(&mut saved, storage_at(stack, scope.slot(b.local), b.field));
                        *storage_at(stack, scope.slot(a.local), a.field) = saved;
                        Value::Scalar(0)
                    }
                    Op::Clear(p) => {
                        let Block::Bytes(bytes) = storage_at(stack, scope.slot(p.local), p.field)
                        else {
                            unreachable!("checked byte buffer")
                        };
                        bytes.clear();
                        Value::Scalar(0)
                    }
                    Op::Free { buffer, allocator } => {
                        let block = std::mem::take(stack[scope.slot(*buffer)].block_mut());
                        stack[scope.slot(*allocator)]
                            .with_allocator(stack, allocators, |a| block.free(a));
                        Value::Scalar(0)
                    }
                    Op::Append {
                        buffer,
                        bytes,
                        allocator,
                    } => {
                        let slot = scope.slot(buffer.local);
                        let mut dest = std::mem::take(storage_at(stack, slot, buffer.field));
                        let result = match &mut dest {
                            Block::Records(seq) => {
                                let item = stack[scope.slot(*bytes)].take_record();
                                let id = allocator.expect("record growth requires an allocator");
                                stack[scope.slot(id)]
                                    .with_allocator(stack, allocators, |a| seq.append(item, a))
                            }
                            Block::Bytes(buf) => {
                                let source = stack[scope.slot(*bytes)].bytes(stack);
                                match allocator {
                                    Some(id) => stack[scope.slot(*id)].with_allocator(
                                        stack,
                                        allocators,
                                        |a| buf.append(source, Some(a)),
                                    ),
                                    None => buf.append(source, None),
                                }
                            }
                        };
                        *storage_at(stack, slot, buffer.field) = dest;
                        Value::plain(result.map(|()| 0))
                    }
                    Op::CheckDecrease(_)
                    | Op::CheckProgress(_)
                    | Op::CheckPredicate(..)
                    | Op::CheckEscape(..)
                    | Op::CheckCallbackExit(_)
                    | Op::ReserveRelease(_)
                    | Op::EndGrant(_)
                    | Op::EndAllocator(_)
                    | Op::CheckLive(_)
                    | Op::BorrowPlace(_)
                    | Op::ForgetField(..)
                    | Op::ForgetCounter
                    | Op::BoundLiteral(_)
                    | Op::BoundLength
                    | Op::BoundCall(..)
                    | Op::SnapshotLimit(_)
                    | Op::AssumeLimit(..)
                    | Op::CheckLimit(..)
                    | Op::CheckRead(..) => unreachable!("proof instructions erased"),
                    Op::Read(into) => Value::plain(crate::stream::read(
                        io.input,
                        writable(stack, scope.slot(*into)),
                    )),
                    Op::FieldAddress(src, index) => {
                        let (slot, field) = field_slot(stack, scope.slot(*src), *index);
                        Value::FieldAddress(slot, field)
                    }
                    Op::LoadRef(id) => match *get(*id) {
                        Value::FieldAddress(slot, i) => field_at(stack, slot, i).copy(),
                        _ => Value::Scalar(get(*id).bytes(stack)[0] as usize),
                    },
                    Op::StoreRef(id, value) => {
                        if let Value::FieldAddress(slot, i) = *get(*id) {
                            let value = get(*value).copy();
                            *field_at(stack, slot, i) = value;
                        } else {
                            let byte = get(*value).scalar() as u8;
                            writable(stack, scope.slot(*id))[0] = byte;
                        }
                        Value::Scalar(0)
                    }
                    Op::Pair(parts) if matches!(body.locals[instr.dest].0, Ty::ResultPair(_)) => {
                        Value::ResultPair(parts.map(|id| get(id).save_result()))
                    }
                    Op::Pair(parts) => Value::SlicePair(parts.map(|id| {
                        let Value::Slice { array, start, end } = *get(id) else {
                            unreachable!("checked slice return")
                        };
                        (array, start, end)
                    })),
                    Op::Part(id, index) => match *get(*id) {
                        Value::SlicePair(parts) => {
                            let (array, start, end) = parts[*index];
                            Value::Slice { array, start, end }
                        }
                        Value::ResultPair(parts) => Value::load_result(parts[*index]),
                        _ => unreachable!("checked pair"),
                    },
                    Op::Slice(source, a, b) if BOUNDED => {
                        let Value::Bytes(bytes) = get(*source) else {
                            return Err(Aborted);
                        };
                        Value::Bytes(
                            bytes
                                .get(get(*a).scalar()..get(*b).scalar())
                                .ok_or(Aborted)?,
                        )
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
                        get(*source).subview(scope.slot(*source), start, end)
                    }
                    Op::Array(init, size) => {
                        if REPLAY {
                            work.charge(*size)?;
                        }
                        Value::Array(match init {
                            crate::moves::ArrayInit::Fill(byte) => {
                                vec![*byte; *size].into_boxed_slice()
                            }
                            crate::moves::ArrayInit::Copy(src) => get(*src).bytes(stack).into(),
                        })
                    }
                    Op::Store(owner, index, value)
                        if matches!(body.locals[*value].0, Ty::Record(_)) =>
                    {
                        let i = get(*index).scalar();
                        let item = stack[scope.slot(*value)].take_record();
                        let Block::Records(seq) = storage_at(stack, scope.slot(*owner), None)
                        else {
                            unreachable!("checked sequence")
                        };
                        seq.replace(i, item);
                        Value::Scalar(0)
                    }
                    Op::Store(array, index, value) => {
                        let i = get(*index).scalar();
                        let byte = get(*value).scalar() as u8;
                        writable(stack, scope.slot(*array))[i] = byte;
                        Value::Scalar(0)
                    }
                    Op::Len(x) => Value::Scalar(get(*x).len()),
                    Op::CheckedAdd(a, b) => Value::plain(
                        get(*a)
                            .scalar()
                            .checked_add(get(*b).scalar())
                            .filter(|&n| match body.locals[*a].0 {
                                Ty::U32 => n <= u32::MAX as usize,
                                Ty::Usize => n <= crate::adr_0069_compilation_targets::maximum(),
                                _ => true,
                            })
                            .ok_or(Failure::Overflow),
                    ),
                    Op::Convert(conversion, x) => {
                        let n = get(*x).scalar();
                        Value::Scalar(if *conversion == Conversion::LowByte {
                            n & 255
                        } else {
                            n
                        })
                    }
                    Op::Bits(bits, a, b) => Value::Scalar(
                        bits.eval(body.locals[*a].0, get(*a).scalar(), get(*b).scalar())
                            .ok_or(Aborted)?,
                    ),
                    Op::WrappingAdd(a, b) => {
                        let sum = get(*a).scalar().wrapping_add(get(*b).scalar());
                        Value::Scalar(if body.locals[*a].0 == Ty::U32 {
                            sum & u32::MAX as usize
                        } else if body.locals[*a].0 == Ty::Usize {
                            sum & crate::adr_0069_compilation_targets::maximum()
                        } else {
                            sum
                        })
                    }
                    Op::GetByte(bytes, i) => Value::plain(
                        get(*bytes)
                            .bytes(stack)
                            .get(get(*i).scalar())
                            .copied()
                            .map(usize::from)
                            .ok_or(Failure::BoundsError),
                    ),
                    Op::Index(bytes, i) if BOUNDED => {
                        let byte = get(*bytes)
                            .bytes(stack)
                            .get(get(*i).scalar())
                            .ok_or(Aborted)?;
                        Value::Scalar(usize::from(*byte))
                    }
                    Op::Index(bytes, i) => match get(*bytes) {
                        Value::Parts(base, parts) => {
                            let id = parts[get(*i).scalar()];
                            stack[base + id.into_raw().into_u32() as usize].copy()
                        }
                        view if matches!(body.locals[*bytes].0, Ty::RecordSlice(_)) => {
                            let (owner, range) = view.view(stack);
                            let Block::Records(seq) = owner.block() else {
                                unreachable!("checked record view")
                            };
                            let fields = &seq.items()[range][get(*i).scalar()].0;
                            Value::Record(fields.iter().map(Value::copy).collect())
                        }
                        Value::Arguments(argv) => Value::Bytes(argv[get(*i).scalar()]),
                        other => Value::Scalar(other.bytes(stack)[get(*i).scalar()] as usize),
                    },
                    Op::Not(x) => Value::Scalar((get(*x).scalar() == 0) as usize),
                    Op::FloatBinary(op, a, b) => {
                        let float = |id| f64::from_bits(get(id).scalar() as u64);
                        let (x, y) = (float(*a), float(*b));
                        Value::Scalar(match op {
                            Binary::Mul | Binary::Div | Binary::Rem => {
                                unreachable!("unsigned operation")
                            }
                            Binary::Add => (x + y).to_bits() as usize,
                            Binary::Sub => (x - y).to_bits() as usize,
                            Binary::Lt => (x < y) as usize,
                            Binary::Le => (x <= y) as usize,
                            Binary::Gt => (x > y) as usize,
                            Binary::Ge => (x >= y) as usize,
                            Binary::Eq => (x == y) as usize,
                            Binary::Ne => (x != y) as usize,
                        })
                    }
                    Op::Binary(op, a, b) => {
                        // Flip the sign bit to compare signed words in unsigned order.
                        let bias = body.locals[*a].0.sign_bit().unwrap_or(0);
                        let (x, y) = (get(*a).scalar() ^ bias, get(*b).scalar() ^ bias);
                        Value::Scalar(match op {
                            Binary::Add if BOUNDED => x.checked_add(y).ok_or(Aborted)?,
                            Binary::Sub if BOUNDED => x.checked_sub(y).ok_or(Aborted)?,
                            Binary::Add => x + y,
                            Binary::Sub => x - y,
                            Binary::Mul => x.checked_mul(y).ok_or(Aborted)?,
                            Binary::Div => x.checked_div(y).ok_or(Aborted)?,
                            Binary::Rem => x.checked_rem(y).ok_or(Aborted)?,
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
                            Target::Abstract(_) => unreachable!("checked concrete receiver"),
                            Target::Function(call) => (&scope, call, &[][..]),
                            Target::Tail(next) => {
                                // Snapshot argument permutations in spare stack slots.
                                let end = stack.len();
                                for &arg in args {
                                    stack.push(stack[scope.slot(arg)].copy());
                                }
                                for i in 0..args.len() {
                                    stack.swap(scope.base + i, end + i);
                                }
                                stack.truncate(scope.base + args.len());
                                body = &self.bodies[*next];
                                scope.body = body;
                                scope.bindings.clear();
                                if BOUNDED || REPLAY {
                                    work.charge(body.locals.len())?;
                                }
                                stack.resize_with(scope.base + body.locals.len(), || {
                                    Value::Scalar(0)
                                });
                                block = body.entry;
                                continue 'run;
                            }
                            Target::Operation { provider, slot, .. } => {
                                match scope.method(*provider, *slot) {
                                    Ok(method) => method,
                                    Err(index) => {
                                        let result = if REPLAY {
                                            // Replay compares the entire requested write even
                                            // if the provider accepts only one byte.
                                            if let Some(data) = args.last()
                                                && body.locals[*data].0 == Ty::Bytes
                                            {
                                                work.charge(get(*data).bytes(stack).len())?;
                                            }
                                            work.tcp.as_mut().unwrap().request(
                                                index,
                                                *slot,
                                                args,
                                                &scope,
                                                stack,
                                                &body.sites[instr.site],
                                            )?
                                        } else {
                                            Value::plain(
                                                self.services[index].request(args, &scope, stack),
                                            )
                                        };
                                        stack[scope.slot(instr.dest)] = result;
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
                        let (value, _) = self.interpret::<BOUNDED, REPLAY>(
                            call.function,
                            child,
                            stack,
                            allocators,
                            io,
                            work,
                        )?;
                        value
                    }
                    Op::EnumError(src, member) => {
                        Value::plain(Err(Failure::Variant(*member, get(*src).scalar())))
                    }
                    Op::ScalarError(src, c) if matches!(body.locals[*src].0, Ty::Record(_)) => {
                        let Value::Record(fields) = stack[scope.slot(*src)].take_owned() else {
                            unreachable!("checked record payload")
                        };
                        Value::RecordVariant(c.member, c.index, fields)
                    }
                    Op::ScalarError(src, c) => Value::Result(Err(Fault::Fields(
                        c.member,
                        c.index,
                        Ok(Payload::save(get(*src))),
                        None,
                    ))),
                    Op::WrapError(src, c) => {
                        let value = if body.locals[*src].0.owns_resource() {
                            stack[scope.slot(*src)].take_owned()
                        } else {
                            get(*src).copy()
                        };
                        match value {
                            Value::Result(Err(Fault::Fields(
                                member,
                                index,
                                value,
                                Some(cause),
                            ))) => Value::Result(Err(Fault::WrappedPair(
                                c.member,
                                c.index,
                                member,
                                index,
                                Payload::nested(value),
                                cause,
                            ))),
                            Value::Result(Err(e)) => Value::Result(Err(Fault::Fields(
                                c.member,
                                c.index,
                                Err(e.cause()),
                                None,
                            ))),
                            success => success,
                        }
                    }
                    Op::Recovery([owner, reason]) => {
                        let error = get(*reason).result().unwrap_err();
                        let Value::Record(fields) = stack[scope.slot(*owner)].take_owned() else {
                            unreachable!("checked recovery handle")
                        };
                        Value::RecordFailure(fields, error)
                    }
                    Op::UnwrapError(src, 1) if body.locals[*src].0.finish_recovery() => {
                        let Value::RecordFailure(
                            fields,
                            Fault::Fields(_, _, _, Some(cause)) | Fault::Cleanup(_, _, cause),
                        ) = stack[scope.slot(*src)].take_owned()
                        else {
                            unreachable!("checked retry pair")
                        };
                        Value::RecordFailure(fields, cause.load())
                    }
                    Op::UnwrapError(src, 1) if body.locals[*src].0.recovery().is_some() => {
                        Value::Result(get(*src).result())
                    }
                    Op::UnwrapError(src, 0)
                        if matches!(body.locals[instr.dest].0, Ty::Record(_)) =>
                    {
                        let (Value::RecordFailure(fields, _) | Value::RecordVariant(_, _, fields)) =
                            stack[scope.slot(*src)].take_owned()
                        else {
                            unreachable!("checked record payload")
                        };
                        Value::Record(fields)
                    }
                    Op::PairError([a, b], c) => {
                        use crate::recover::Field;
                        let second = get(*b).result().unwrap_err().cause();
                        let retry = if matches!(body.locals[*b].0, Ty::RecoveryPair(..)) {
                            let Value::RecordFailure(fields, _) =
                                stack[scope.slot(*b)].take_owned()
                            else {
                                unreachable!("checked retry pair")
                            };
                            Some(fields)
                        } else {
                            None
                        };
                        let pair = |first, retry| {
                            let error = Fault::Fields(c.member, c.index, first, Some(second));
                            match retry {
                                Some(fields) => Value::RecordFailure(fields, error),
                                None => Value::Result(Err(error)),
                            }
                        };
                        match c.payload.first {
                            Field::Record(_) => unreachable!("record variants have one field"),
                            Field::Value(_) => {
                                pair(Ok(Payload::save(&stack[scope.slot(*a)])), retry)
                            }
                            Field::Error(_) => pair(
                                Err(stack[scope.slot(*a)].result().unwrap_err().cause()),
                                retry,
                            ),
                            Field::Owner(crate::recover::CleanupOwner::File { .. }) => {
                                let Value::File(file) = stack[scope.slot(*a)].take_owned() else {
                                    unreachable!("checked cleanup file")
                                };
                                Value::FileFailure(file, Fault::Cleanup(c.member, c.index, second))
                            }
                            Field::Owner(crate::recover::CleanupOwner::Record(_)) => {
                                let Value::Record(fields) = stack[scope.slot(*a)].take_owned()
                                else {
                                    unreachable!("checked cleanup struct")
                                };
                                Value::RecordFailure(
                                    fields,
                                    Fault::Cleanup(c.member, c.index, second),
                                )
                            }
                            Field::Owner(crate::recover::CleanupOwner::Buffer(_)) => {
                                Value::OwnedFailure(
                                    std::mem::take(stack[scope.slot(*a)].block_mut()),
                                    Fault::Cleanup(c.member, c.index, second),
                                    retry,
                                )
                            }
                        }
                    }
                    Op::UnwrapError(src, 0)
                        if matches!(body.locals[instr.dest].0, Ty::OwnedFile(_)) =>
                    {
                        let Value::FileFailure(file, _) = stack[scope.slot(*src)].take_owned()
                        else {
                            unreachable!("checked cleanup file")
                        };
                        Value::File(file)
                    }
                    Op::UnwrapError(src, 0)
                        if matches!(body.locals[instr.dest].0, Ty::Buffer(_)) =>
                    {
                        let slot = scope.slot(*src);
                        let Value::OwnedFailure(buffer, fault, retry) = stack[slot].take_owned()
                        else {
                            unreachable!("checked cleanup owner")
                        };
                        // The second projection consumes the retry handle.
                        if let Some(fields) = retry {
                            stack[slot] = Value::RecordFailure(fields, fault);
                        }
                        Value::Buffer(buffer)
                    }
                    Op::UnwrapError(src, index) => match (get(*src).result().unwrap_err(), index) {
                        (Fault::WrappedPair(_, _, member, index, value, cause), 0) => {
                            Value::Result(Err(Fault::Fields(member, index, Ok(value), Some(cause))))
                        }
                        (Fault::Fields(_, _, Err(error), _), 0)
                        | (Fault::Cleanup(_, _, error), 1)
                        | (Fault::Fields(_, _, _, Some(error)), 1) => {
                            Value::Result(Err(error.load()))
                        }
                        (Fault::Fields(_, _, Ok(Payload::Scalar(ordinal)), _), 0)
                            if let Ty::Error(member) | Ty::BorrowedError(member) =
                                body.locals[instr.dest].0 =>
                        {
                            Value::plain(Err(Failure::Variant(member, ordinal)))
                        }
                        (Fault::Fields(_, _, Ok(value), _), 0) => value.load(),
                        _ => unreachable!("checked payload pattern"),
                    },
                    Op::Failure(kind) => Value::plain(Err(*kind)),
                    Op::Ok(value)
                        if body.locals[instr.dest].0.text_result()
                            || matches!(body.locals[*value].0, Ty::Union(_)) =>
                    {
                        get(*value).copy()
                    }
                    Op::Ok(value)
                        if let Value::RecordVariant(member, index, fields) = get(*value) =>
                    {
                        Value::RecordVariantSuccess(
                            *member,
                            *index,
                            fields.iter().map(Value::copy).collect(),
                        )
                    }
                    Op::Ok(value)
                        if matches!(body.locals[*value].0, Ty::Error(_) | Ty::Result(..)) =>
                    {
                        Value::NestedSuccess(get(*value).save_result())
                    }
                    Op::Ok(value)
                        if body.locals[instr.dest].0.record_result()
                            || body.locals[instr.dest].0.file_result() =>
                    {
                        stack[scope.slot(*value)].take_owned()
                    }
                    Op::Ok(value) if matches!(body.locals[*value].0, Ty::Buffer(_)) => {
                        Value::OwnedSuccess(std::mem::take(stack[scope.slot(*value)].block_mut()))
                    }
                    Op::Ok(value) => Value::Result(Ok(get(*value).scalar())),
                    Op::LendFile(id) => {
                        let (Value::File(file) | Value::FileFailure(file, _)) = get(*id) else {
                            unreachable!()
                        };
                        Value::File(*file)
                    }
                    Op::OpenFile {
                        dir,
                        path,
                        pattern,
                        denied,
                    } => {
                        let Value::Directory(host) = get(*dir) else {
                            unreachable!()
                        };
                        let path = get(*path).bytes(stack);
                        host.filter(|_| match pattern {
                            PathCheck::Raw(Some((_, rule))) => append::matches(rule, path),
                            PathCheck::Raw(None) => unreachable!("unspecialized directory open"),
                            PathCheck::Proven => true,
                            PathCheck::Checked(_) => unreachable!("checked open before erasure"),
                        })
                        .and_then(|d| {
                            if body.locals[*dir].0.file_policy().unwrap().read_only {
                                d.open_read(path)
                            } else {
                                d.open_append(path)
                            }
                        })
                        .map_or_else(|| Value::plain(Err(*denied)), Value::File)
                    }
                    Op::CloseFile(owner, failed) => {
                        let Value::File(file) = stack[scope.slot(*owner)].take_owned() else {
                            unreachable!()
                        };
                        Value::plain(file.close().map(|()| 0).map_err(|_| *failed))
                    }
                    Op::FileRead(file, offset, data) => {
                        let Value::File(f) = *get(*file) else {
                            unreachable!("read requires an opened reader")
                        };
                        let offset = offset.map(|id| i64::try_from(get(id).scalar()));
                        let out = writable(stack, scope.slot(*data));
                        let result = match offset {
                            None => f.read(out).map_err(Failure::from_read),
                            Some(Err(_)) => Err(Failure::Overflow),
                            Some(Ok(_)) if out.is_empty() => Ok(0),
                            Some(Ok(at)) => f.read_at(at, out).map_err(Failure::from_read),
                        };
                        Value::plain(match result {
                            Ok(n) if n > out.len() => Err(Failure::ReadBinding),
                            other => other,
                        })
                    }
                    Op::SyncFile(file, failed) => {
                        let result = match get(*file) {
                            Value::File(f) => f.sync().map(|()| 0).map_err(|error| {
                                self.sync_failure(error, *failed, &body.sites[instr.site])
                            }),
                            _ => Err(*failed),
                        };
                        Value::plain(result)
                    }
                    Op::FileAppendSome(file, data) => {
                        let bytes = get(*data).bytes(stack);
                        let result = if bytes.is_empty() {
                            Ok(0)
                        } else {
                            match get(*file) {
                                Value::AppendFile(append) => append(bytes).map(|()| bytes.len()),
                                Value::File(f) => f.append_some(bytes),
                                _ => unreachable!("checked append handle"),
                            }
                        };
                        Value::plain(match result {
                            Err(e) => Err(Failure::from_write(e)),
                            Ok(n) if n > bytes.len() => Err(Failure::WriteBinding),
                            Ok(0) if !bytes.is_empty() => {
                                Err(Failure::Write(io::ErrorKind::WriteZero))
                            }
                            Ok(n) => Ok(n),
                        })
                    }
                    Op::FileAppend(file, data) => {
                        let bytes = get(*data).bytes(stack);
                        let result = match get(*file) {
                            Value::AppendFile(append) => append(bytes),
                            Value::File(f) => f.append(bytes),
                            _ => unreachable!("checked append handle"),
                        };
                        Value::plain(result.map(|()| 0).map_err(Failure::from_write))
                    }
                    Op::Write(channel, line) => {
                        let writer = match channel {
                            LineOutput::Stdout => &mut io.output,
                            LineOutput::Stderr => &mut io.diagnostics,
                        };
                        Value::plain(
                            writer
                                .line(get(*line).bytes(stack))
                                .map(|()| 0)
                                .map_err(Failure::from_write),
                        )
                    }
                };
                stack[scope.slot(instr.dest)] = value;
            }
            let get = |id: LocalId| &stack[scope.slot(id)];
            block = match code.exit {
                Exit::Diverge => unreachable!("a Never call cannot return"),
                Exit::Return(value) => {
                    if let Some(id) = value
                        && (body.locals[id].0.owns_resource()
                            || matches!(body.locals[id].0, Ty::Record(_)))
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
                        stack[scope.slot(dest)] = if body.locals[result].0.text_result()
                            || matches!(body.locals[dest].0, Ty::Union(_))
                        {
                            get(result).copy()
                        } else if body.locals[result].0.record_result()
                            || body.locals[result].0.file_result()
                        {
                            stack[scope.slot(result)].take_owned()
                        } else if body.locals[result].0.buffer_result() {
                            let Value::OwnedSuccess(owner) = stack[scope.slot(result)].take_owned()
                            else {
                                unreachable!("checked successful buffer")
                            };
                            Value::Buffer(owner)
                        } else if let Some(inner) = get(result).nested_success() {
                            inner
                        } else {
                            Value::Scalar(n)
                        };
                        success
                    }
                    Err(_) => failure,
                },
            };
        };
        if BOUNDED || REPLAY {
            work.depth += 1;
        }
        stack.truncate(scope.base);
        Ok((result, block))
    }
}

impl Program {
    fn without_host<'a, const BOUNDED: bool>(
        &'a self,
        function: usize,
        mut stack: Vec<Value<'a>>,
        work: &mut Work<'_>,
    ) -> Result<(Value<'a>, BlockId), Aborted> {
        let scope = Scope {
            parent: None,
            base: 0,
            bindings: vec![],
            providers: &[],
            body: &self.bodies[function],
        };
        let mut io = Io {
            input: &mut io::empty(),
            output: &mut io::sink(),
            diagnostics: &mut io::sink(),
        };
        self.interpret::<BOUNDED, false>(function, scope, &mut stack, &mut [], &mut io, work)
    }

    pub(crate) fn evaluate_assertion(&self, function: usize) -> crate::diagnostic::Result<()> {
        use crate::diagnostic::Error;
        let (value, exit) = self
            .without_host::<false>(function, Vec::new(), &mut Work::default())
            .map_err(|_| Error::new(self.signatures[function].span.clone(), "test aborted"))?;
        if value.scalar() == 0 {
            let body = &self.bodies[function];
            let site = body.sites[body.blocks[exit].site].clone();
            return Err(Error::new(site, "assertion failed"));
        }
        Ok(())
    }

    fn bounded_answer<'a>(
        &'a self,
        function: usize,
        stack: Vec<Value<'a>>,
        work: &mut Work<'_>,
    ) -> Option<usize> {
        work.depth = 32;
        work.exhausted = false;
        match self.without_host::<true>(function, stack, work) {
            Ok((Value::Scalar(n), _)) => Some(n),
            _ => None,
        }
    }

    pub(crate) fn evaluate_comptime(
        &self,
        function: usize,
        inputs: &[crate::comptime::Input],
    ) -> Result<usize, &'static str> {
        use crate::comptime::{BUDGET, Input};
        let stack = inputs
            .iter()
            .map(|arg| match arg {
                Input::Bytes(bytes) => Value::Bytes(bytes),
                Input::Scalar(n) => Value::Scalar(*n),
            })
            .collect();
        let mut work = Work {
            steps: BUDGET,
            ..Work::default()
        };
        self.bounded_answer(function, stack, &mut work).ok_or({
            if work.exhausted {
                "comptime evaluation budget exhausted"
            } else {
                "operation unsupported during comptime evaluation"
            }
        })
    }

    pub(super) fn check_literals(
        &self,
        checks: Vec<crate::refinements::LiteralCheck>,
        trace: bool,
    ) -> crate::diagnostic::Result<()> {
        use crate::diagnostic::Error;
        let mut work = Work {
            steps: 4096,
            ..Work::default()
        };
        // A caller pays for each pure predicate and byte sequence once.
        // Keep source sites out of the answer so every failed use gets a label.
        let mut answers = std::collections::HashMap::new();
        Error::collect(checks.iter().map(|check| {
            let f = &self.signatures[check.predicate];
            let message = answers
                .entry((check.predicate, check.bytes.as_ref()))
                .or_insert_with(|| {
                    let answer = self.bounded_answer(
                        check.predicate,
                        vec![Value::Bytes(&check.bytes)],
                        &mut work,
                    );
                    if trace {
                        eprintln!(
                            "evaluate predicate {} on {} literal bytes: {:?}",
                            f.name,
                            check.bytes.len(),
                            answer.map(|n| n != 0)
                        );
                    }
                    Some(match answer {
                        Some(0) => format!("{} rejects this byte literal", f.name),
                        Some(_) => return None,
                        None if work.exhausted => format!(
                            "inconclusive literal check for {}: evaluation budget exhausted",
                            f.name
                        ),
                        None => format!(
                            "inconclusive literal check for {}: use an explicit guard",
                            f.name
                        ),
                    })
                });
            let Some(message) = message else {
                return Ok(());
            };
            let mut error = Error::new(check.literal.clone(), message.clone())
                .related(f.span.clone(), "predicate declared here");
            if check.literal != check.site {
                error = error.related(check.site.clone(), "this use requires the predicate");
            }
            Err(error)
        }))
        .map(|_| ())
    }

    pub(super) fn evaluate_bounds(
        &mut self,
        index: usize,
        ready: &[bool],
        trace: bool,
    ) -> Option<Span> {
        let mut exhausted = None;
        let mut answers = vec![];
        let mut work = Work {
            steps: 4096,
            ..Work::default()
        };
        let mut incoming = crate::adr_0044_pure_functions::inputs::incoming(&self.bodies[index]);
        for (block, known) in incoming.iter_mut() {
            let code = &self.bodies[index].blocks[block];
            if !code
                .instructions
                .iter()
                .any(|i| matches!(i.op, Op::BoundCall(..)))
            {
                continue;
            }
            for (position, inst) in code.instructions.iter().enumerate() {
                if let Op::BoundCall(f, args, _) = &inst.op
                    && ready[*f]
                {
                    let result = args
                        .iter()
                        .map(|id| known.read(id))
                        .collect::<Option<Vec<_>>>()
                        .and_then(|values| {
                            let result = self.bounded_answer(
                                *f,
                                values.into_iter().map(Value::Scalar).collect(),
                                &mut work,
                            );
                            if work.exhausted && exhausted.is_none() {
                                exhausted = Some(self.bodies[index].sites[inst.site].clone());
                            }
                            if trace {
                                let name = &self.signatures[*f].name;
                                match result {
                                    Some(n) => eprintln!("evaluate bound {name} = {n}"),
                                    None => eprintln!(
                                        "use contract for {name} after bounded evaluation"
                                    ),
                                }
                            }
                            result
                        });
                    if let Some(n) = result {
                        answers.push((block, position, n));
                    }
                    known.assign(inst.dest, result);
                } else {
                    known.step(inst);
                }
            }
        }
        // The proof key hashes the answer. Re-evaluate concrete inputs
        // before any cache lookup, including after a body-only edit.
        for (block, position, n) in answers {
            let inst = &mut self.bodies[index].blocks[block].instructions[position];
            let Op::BoundCall(_, _, answer) = &mut inst.op else {
                unreachable!()
            };
            *answer = Some(n);
        }
        exhausted
    }
}

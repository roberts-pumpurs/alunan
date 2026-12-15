use super::Program;
use crate::{
    data::*,
    effects::{Call, Effect, HostOutput, Installation, Provider},
    stream::Failure,
};
use std::io;

// Booleans and bytes use the same scalar slots as offsets. The checker
// establishes their types before the interpreter sees a program.
#[derive(Clone)]
enum Value<'a> {
    Scalar(usize),
    Bytes(&'a [u8]),
    Array(Box<[u8]>),
    Slice {
        array: usize,
        start: usize,
        end: usize,
    },
    Result(Result<usize, Failure>),
}
impl Value<'_> {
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
            Self::Slice { array, start, end } => {
                let Value::Array(bytes) = &stack[*array] else {
                    unreachable!("checked slice")
                };
                &bytes[*start..*end]
            }
            _ => unreachable!("checked bytes"),
        }
    }
    fn result(&self) -> Result<usize, Failure> {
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
    bindings: &'a [usize],
    providers: &'a [Provider],
    installations: &'a [Installation],
}

impl Scope<'_> {
    // Captures point into the installer. Arguments point into the caller.
    // Lowering snapshots mutable scalar reads before evaluating later args.
    fn slot(&self, id: LocalId) -> usize {
        let i = id.into_raw().into_u32() as usize;
        self.bindings.get(i).copied().unwrap_or(self.base + i)
    }

    fn method(&self, mut provider: Provider, operation: usize) -> (&Self, &Call, &[LocalId]) {
        let mut scope = self;
        loop {
            match provider {
                Provider::Local(index) => {
                    let handler = &scope.installations[index];
                    return (scope, &handler.methods[operation], &handler.captures);
                }
                Provider::Parameter(index) => {
                    provider = scope.providers[index];
                    scope = scope
                        .parent
                        .expect("a closed entry has no handler parameters");
                }
            }
        }
    }
}

pub struct Reporter<'p> {
    program: &'p Program,
    entry: usize,
}

impl Reporter<'_> {
    pub fn report(
        &self,
        line: &[u8],
        pattern: &[u8],
        output: &mut dyn HostOutput,
    ) -> Result<bool, io::ErrorKind> {
        self.program
            .execute(
                self.entry,
                Scope {
                    parent: None,
                    base: 0,
                    bindings: &[],
                    providers: &[],
                    installations: &self.program.bodies[self.entry].installations,
                },
                &mut vec![Value::Bytes(line), Value::Bytes(pattern)],
                &mut io::empty(),
                output,
            )
            .result()
            .map(|n| n != 0)
            .map_err(|error| match error {
                Failure::Write(kind) => kind,
                _ => unreachable!("checked WriteError result"),
            })
    }
}

impl Program {
    pub fn stream(
        &self,
        pattern: &[u8],
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
    ) -> Option<Result<bool, Failure>> {
        let entry = self.signatures.iter().position(|f| {
            f.name == "main"
                && matches!(f.params.as_slice(), [(_, Ty::Bytes)])
                && f.result == Ty::SearchResult
        })?;
        let scope = Scope {
            parent: None,
            base: 0,
            bindings: &[],
            providers: &[],
            installations: &self.bodies[entry].installations,
        };
        Some(
            self.execute(
                entry,
                scope,
                &mut vec![Value::Bytes(pattern)],
                input,
                output,
            )
            .result()
            .map(|n| n != 0),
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
        if !sig
            .params
            .iter()
            .map(|(_, ty)| *ty)
            .eq([Ty::Bytes, Ty::Bytes])
            || sig.result != Ty::ReportResult
        {
            return Err("run requires (Bytes, Bytes) -> Result<Bool, WriteError>");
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
        &self,
        index: usize,
        scope: Scope<'_>,
        stack: &mut Vec<Value<'a>>,
        input: &mut dyn io::Read,
        output: &mut dyn HostOutput,
    ) -> Value<'a> {
        let body = &self.bodies[index];
        stack.resize(scope.base + body.locals.len(), Value::Scalar(0));
        let mut block = body.entry;
        let result = 'run: loop {
            let code = &body.blocks[block];
            for instr in &code.instructions {
                let get = |id: LocalId| &stack[scope.slot(id)];
                let value = match &instr.op {
                    Op::Constant(n) => Value::Scalar(*n),
                    Op::Copy(x) => get(*x).clone(),
                    Op::ForgetCounter | Op::CheckRead(..) => continue,
                    Op::Read(into) => {
                        let Value::Array(buffer) = &mut stack[scope.slot(*into)] else {
                            unreachable!("checked mutable byte argument")
                        };
                        Value::Result(crate::stream::read(input, buffer))
                    }
                    Op::Slice(array, start, end) => Value::Slice {
                        array: scope.slot(*array),
                        start: get(*start).scalar(),
                        end: get(*end).scalar(),
                    },
                    Op::Array(byte, size) => Value::Array(vec![*byte; *size].into_boxed_slice()),
                    Op::Store(array, index, value) => {
                        let i = get(*index).scalar();
                        let byte = get(*value).scalar() as u8;
                        let Value::Array(buffer) = &mut stack[scope.slot(*array)] else {
                            unreachable!("checked byte array")
                        };
                        buffer[i] = byte;
                        Value::Scalar(0)
                    }
                    Op::Len(x) => Value::Scalar(get(*x).bytes(stack).len()),
                    Op::Index(bytes, i) => {
                        Value::Scalar(get(*bytes).bytes(stack)[get(*i).scalar()] as usize)
                    }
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
                            Target::Operation { provider, slot } => scope.method(*provider, *slot),
                        };
                        let bindings = state
                            .iter()
                            .map(|&id| parent.slot(id))
                            .chain(args.iter().map(|&id| scope.slot(id)))
                            .collect::<Vec<_>>();
                        let child = Scope {
                            base: stack.len(),
                            bindings: &bindings,
                            parent: Some(parent),
                            providers: &call.providers,
                            installations: &self.bodies[call.function].installations,
                        };
                        self.execute(call.function, child, stack, input, output)
                    }
                    Op::Failure(kind) => Value::Result(Err(*kind)),
                    Op::Ok(value) => Value::Result(Ok(get(*value).scalar())),
                    Op::Write(line) => Value::Result(
                        output
                            .line(get(*line).bytes(stack))
                            .map(|()| 0)
                            .map_err(|e| Failure::Write(e.kind())),
                    ),
                };
                stack[scope.slot(instr.dest)] = value;
            }
            let get = |id: LocalId| &stack[scope.slot(id)];
            block = match code.exit {
                Exit::Return(value) => {
                    break 'run value.map_or(Value::Scalar(0), |id| get(id).clone());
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
                } => match get(result).result() {
                    Ok(n) => {
                        stack[scope.slot(dest)] = Value::Scalar(n);
                        success
                    }
                    Err(e) => break 'run Value::Result(Err(e)),
                },
            };
        };
        stack.truncate(scope.base);
        result
    }
}

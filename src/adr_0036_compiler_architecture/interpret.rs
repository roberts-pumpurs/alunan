use super::Program;
use crate::{
    data::*,
    effects::{Call, Effect, HostOutput, Installation, Provider},
};
use la_arena::ArenaMap;
use std::io;

// Booleans and bytes use the same scalar slots as offsets. The checker
// establishes their types before the interpreter sees a program.
#[derive(Clone, Copy)]
enum Value<'a> {
    Scalar(usize),
    Bytes(&'a [u8]),
    Result(Result<usize, io::ErrorKind>),
}
impl<'a> Value<'a> {
    fn scalar(self) -> usize {
        let Self::Scalar(x) = self else {
            unreachable!("checked scalar")
        };
        x
    }
    fn bytes(self) -> &'a [u8] {
        let Self::Bytes(x) = self else {
            unreachable!("checked bytes")
        };
        x
    }
    fn result(self) -> Result<usize, io::ErrorKind> {
        let Self::Result(r) = self else {
            unreachable!("checked Result")
        };
        r
    }
}

// Each slot was bound during lowering. Forwarded slots follow the caller's
// frame back to the installation. A method runs in that enclosing scope.
struct Scope<'a> {
    parent: Option<&'a Scope<'a>>,
    providers: &'a [Provider],
    installations: &'a [Installation],
}

impl Scope<'_> {
    fn method(&self, mut provider: Provider, operation: usize) -> (&Self, &Call) {
        let mut scope = self;
        loop {
            match provider {
                Provider::Local(index) => {
                    return (scope, &scope.installations[index].methods[operation]);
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
                    providers: &[],
                    installations: &self.program.bodies[self.entry].installations,
                },
                &[Value::Bytes(line), Value::Bytes(pattern)],
                output,
            )
            .result()
            .map(|n| n != 0)
    }
}

impl Program {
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
        params: &[Value<'a>],
        output: &mut dyn HostOutput,
    ) -> Value<'a> {
        let body = &self.bodies[index];
        let mut frame = ArenaMap::with_capacity(body.locals.len());
        for ((id, _), &arg) in body.locals.iter().zip(params) {
            frame.insert(id, arg);
        }
        let mut block = body.entry;
        loop {
            let code = &body.blocks[block];
            for instr in &code.instructions {
                let get = |id: LocalId| frame[id];
                let value = match &instr.op {
                    Op::Constant(n) => Value::Scalar(*n),
                    Op::Copy(x) => get(*x),
                    Op::Len(x) => Value::Scalar(get(*x).bytes().len()),
                    Op::Index(bytes, i) => {
                        Value::Scalar(get(*bytes).bytes()[get(*i).scalar()] as usize)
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
                    Op::Call(target, args) => {
                        let (parent, call) = match target {
                            Target::Function(call) => (&scope, call),
                            Target::Operation { provider, slot } => scope.method(*provider, *slot),
                        };
                        let child = Scope {
                            parent: Some(parent),
                            providers: &call.providers,
                            installations: &self.bodies[call.function].installations,
                        };
                        let inputs = args.iter().copied().map(get).collect::<Vec<_>>();
                        self.execute(call.function, child, &inputs, output)
                    }
                    Op::BrokenPipe => Value::Result(Err(io::ErrorKind::BrokenPipe)),
                    Op::Ok(value) => Value::Result(Ok(get(*value).scalar())),
                    Op::Write(line) => Value::Result(
                        output
                            .line(get(*line).bytes())
                            .map(|()| 0)
                            .map_err(|e| e.kind()),
                    ),
                };
                frame.insert(instr.dest, value);
            }
            let get = |id: LocalId| frame[id];
            block = match code.exit {
                Exit::Return(value) => return value.map_or(Value::Scalar(0), get),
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
                        frame.insert(dest, Value::Scalar(n));
                        success
                    }
                    Err(e) => return Value::Result(Err(e)),
                },
            };
        }
    }
}

use super::Program;
use crate::{data::*, effects::Output};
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

pub struct Reporter<'p> {
    program: &'p Program,
    entry: usize,
}

impl Reporter<'_> {
    pub fn report(
        &self,
        line: &[u8],
        pattern: &[u8],
        output: &mut dyn Output,
    ) -> Result<bool, io::ErrorKind> {
        self.program
            .execute(
                self.entry,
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
            .position(|f| {
                f.name == "report"
                    && f.params
                        .iter()
                        .map(|(_, ty)| *ty)
                        .eq([Ty::Bytes, Ty::Bytes])
                    && f.result == Ty::ReportResult
            })
            .ok_or(
                "run requires fn report(line: Bytes, pattern: Bytes) -> Result<Bool, WriteError>",
            )?;
        Ok(Reporter {
            program: self,
            entry,
        })
    }

    fn execute<'a>(
        &self,
        index: usize,
        params: &[Value<'a>],
        output: &mut dyn Output,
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
                    Op::Call(callee, args) => {
                        let inputs = args.iter().copied().map(get).collect::<Vec<_>>();
                        self.execute(*callee, &inputs, output)
                    }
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

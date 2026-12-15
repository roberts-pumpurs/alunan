use crate::{
    compiler::Program,
    data::*,
    effects::{Effect, HostService, Provider},
    patterns::Case,
    stream::Failure,
};
use std::{collections::BTreeSet, fmt::Write};

fn ty(t: Ty) -> &'static str {
    match t {
        Ty::Bool => "_Bool",
        Ty::Unit | Ty::U8 => "uint8_t",
        Ty::Usize => "size_t",
        Ty::Int => "intptr_t",
        Ty::Bytes => "Bytes",
        Ty::Arguments => "Arguments",
        Ty::ByteArray => "Array",
        Ty::Result(..) | Ty::Error(_) => "Result",
        Ty::Buffer(_) => "Buffer *",
        Ty::Allocator(_) => "Allocator *",
    }
}

fn local(id: LocalId) -> String {
    format!("v{}", id.into_raw().into_u32())
}
fn label(id: BlockId) -> String {
    format!("b{}", id.into_raw().into_u32())
}
fn provider(p: Provider) -> Result<String, String> {
    match p {
        Provider::Parameter(i) => Ok(format!("s{i}")),
        Provider::Local(_) => {
            Err("native code generation for local handler installations is pending".into())
        }
    }
}

fn tag(member: Errors) -> &'static str {
    match member {
        Errors::READ => "READ_ERROR",
        Errors::WRITE => "WRITE_ERROR",
        Errors::MEMORY => "OUT_OF_MEMORY",
        Errors::FULL => "FULL",
        _ => unreachable!("checked single error member"),
    }
}

fn operator(op: Binary) -> &'static str {
    match op {
        Binary::Add => "+",
        Binary::Sub => "-",
        Binary::Lt => "<",
        Binary::Le => "<=",
        Binary::Gt => ">",
        Binary::Ge => ">=",
        Binary::Eq => "==",
        Binary::Ne => "!=",
    }
}

fn statement(inst: &Instruction, body: &Body) -> Result<String, String> {
    let dst = local(inst.dest);
    let expr = match &inst.op {
        Op::Constant(n) => format!("UINT64_C({n})"),
        Op::Bytes(bytes) => {
            let data = bytes
                .iter()
                .map(|b| format!("\\x{b:02x}"))
                .collect::<String>();
            format!("(Bytes){{(const uint8_t *)\"{data}\", {}}}", bytes.len())
        }
        Op::Copy(x) | Op::Take(x) => local(*x),
        Op::Payload(x) => format!("{}.value", local(*x)),
        Op::IsCase(x, case) => {
            let x = local(*x);
            match case {
                Case::Ok(None) => format!("{x}.error == OK"),
                Case::Ok(Some(b)) => format!("{x}.error == OK && {x}.value == {}", *b as u8),
                Case::Err(e) => format!("{x}.error == {}", tag(*e)),
            }
        }
        Op::Len(x) => format!("{}.len", local(*x)),
        Op::Index(x, i) if body.locals[*x].0 == Ty::Arguments => {
            format!("argument({}, {})", local(*x), local(*i))
        }
        Op::Index(x, i) => format!("{}.data[{}]", local(*x), local(*i)),
        Op::Store(x, i, b) => {
            return Ok(format!(
                "{}.data[{}] = {};",
                local(*x),
                local(*i),
                local(*b)
            ));
        }
        Op::Array(byte, n) => {
            return Ok(format!(
                "memset(storage_{dst}, {byte}, {n}); {dst} = (Array){{storage_{dst}, {n}}};"
            ));
        }
        Op::Slice(x, start, end) => format!(
            "(Bytes){{{}.data + {}, {} - {}}}",
            local(*x),
            local(*start),
            local(*end),
            local(*start)
        ),
        Op::EmptyBuffer => {
            return Ok(format!(
                "storage_{dst} = (Buffer){{0}}; {dst} = &storage_{dst};"
            ));
        }
        Op::BufferView(x) => format!("(Bytes){{{}->data, {}->len}}", local(*x), local(*x)),
        Op::Clear(x) => return Ok(format!("{}->len = 0; {dst} = 0;", local(*x))),
        Op::Free { buffer, allocator } => {
            return Ok(format!(
                "release({}, {}); {dst} = 0;",
                local(*buffer),
                local(*allocator)
            ));
        }
        Op::Append {
            buffer,
            bytes,
            allocator,
        } => format!(
            "append({}, {}, {})",
            local(*buffer),
            local(*bytes),
            allocator.map(local).unwrap_or_else(|| "NULL".into())
        ),
        Op::Binary(op, x, y) => format!("{} {} {}", local(*x), operator(*op), local(*y)),
        Op::Not(x) => format!("!{}", local(*x)),
        Op::Call(Target::Function(call), args, _) => {
            let mut values = args.iter().copied().map(local).collect::<Vec<_>>();
            for p in &call.providers {
                values.push(provider(*p)?);
            }
            format!("f{}({})", call.function, values.join(", "))
        }
        Op::Call(
            Target::Operation {
                provider: p,
                slot: 0,
                ..
            },
            args,
            _,
        ) if args.len() == 1 => {
            let service = provider(*p)?;
            format!("{service}.call({service}.context, {})", local(args[0]))
        }
        Op::Call(Target::Operation { .. }, ..) => {
            return Err("unsupported native operation signature".into());
        }
        Op::Read(x) => format!("input.call(input.context, {})", local(*x)),
        Op::Write(x) => format!("output.call(output.context, {})", local(*x)),
        Op::Ok(x) => format!("(Result){{OK, {}}}", local(*x)),
        Op::Failure(failure) => {
            let (kind, code) = match failure {
                Failure::Read(_) => ("READ_ERROR", "EIO"),
                Failure::LineTooLong => ("READ_ERROR", "EOVERFLOW"),
                Failure::Write(std::io::ErrorKind::BrokenPipe) => ("WRITE_ERROR", "EPIPE"),
                Failure::Write(_) => ("WRITE_ERROR", "ENOSPC"),
                Failure::OutOfMemory => ("OUT_OF_MEMORY", "0"),
                Failure::Full => ("FULL", "0"),
            };
            format!("(Result){{{kind}, {code}}}")
        }
        Op::CheckLive(_) | Op::CheckRead(..) | Op::ForgetCounter | Op::CheckPredicate(..) => {
            unreachable!("proof instructions erased")
        }
    };
    Ok(format!("{dst} = {expr};"))
}

fn exit(e: &Exit, result: Ty) -> String {
    match *e {
        Exit::Return(Some(x)) => format!("return {};", local(x)),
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
            format!(
                "if ({x}.error != OK) goto {}; {} = {x}.value; goto {};",
                label(failure),
                local(dest),
                label(success)
            )
        }
    }
}

fn prototype(program: &Program, i: usize) -> Result<String, String> {
    let f = &program.signatures[i];
    let mut args = f
        .params
        .iter()
        .enumerate()
        .map(|(i, (_, t))| format!("{} v{i}", ty(*t)))
        .collect::<Vec<_>>();
    for (slot, id) in f
        .needs
        .iter()
        .filter_map(|e| {
            if let Effect::User(id) = e {
                Some(*id)
            } else {
                None
            }
        })
        .enumerate()
    {
        let interface = match program.interfaces[id] {
            Some(HostService::Input) => "Reader",
            Some(HostService::Output | HostService::Diagnostics) => "Writer",
            None => return Err(format!("unsupported native service in {}", f.name)),
        };
        args.push(format!("{interface} s{slot}"));
    }
    if args.is_empty() {
        args.push("void".into());
    }
    Ok(format!("static {} f{i}({})", ty(f.result), args.join(", ")))
}

pub fn emit(program: &Program, source: &str) -> Result<String, String> {
    let entry = program
        .command
        .ok_or("build requires main(argv: &[Bytes], ...) -> Int")?;
    let mut used = BTreeSet::new();
    let mut pending = vec![entry];
    while let Some(i) = pending.pop() {
        if !used.insert(i) {
            continue;
        }
        for inst in program.bodies[i]
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
        {
            if let Op::Call(Target::Function(call), ..) = &inst.op {
                pending.push(call.function);
            }
        }
    }
    // The current call graph is acyclic and execution is single-threaded.
    // Large sets of fixed arrays can therefore reuse static slots without
    // introducing a heap request or exhausting the main thread's stack.
    let array_bytes: usize = used
        .iter()
        .flat_map(|&i| program.bodies[i].blocks.values())
        .flat_map(|block| &block.instructions)
        .filter_map(|inst| {
            if let Op::Array(_, n) = inst.op {
                Some(n.max(1))
            } else {
                None
            }
        })
        .sum();
    let storage = if array_bytes > 1024 * 1024 {
        "static "
    } else {
        ""
    };
    let mut c = String::from(include_str!("runtime.c"));
    let lines = source
        .match_indices('\n')
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let line = |span: &Span| 1 + lines.partition_point(|i| *i < span.start);
    for &i in &used {
        writeln!(c, "{};", prototype(program, i)?).unwrap();
    }
    for i in used {
        let sig = &program.signatures[i];
        let body = &program.bodies[i];
        writeln!(
            c,
            "\n// {} at line {}\n{} {{",
            sig.name,
            line(&sig.span),
            prototype(program, i)?
        )
        .unwrap();
        for (id, l) in body.locals.iter().skip(sig.params.len()) {
            writeln!(c, "    {} {};", ty(l.0), local(id)).unwrap();
        }
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            match inst.op {
                Op::Array(_, n) => writeln!(
                    c,
                    "    {storage}uint8_t storage_{}[{}];",
                    local(inst.dest),
                    n.max(1)
                )
                .unwrap(),
                Op::EmptyBuffer => writeln!(c, "    Buffer storage_{};", local(inst.dest)).unwrap(),
                _ => {}
            }
        }
        writeln!(c, "    goto {};", label(body.entry)).unwrap();
        for (id, block) in body.blocks.iter() {
            writeln!(c, "{}:", label(id)).unwrap();
            for inst in &block.instructions {
                writeln!(
                    c,
                    "    {} // line {}",
                    statement(inst, body)?,
                    line(&inst.span)
                )
                .unwrap();
            }
            writeln!(
                c,
                "    {} // line {}",
                exit(&block.exit, sig.result),
                line(&block.span)
            )
            .unwrap();
        }
        c.push_str("}\n");
    }
    let mut args = vec!["(Arguments){argv, (size_t)argc}"];
    if program.signatures[entry].params.len() == 2 {
        args.push("&system_allocator");
    }
    for service in &program.services {
        args.push(match service {
            HostService::Input => "input",
            HostService::Output => "output",
            HostService::Diagnostics => "diagnostics",
        });
    }
    writeln!(c,"int main(int argc, char **argv) {{\n    signal(SIGPIPE, SIG_IGN);\n    return (uint8_t)f{entry}({});\n}}",args.join(", ")).unwrap();
    Ok(c)
}

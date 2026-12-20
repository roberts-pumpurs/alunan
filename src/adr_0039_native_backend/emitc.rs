// The same checked bodies and target layouts feed both native emitters.
// EmitC owns the function CFG. Host adapters retain their target C ABI.
use super::*;
use std::process::Command;

pub(super) fn translate(module: &str) -> Result<String, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = dir.path().join("program.mlir");
    std::fs::write(&input, module).map_err(|e| e.to_string())?;
    let out = Command::new("mlir-translate")
        .args(["--mlir-to-cpp", "--declare-variables-at-top"])
        .arg(input)
        .output()
        .map_err(|e| format!("MLIR backend requires mlir-translate in PATH: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "MLIR translation failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

pub(super) struct Function<'a> {
    pub body: &'a Body,
    pub names: Locals,
    pub enums: &'a RecordEnums,
    pub program: &'a Program,
    pub frame: bool,
}

fn quoted(s: &str) -> String {
    let mut result = String::from("\"");
    for b in s.bytes() {
        match b {
            b'"' | b'\\' | 0..=31 | 127.. => write!(result, "\\{b:02X}").unwrap(),
            _ => result.push(b as char),
        }
    }
    result.push('"');
    result
}

fn verbatim(ir: &mut String, s: &str) {
    writeln!(ir, "    emitc.verbatim {}", quoted(s)).unwrap();
}

fn opaque(c: &str) -> String {
    if let Some(target) = c.strip_suffix('*') {
        return format!("!emitc.ptr<{}>", opaque(target.trim_end()));
    }
    format!("!emitc.opaque<{}>", quoted(c))
}

fn scalar(t: Ty) -> Option<&'static str> {
    Some(match t {
        Ty::Usize => "!emitc.size_t",
        Ty::U8 => "ui8",
        Ty::U32 => "ui32",
        Ty::U64 => "ui64",
        Ty::I64 => "si64",
        Ty::Int => "!emitc.ptrdiff_t",
        Ty::Bool => "i1",
        _ => return None,
    })
}

// A local may be mutated by a handler. Only its address is constant.
fn address(ir: &mut String, id: &str, name: &str, ty: &str) {
    writeln!(
        ir,
        "    %{id}_ptr = emitc.literal {} : !emitc.ptr<{ty}>",
        quoted(&format!("(&{name})"))
    )
    .unwrap();
    writeln!(
        ir,
        "    %{id}_ref = \"emitc.subscript\"(%{id}_ptr, %zero) : (!emitc.ptr<{ty}>, i32) -> !emitc.lvalue<{ty}>"
    )
    .unwrap();
}

fn load(ir: &mut String, id: &str, name: &str, ty: &str) {
    address(ir, id, name, ty);
    writeln!(ir, "    %{id} = emitc.load %{id}_ref : <{ty}>").unwrap();
}

impl Function<'_> {
    fn call(&self, ir: &mut String, n: usize, inst: &Instruction) -> bool {
        let Op::Call(Target::Function(call), args, _) = &inst.op else {
            return false;
        };
        let i = call.function;
        let sig = &self.program.signatures[i];
        if host_adapter(sig, self.program) {
            return false;
        }
        let params = args
            .iter()
            .zip(&sig.params)
            .map(|(&id, (_, ty))| (self.names.name(id), opaque(&self.enums.ty(*ty))));
        let providers = call
            .providers
            .iter()
            .zip(services(sig))
            .map(|(&p, service)| (provider(p), opaque(&format!("S{service}"))));
        let mut operands = Vec::new();
        let mut types = Vec::new();
        for (k, (name, t)) in params.chain(providers).enumerate() {
            let id = format!("arg{n}_{k}");
            load(ir, &id, &name, &t);
            operands.push(format!("%{id}"));
            types.push(t);
        }
        let invoke = format!(
            "emitc.call @f{i}({}) : ({})",
            operands.join(", "),
            types.join(", ")
        );
        if sig.result == Ty::Never {
            writeln!(ir, "    {invoke} -> ()").unwrap();
            return true;
        }
        let t = opaque(&return_type(sig.result, self.enums));
        writeln!(ir, "    %r{n} = {invoke} -> {t}").unwrap();
        let dest = self.names.name(inst.dest);
        if matches!(sig.result, Ty::Buffer(_)) {
            writeln!(ir,"    emitc.verbatim \"storage_{dest} = {{}}; {dest} = &storage_{dest};\" args %r{n} : {t}").unwrap();
        } else {
            address(ir, &format!("d{n}"), &dest, &t);
            writeln!(ir, "    emitc.assign %r{n} : {t} to %d{n}_ref : <{t}>").unwrap();
        }
        true
    }

    fn binary(&self, ir: &mut String, n: usize, inst: &Instruction) -> bool {
        let Op::Binary(op, a, b) = inst.op else {
            return false;
        };
        if matches!(op, Binary::Div | Binary::Rem)
            && crate::adr_0069_compilation_targets::current().backend
                == crate::adr_0069_compilation_targets::Backend::Thumb
        {
            // The firmware stack checker requires the target division helper.
            return false;
        }
        let Some(t) = scalar(self.body.locals[a].0) else {
            return false;
        };
        let Some(r) = scalar(self.body.locals[inst.dest].0) else {
            return false;
        };
        if scalar(self.body.locals[b].0) != Some(t) {
            return false;
        }
        let op = match op {
            Binary::Add => "add",
            Binary::Sub => "sub",
            Binary::Mul => "mul",
            Binary::Div => "div",
            Binary::Rem => "rem",
            Binary::Lt => "cmp lt,",
            Binary::Le => "cmp le,",
            Binary::Gt => "cmp gt,",
            Binary::Ge => "cmp ge,",
            Binary::Eq => "cmp eq,",
            Binary::Ne => "cmp ne,",
        };
        load(ir, &format!("a{n}"), &self.names.name(a), t);
        load(ir, &format!("b{n}"), &self.names.name(b), t);
        writeln!(
            ir,
            "    %r{n} = emitc.{op} %a{n}, %b{n} : ({t}, {t}) -> {r}"
        )
        .unwrap();
        address(ir, &format!("d{n}"), &self.names.name(inst.dest), r);
        writeln!(ir, "    emitc.assign %r{n} : {r} to %d{n}_ref : <{r}>").unwrap();
        true
    }

    pub(super) fn write(
        &self,
        ir: &mut String,
        index: usize,
        method: bool,
        setup: &str,
        line: &impl Fn(&Span) -> String,
    ) {
        let sig = &self.program.signatures[index];
        let mut args = Vec::new();
        if method {
            args.push(("void *".to_string(), "context".to_string()));
        }
        for (i, (_, t)) in sig.params.iter().enumerate() {
            args.push((
                self.enums.ty(*t).into_owned(),
                format!("alu_v{}", i + self.names.captures),
            ));
        }
        if !method {
            for (slot, service) in services(sig).enumerate() {
                args.push((format!("S{service}"), format!("s{slot}")));
            }
        }
        let prefix = if method { "method" } else { "f" };
        let params = args
            .iter()
            .enumerate()
            .map(|(i, (t, _))| format!("%p{i}: {}", opaque(t)))
            .collect::<Vec<_>>()
            .join(", ");
        let result = return_type(sig.result, self.enums);
        let ret = opaque(&result);
        let output = if sig.result == Ty::Never {
            String::new()
        } else {
            format!(" -> {ret}")
        };
        let specs = if sig.result == Ty::Never {
            r#""static", "_Noreturn""#
        } else {
            r#""static""#
        };
        writeln!(ir, "  emitc.func @{prefix}{index}({params}){output} attributes {{specifiers = [{specs}]}} {{").unwrap();
        for (i, (t, name)) in args.iter().enumerate() {
            writeln!(
                ir,
                "    emitc.verbatim \"{t} {name} = {{}};\" args %p{i} : {}",
                opaque(t)
            )
            .unwrap();
        }
        for declaration in setup.lines() {
            verbatim(ir, declaration.trim());
        }
        ir.push_str("    %zero = emitc.literal \"0\" : i32\n");
        let body = self.body;
        writeln!(ir, "    cf.br ^{}", label(body.entry)).unwrap();
        let local = |id| self.names.name(id);
        let mut n = 0;
        for (id, block) in body.blocks.iter() {
            let bb = label(id);
            writeln!(ir, "  ^{bb}:\n    emitc.verbatim \";\"").unwrap();
            let mut tail = false;
            for inst in &block.instructions {
                tail = matches!(inst.op, Op::Call(Target::Tail(_), ..));
                if tail && self.frame {
                    verbatim(ir, "next_frame = frame;");
                }
                n += 1;
                if !self.binary(ir, n, inst) && !self.call(ir, n, inst) {
                    let code = statement(inst, body, self.names, &self.program.aliases, self.enums);
                    writeln!(
                        ir,
                        "    emitc.verbatim {} loc({})",
                        quoted(&code),
                        quoted(&line(&body.sites[inst.site]))
                    )
                    .unwrap();
                }
            }
            if self.frame && matches!(block.exit, Exit::Return(_)) && !tail {
                verbatim(ir, "next_frame = frame;");
            }
            match block.exit {
                Exit::Jump(to) => writeln!(ir, "    cf.br ^{}", label(to)).unwrap(),
                Exit::Branch { test, yes, no } => {
                    load(ir, &format!("test_{bb}"), &local(test), "i1");
                    writeln!(
                        ir,
                        "    cf.cond_br %test_{bb}, ^{}, ^{}",
                        label(yes),
                        label(no)
                    )
                    .unwrap();
                }
                Exit::Propagate {
                    result,
                    dest,
                    success,
                    failure,
                } => {
                    let x = local(result);
                    verbatim(ir, &format!("_Bool ok_{bb} = {x}.error == OK;"));
                    load(ir, &format!("ok_{bb}"), &format!("ok_{bb}"), "i1");
                    writeln!(
                        ir,
                        "    cf.cond_br %ok_{bb}, ^success_{bb}, ^{}\n  ^success_{bb}:",
                        label(failure)
                    )
                    .unwrap();
                    let value = propagated(body, result, dest, &x, self.enums);
                    verbatim(ir, &format!("{} = {value};", local(dest)));
                    writeln!(ir, "    cf.br ^{}", label(success)).unwrap();
                }
                Exit::Return(_) | Exit::Diverge => {
                    if sig.result == Ty::Never {
                        ir.push_str("    emitc.return\n");
                        continue;
                    }
                    let value = match block.exit {
                        Exit::Return(Some(x)) if matches!(sig.result, Ty::Buffer(_)) => {
                            format!("*{}", local(x))
                        }
                        Exit::Return(Some(x)) => {
                            forward(local(x), body.locals[x].0, sig.result, self.enums)
                        }
                        Exit::Return(None) if sig.result == Ty::Unit => "0".into(),
                        _ => {
                            if !tail {
                                verbatim(ir, "abort();");
                            }
                            format!("({result}){{0}}")
                        }
                    };
                    verbatim(ir, &format!("{result} result_{bb} = {value};"));
                    load(ir, &format!("ret_{bb}"), &format!("result_{bb}"), &ret);
                    writeln!(ir, "    emitc.return %ret_{bb} : {ret}").unwrap();
                }
            }
        }
        ir.push_str("  }\n");
    }
}

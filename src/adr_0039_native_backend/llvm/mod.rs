//! Direct lowering of the checked graph. Application calls pass the result
//! slot first. Each data or service parameter points at its own typed storage.
use super::*;
use crate::adr_0069_compilation_targets::{Backend, current};

mod calls;
use calls::arguments;
mod entry;
mod files;
mod foreign;
mod layout;
mod link;
mod memory;
mod results;
mod scalar;
mod thumb;
pub use link::link;

#[derive(Default)]
struct Module {
    network: bool,
    reserve: usize,
    declarations: BTreeSet<String>,
    definitions: String,
    strings: BTreeMap<Vec<u8>, usize>,
}

struct Function<'a> {
    program: &'a Program,
    body: &'a Body,
    module: &'a mut Module,
    allocas: String,
    code: String,
    next: usize,
    offset: usize,
}

impl<'a> Function<'a> {
    fn new(module: &'a mut Module, program: &'a Program, i: usize) -> Self {
        Self {
            program,
            body: &program.bodies[i],
            module,
            allocas: String::new(),
            code: String::new(),
            next: 0,
            offset: 0,
        }
    }
    fn finish(self, signature: &str) {
        writeln!(
            self.module.definitions,
            "define {signature} {{\nentry:\n{}{}}}",
            self.allocas, self.code
        )
        .unwrap();
    }
    fn declare(&mut self, text: impl AsRef<str>) {
        self.module.declarations.insert(text.as_ref().into());
    }
    fn emit(&mut self, text: impl AsRef<str>) {
        writeln!(self.code, "  {}", text.as_ref()).unwrap();
    }
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("%t{}", self.next)
    }
    fn value(&mut self, expr: impl AsRef<str>) -> String {
        let v = self.fresh();
        self.emit(format!("{v} = {}", expr.as_ref()));
        v
    }
    fn literal(&mut self, bytes: &[u8]) -> String {
        let id = self.module.strings.len();
        let id = self.module.strings.entry(bytes.to_vec()).or_insert(id);
        format!("@str{id}")
    }
    fn runtime(&mut self, name: &str, args: &[String]) {
        let symbol = self.runtime_symbol(name, args.len());
        self.emit(format!("call void {symbol}({})", arguments(args)));
    }
    fn runtime_symbol(&mut self, name: &str, count: usize) -> String {
        let sym = format!("@alu_{name}");
        self.declare(format!(
            "declare void {sym}({})",
            vec!["ptr"; count].join(", ")
        ));
        sym
    }
    fn instruction(&mut self, inst: &Instruction) -> Result<(), String> {
        if self.scalar_op(inst)?
            || self.result_op(inst)?
            || self.memory(inst)?
            || self.file_op(inst)?
        {
            return Ok(());
        }
        let d = self.ptr(inst.dest);
        match &inst.op {
            Op::Call(target, args, _) => self.call(target, args, d)?,
            Op::Rust(..) => self.foreign(inst)?,
            Op::Abort => {
                self.declare("declare void @_Exit(i32) noreturn");
                self.emit(format!(
                    "call void @_Exit(i32 {})",
                    crate::adr_0047_abort::STATUS
                ));
            }
            Op::Read(x) => self.runtime("read", &[d, "null".into(), self.ptr(*x)]),
            Op::Write(channel, x) => self.runtime(
                match channel {
                    LineOutput::Stdout => "stdout_line",
                    LineOutput::Stderr => "stderr_line",
                },
                &[d, "null".into(), self.ptr(*x)],
            ),
            _ => {
                return Err(format!(
                    "unsupported LLVM operation at {:?}",
                    self.body.sites[inst.site]
                ));
            }
        }
        Ok(())
    }
    fn exit(&mut self, exit: &Exit, ty: Ty) -> Result<(), String> {
        match *exit {
            Exit::Diverge => self.emit("unreachable"),
            Exit::Return(Some(x)) => {
                self.forward("%out", ty, x);
                self.emit("ret void");
            }
            Exit::Return(None) if ty == Ty::Unit => {
                self.emit("store i64 0, ptr %out");
                self.emit("ret void");
            }
            Exit::Return(None) => self.emit("unreachable"),
            Exit::Jump(b) => self.emit(format!("br label %{}", label(b))),
            Exit::Branch { test, yes, no } => {
                let test = self.load(test, 0);
                let pred = self.value(format!("icmp ne i64 {test}, 0"));
                self.emit(format!(
                    "br i1 {pred}, label %{}, label %{}",
                    label(yes),
                    label(no)
                ));
            }
            Exit::Propagate {
                result,
                dest,
                success,
                failure,
            } => {
                let header = self.load(result, 0);
                let err = self.value(format!("and i64 {header}, 16711680"));
                let ok = self.value(format!("icmp eq i64 {err}, 0"));
                let block = self.fresh();
                self.emit(format!(
                    "br i1 {ok}, label {block}, label %{}\n{}:",
                    label(failure),
                    &block[1..]
                ));
                self.payload(dest, result)?;
                self.emit(format!("br label %{}", label(success)));
            }
        }
        Ok(())
    }
}

pub fn emit(program: &Program) -> Result<String, String> {
    let entry = program.command.ok_or(crate::compiler::ENTRY_ERROR)?;
    let used = crate::host::reachable(program, entry)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut module = Module::default();
    let board = current().backend == Backend::Thumb;
    if !board {
        module.network = crate::host::operations(program, &used)
            .any(|(_, s, _)| matches!(s, "NetAccept" | "NetConnect" | "Resolve"));
        let serving = crate::host::operations(program, &used).any(|(_, s, _)| s == "NetAccept");
        let peak = frames::peak(program, entry, |p, i, called| {
            frames::frame(&p.bodies[i]).saturating_add(called)
        });
        if peak > 1024 * 1024 || serving {
            module.reserve = peak;
        }
        if module.reserve != 0 || module.network {
            module
                .declarations
                .insert("@next_frame = thread_local global ptr null".to_string());
        }
        if module.reserve != 0 {
            module.declarations.insert(format!(
                "@arrays = internal thread_local global [{peak} x i8] zeroinitializer, align 8"
            ));
        }
    }
    for &i in &used {
        let sig = &program.signatures[i];
        if board && crate::host::line(sig, &program.aliases.visibility) {
            continue;
        }

        Function::new(&mut module, program, i)
            .lower(i)
            .map_err(|e| format!("{}: {e}", sig.name))?;
    }
    if board {
        module
            .definitions
            .push_str(&thumb::startup(program, entry)?);
    } else {
        Function::new(&mut module, program, entry).main(entry, &used)?;
    }
    let triple = if board {
        "thumbv6m-none-eabi"
    } else {
        current().name
    };
    let mut ir = format!("target triple = \"{triple}\"\n");
    for (bytes, id) in module.strings {
        write!(
            ir,
            "@str{id} = private unnamed_addr constant [{} x i8] c\"",
            bytes.len() + 1
        )
        .unwrap();
        for b in bytes {
            write!(ir, "\\{b:02X}").unwrap();
        }
        ir.push_str("\\00\"\n");
    }
    ir.push_str(include_str!("intrinsics.ll"));
    for decl in module.declarations {
        writeln!(ir, "{decl}").unwrap();
    }
    ir.push_str(&module.definitions);
    Ok(ir)
}

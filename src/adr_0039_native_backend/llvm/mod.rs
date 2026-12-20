//! Direct lowering of the checked graph. Application calls pass the result
//! slot first. Each data or service parameter points at its own typed storage.
use super::*;
use crate::adr_0069_compilation_targets::{Backend, current};

use crate::explicit::sources::Sources;

mod builder;
use builder::IntOp;
mod calls;
mod mlir;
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
pub use link::{MLIR_TOOLS, link, tool_dir};

#[derive(Default)]
struct Module {
    app: Option<mlir::Application>,
    host: crate::host::HostPlan,
    reserve: usize,
    declarations: BTreeSet<String>,
    definitions: String,
    strings: BTreeMap<Vec<u8>, usize>,
}

struct Function<'a> {
    id: usize,
    program: &'a Program,
    body: &'a Body,
    module: &'a mut Module,
    allocas: String,
    code: String,
    next: usize,
    offset: usize,
    location: Option<usize>,
}

impl<'a> Function<'a> {
    fn new(module: &'a mut Module, program: &'a Program, i: usize) -> Self {
        Self {
            program,
            id: i,
            body: &program.bodies[i],
            allocas: String::new(),
            code: String::new(),
            next: 0,
            offset: 0,
            location: module
                .app
                .as_ref()
                .map(|_| program.signatures[i].span.start),
            module,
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
        let text = text.as_ref();
        if let Some(site) = self.location {
            writeln!(self.code, "  {text} loc(#site{site})").unwrap();
        } else {
            writeln!(self.code, "  {text}").unwrap();
        }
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
        self.invoke(&symbol, args, None, false);
    }
    fn runtime_symbol(&mut self, name: &str, count: usize) -> String {
        let sym = format!("@alu_{name}");
        if self.mlir() {
            self.abi_function(&sym, count);
            return sym;
        }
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
            Op::Abort if self.mlir() => {
                self.app_decl("llvm.func @_Exit(i32)");
                let status = self.operand(&crate::adr_0047_abort::STATUS.to_string(), "i32");
                self.emit(format!("llvm.call @_Exit({status}) : (i32) -> ()"));
            }
            Op::Abort => {
                self.declare("declare void @_Exit(i32) noreturn");
                self.emit(format!(
                    "call void @_Exit(i32 {})",
                    crate::adr_0047_abort::STATUS
                ));
            }
            Op::Read(x) => self.stdio(d, "read_input", *x),
            Op::Write(LineOutput::Stdout, x) => self.stdio(d, "Stdout_line", *x),
            Op::Write(LineOutput::Stderr, x) => self.stdio(d, "Stderr_line", *x),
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
            Exit::Return(Some(x)) => {
                self.forward("%out", ty, x);
                self.ret();
            }
            Exit::Return(None) if ty == Ty::Unit => {
                self.write_word("%out", "0");
                self.ret();
            }
            Exit::Diverge | Exit::Return(None) => self.emit(if self.mlir() {
                "llvm.unreachable"
            } else {
                "unreachable"
            }),
            Exit::Jump(b) => self.jump(&label(b)),
            Exit::Branch { test, yes, no } => {
                let test = self.load(test, 0);
                let pred = self.binary(IntOp::Ne, 64, &test, 0);
                self.branch(&pred, &label(yes), &label(no));
            }
            Exit::Propagate {
                result,
                dest,
                success,
                failure,
            } => {
                let header = self.load(result, 0);
                let err = self.binary(IntOp::And, 64, &header, 16711680);
                let ok = self.binary(IntOp::Eq, 64, &err, 0);
                let block = self.fresh();
                self.branch(&ok, &block[1..], &label(failure));
                self.block(&block[1..]);
                self.payload(dest, result)?;
                self.jump(&label(success));
            }
        }
        Ok(())
    }
}

pub enum Lowering<'a> {
    Direct,
    Mlir(&'a Sources),
}

pub fn emit(program: &Program) -> Result<String, String> {
    Ok(generate(program, Lowering::Direct)?.support)
}

pub fn mlir(program: &Program, sources: &Sources) -> Result<String, String> {
    Ok(generate(program, Lowering::Mlir(sources))?
        .application
        .unwrap())
}

struct Output {
    application: Option<String>,
    support: String,
}

fn generate(program: &Program, lowering: Lowering<'_>) -> Result<Output, String> {
    if !matches!(current().backend, Backend::Darwin | Backend::Thumb) {
        return Err(format!(
            "LLVM lowering is unavailable for {}",
            current().name
        ));
    }
    let entry = program.command.ok_or(crate::compiler::ENTRY_ERROR)?;
    let used = crate::host::reachable(program, entry)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut module = Module::default();
    let board = current().backend == Backend::Thumb;
    let use_mlir = matches!(lowering, Lowering::Mlir(_));
    if let Lowering::Mlir(sources) = lowering {
        module.app = Some(mlir::Application::new(program, &used, sources));
        if board {
            module.reserve = frames::peak(program, entry, |p, i, called| {
                frames::frame(&p.bodies[i]).saturating_add(called)
            });
        }
    }
    if !board {
        module.host = crate::host::host_plan(program, &used);
        let serving = module.host.names.contains("NetAccept");
        let peak = frames::peak(program, entry, |p, i, called| {
            frames::frame(&p.bodies[i]).saturating_add(called)
        });
        if peak > 1024 * 1024 || serving {
            module.reserve = peak;
        }
        if module.reserve != 0 || module.host.network {
            module
                .declarations
                .insert("@next_frame = thread_local global ptr null".to_string());
        }
        if module.reserve != 0 {
            let linkage = if use_mlir { "" } else { "internal " };
            module.declarations.insert(format!(
                "@arrays = {linkage}thread_local global [{peak} x i8] zeroinitializer, align 8"
            ));
        }
    }
    for &i in &used {
        let sig = &program.signatures[i];
        if board && crate::host::line(sig, &program.aliases.visibility) {
            if let Some(app) = &mut module.app {
                app.declarations
                    .insert(format!("func.func private @f{i}({})", mlir::ptrs(7)));
            }
            continue;
        }

        Function::new(&mut module, program, i)
            .lower(i)
            .map_err(|e| format!("{}: {e}", sig.name))?;
    }
    let triple = if board {
        "thumbv6m-none-eabi"
    } else {
        current().name
    };
    let application = module
        .app
        .take()
        .map(|app| app.render(triple, std::mem::take(&mut module.strings)));
    if board {
        module
            .definitions
            .push_str(&thumb::startup(program, entry, use_mlir)?);
    } else {
        Function::new(&mut module, program, entry).main(entry, &used)?;
    }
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
    Ok(Output {
        application,
        support: ir,
    })
}

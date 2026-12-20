use super::*;

// Only the launcher and ABI adapters live in the companion LLVM module.
// Application functions and all of their control flow belong to this module.
#[derive(Default)]
pub(super) struct Application {
    locations: String,
    pub declarations: BTreeSet<String>,
    pub functions: String,
    pub tail: BTreeSet<usize>,
}

pub(super) fn ptrs(count: usize) -> String {
    vec!["!llvm.ptr"; count].join(", ")
}

impl Application {
    pub fn new(program: &Program, used: &BTreeSet<usize>, sources: &Sources) -> Self {
        let files = sources
            .diagnostic_sources()
            .map(|(path, text, base)| {
                let mut name = String::new();
                for byte in path.as_os_str().as_encoded_bytes() {
                    match byte {
                        b' '..=b'~' if !matches!(byte, b'"' | b'\\') => name.push(*byte as char),
                        _ => write!(name, "\\{byte:02X}").unwrap(),
                    }
                }
                (
                    name,
                    codespan_reporting::files::line_starts(text).collect::<Vec<_>>(),
                    base,
                )
            })
            .collect::<Vec<_>>();
        let mut app = Self::default();
        let mut emitted = BTreeSet::new();
        let mut record = |span: &Span| {
            if !emitted.insert(span.start) {
                return;
            }
            let i = files.partition_point(|(_, _, base)| *base <= span.start) - 1;
            let (path, lines, base) = &files[i];
            let original = sources.original_span(i, span.start - base..span.end - base);
            let line = lines.partition_point(|&offset| offset <= original.start);
            let column = original.start - lines[line - 1] + 1;
            writeln!(
                app.locations,
                "#site{} = loc(\"{path}\":{line}:{column})",
                span.start
            )
            .unwrap();
        };
        for &i in used {
            let body = &program.bodies[i];
            record(&program.signatures[i].span);
            for (_, block) in body.blocks.iter() {
                for inst in &block.instructions {
                    record(&body.sites[inst.site]);
                    if let Op::Call(Target::Tail(next), ..) = inst.op {
                        app.tail.extend([i, next]);
                    }
                }
                record(&body.sites[block.site]);
            }
        }
        app
    }

    pub fn render(self, triple: &str, strings: BTreeMap<Vec<u8>, usize>) -> String {
        let mut ir = self.locations;
        writeln!(
            ir,
            "module attributes {{llvm.target_triple = \"{triple}\"}} {{"
        )
        .unwrap();
        for (bytes, id) in strings {
            write!(ir, "  llvm.mlir.global private constant @str{id}(\"").unwrap();
            for byte in bytes {
                write!(ir, "\\{byte:02X}").unwrap();
            }
            ir.push_str("\\00\")\n");
        }
        for decl in self.declarations {
            writeln!(ir, "  {decl}").unwrap();
        }
        ir.push_str(&self.functions);
        ir.push_str("}\n");
        ir
    }
}

impl Function<'_> {
    pub(super) fn app_decl(&mut self, decl: impl Into<String>) {
        self.module
            .app
            .as_mut()
            .unwrap()
            .declarations
            .insert(decl.into());
    }

    pub(super) fn abi_function(&mut self, symbol: &str, count: usize) {
        if self.mlir() {
            self.app_decl(format!("llvm.func {symbol}({})", ptrs(count)));
        }
    }

    pub(super) fn finish_function(self, i: usize, params: &[String]) {
        if let Some(app) = &mut self.module.app {
            let dialect = if app.tail.contains(&i) {
                "llvm"
            } else {
                "func"
            };
            let args = params
                .iter()
                .map(|p| format!("{p}: !llvm.ptr"))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                app.functions,
                "  {dialect}.func @f{i}({args}) {{\n{}{}  }} loc(#site{})",
                self.allocas, self.code, self.program.signatures[i].span.start
            )
            .unwrap();
            self.module.declarations.insert(format!(
                "declare void @f{i}({})",
                vec!["ptr"; params.len()].join(", ")
            ));
        } else {
            self.finish(&format!("internal void @f{i}({})", arguments(params)));
        }
    }

    pub(super) fn invoke(
        &mut self,
        symbol: &str,
        args: &[String],
        target: Option<usize>,
        tail: bool,
    ) {
        let kind = if tail { "musttail " } else { "" };
        if let Some(app) = &self.module.app {
            let dialect = if target.is_some_and(|id| !app.tail.contains(&id)) {
                "func"
            } else {
                "llvm"
            };
            let indirect = if symbol.starts_with('%') {
                "!llvm.ptr, "
            } else {
                ""
            };
            let params = args
                .iter()
                .map(|a| self.operand(a, "!llvm.ptr"))
                .collect::<Vec<_>>();
            self.emit(format!(
                "{dialect}.call {kind}{symbol}({}) : {indirect}({}) -> ()",
                params.join(", "),
                ptrs(params.len())
            ));
        } else {
            self.emit(format!("{kind}call void {symbol}({})", arguments(args)));
        }
    }

    pub(super) fn ret(&mut self) {
        let op = match &self.module.app {
            Some(app) if app.tail.contains(&self.id) => "llvm.return",
            Some(_) => "func.return",
            None => "ret void",
        };
        self.emit(op);
    }

    pub(super) fn frame_start(&mut self, bytes: usize) {
        if !self.mlir() {
            writeln!(self.allocas,"  %base = load ptr, ptr @next_frame\n  %initial = icmp eq ptr %base, null\n  %frame = select i1 %initial, ptr @arrays, ptr %base\n  %next = getelementptr i8, ptr %frame, i64 {bytes}\n  store ptr %next, ptr @next_frame").unwrap();
            return;
        }
        let tls = if current().backend == Backend::Thumb {
            ""
        } else {
            "thread_local "
        };
        self.app_decl(format!(
            "llvm.mlir.global external {tls}@next_frame() : !llvm.ptr"
        ));
        self.app_decl(format!(
            "llvm.mlir.global external {tls}@arrays() : !llvm.array<{} x i8>",
            self.module.reserve
        ));
        writeln!(
            self.allocas,
            "  %cursor = llvm.mlir.addressof @next_frame : !llvm.ptr
  %arrays = llvm.mlir.addressof @arrays : !llvm.ptr
  %base = llvm.load %cursor : !llvm.ptr -> !llvm.ptr
  %null = llvm.mlir.zero : !llvm.ptr
  %initial = llvm.icmp \"eq\" %base, %null : !llvm.ptr
  %frame = llvm.select %initial, %arrays, %base : i1, !llvm.ptr
  %next = llvm.getelementptr %frame[{bytes}] : (!llvm.ptr) -> !llvm.ptr, i8
  llvm.store %next, %cursor : !llvm.ptr, !llvm.ptr"
        )
        .unwrap();
    }

    pub(super) fn frame_end(&mut self) {
        if self.mlir() {
            self.emit("llvm.store %frame, %cursor : !llvm.ptr, !llvm.ptr");
        } else {
            self.emit("store ptr %frame, ptr @next_frame");
        }
    }
}

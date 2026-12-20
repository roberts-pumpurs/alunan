use super::*;

pub(super) fn arguments(args: &[String]) -> String {
    args.iter()
        .map(|x| format!("ptr {x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Function<'_> {
    pub(super) fn call(
        &mut self,
        target: &Target,
        args: &[LocalId],
        out: String,
    ) -> Result<(), String> {
        let mut params = vec![out];
        let function = match target {
            Target::Function(c) => format!("@f{}", c.function),
            Target::Operation {
                provider: p, slot, ..
            } => {
                let table = format!("%{}", provider(*p));
                params.push(self.deref(&table, 2 * slot));
                self.deref(&table, 2 * slot + 1)
            }
            Target::Tail(_) => return Err("LLVM tail call requires loop lowering".into()),
            Target::Abstract(_) => return Err("unresolved method in checked body".into()),
        };
        params.extend(args.iter().map(|&x| self.ptr(x)));
        if let Target::Function(c) = target {
            params.extend(c.providers.iter().map(|&p| format!("%{}", provider(p))));
        }
        self.emit(format!("call void {function}({})", arguments(&params)));
        Ok(())
    }

    fn install(&mut self) {
        for (slot, h) in self.body.installations.iter().enumerate() {
            let table = format!("%h{slot}");
            for (method, c) in h.methods.iter().enumerate() {
                let sig = &self.program.signatures[c.function];
                let captures = h.captures.len();
                let bound = if self.program.interfaces[h.service].callback {
                    captures
                } else {
                    0
                };
                let id = adapter(c.function, bound);
                let mut fields = h.captures.iter().map(|&x| self.ptr(x)).collect::<Vec<_>>();
                fields.extend(c.providers.iter().map(|&p| format!("%{}", provider(p))));
                let env = if fields.is_empty() {
                    "null".into()
                } else {
                    self.alloca(8 * fields.len())
                };
                for (n, p) in fields.iter().enumerate() {
                    self.put_ptr(&env, n, p);
                }
                self.put_ptr(&table, 2 * method, &env);
                self.put_ptr(&table, 2 * method + 1, &format!("@method{id}"));
                // Named functions keep their ordinary calling convention. The adapter
                // closes over bound arguments and the services at the installation site.
                let mut params = vec!["%out".to_string(), "%env".to_string()];
                let mut call = vec!["%out".to_string()];
                let mut code = String::new();
                for n in 0..fields.len() {
                    writeln!(code,"  %p{n} = getelementptr i64, ptr %env, i64 {n}\n  %w{n} = load i64, ptr %p{n}\n  %e{n} = inttoptr i64 %w{n} to ptr").unwrap();
                }
                call.extend((0..captures).map(|n| format!("%e{n}")));
                params.extend((bound..sig.params.len()).map(|n| format!("%a{n}")));
                call.extend_from_slice(&params[2..]);
                call.extend((captures..fields.len()).map(|n| format!("%e{n}")));
                self.declare(format!("define internal void @method{id}({}) {{\n{code}  call void @f{}({})\n  ret void\n}}",arguments(&params),c.function,arguments(&call)));
            }
        }
    }

    pub(super) fn lower(mut self, i: usize) -> Result<(), String> {
        let sig = &self.program.signatures[i];
        let captures = sig.captures.len();
        let count = captures + sig.params.len();
        let mut params = vec!["%out".into()];
        params.extend((0..count).map(|n| format!("%arg{n}")));
        params.extend(services(sig).enumerate().map(|(n, _)| format!("%s{n}")));
        let signature = format!("internal void @f{i}({})", arguments(&params));
        if host_adapter(sig, self.program) {
            use crate::host;
            let name = match sig.name.as_str() {
                host::SERVE => "serve",
                host::PARALLEL if self.module.host.network => "net_parallel_run",
                host::PARALLEL => "parallel",
                host::CONNECTION_RESULTS | host::RESOLVED_RESULTS => {
                    let service = sig.callbacks[0].service;
                    let result = self.program.interfaces[service].operations[0].result;
                    match (
                        sig.name.as_str() == host::CONNECTION_RESULTS,
                        matches!(result, Ty::Union(_)),
                    ) {
                        (true, true) => "connect_union",
                        (true, false) => "connect",
                        (false, true) => "resolve_union",
                        (false, false) => "resolve",
                    }
                }
                _ => return Err(format!("unknown host adapter {}", sig.name)),
            };
            self.runtime(
                name,
                &["%out".into(), format!("%s{}", services(sig).count() - 1)],
            );
            self.emit("ret void");
            self.finish(&signature);
            return Ok(());
        }
        let frame = if self.module.reserve != 0 || current().backend == Backend::Thumb {
            frames::frame(self.body)
        } else {
            0
        };
        if frame != 0 {
            writeln!(self.allocas,"  %base = load ptr, ptr @next_frame\n  %initial = icmp eq ptr %base, null\n  %frame = select i1 %initial, ptr @arrays, ptr %base\n  %next = getelementptr i8, ptr %frame, i64 {frame}\n  store ptr %next, ptr @next_frame").unwrap();
        }
        for (n, (x, l)) in self.body.locals.iter().enumerate() {
            let p = self.ptr(x);
            if n < captures || (n < count && matches!(l.0, Ty::Buffer(_))) {
                self.emit(format!("{p} = getelementptr i8, ptr %arg{n}, i64 0"));
            } else if let Some(&r) = self.body.borrowed_buffers.get(x) {
                self.emit(format!(
                    "{p} = getelementptr i64, ptr {}, i64 1",
                    self.ptr(r)
                ));
            } else {
                let words = self.words(l.0);
                writeln!(self.allocas, "  {p} = alloca i64, i64 {words}, align 8").unwrap();
                if n < count {
                    self.copy(&p, &format!("%arg{n}"), words);
                }
            }
        }
        for (slot, h) in self.body.installations.iter().enumerate() {
            writeln!(
                self.allocas,
                "  %h{slot} = alloca i64, i64 {}, align 8",
                h.methods.len() * 2
            )
            .unwrap();
        }
        self.install();
        self.emit(format!("br label %{}", label(self.body.entry)));
        for (id, b) in self.body.blocks.iter() {
            self.emit(format!("{}:", label(id)));
            let mut tail = false;
            for inst in &b.instructions {
                if let Op::Call(Target::Tail(next), args, _) = &inst.op {
                    if frame != 0 {
                        self.emit("store ptr %frame, ptr @next_frame");
                    }
                    for (n, x) in args.iter().enumerate() {
                        self.copy(&format!("%arg{n}"), &self.ptr(*x), self.words(self.ty(*x)));
                    }
                    self.emit(format!(
                        "musttail call void @f{next}({})",
                        arguments(&params)
                    ));
                    self.emit("ret void");
                    tail = true;
                } else if let Op::Call(
                    Target::Operation {
                        provider: Provider::Parameter(s),
                        ..
                    },
                    args,
                    _,
                ) = &inst.op
                    && crate::host::trusted(sig, &self.program.aliases.visibility)
                    && *s + 1 == services(sig).count()
                {
                    let name = match sig.name.as_str() {
                        crate::host::SPLIT => "split_workers",
                        crate::host::PARTITION => "partition_workers",
                        crate::host::CONSUME => "consume_worker",
                        crate::host::MUTATE => "mutate_worker",
                        crate::host::CUT => "cut_workers",
                        _ => return Err(format!("unknown worker scope {}", sig.name)),
                    };
                    let mut inputs = vec![self.ptr(inst.dest), format!("%s{s}")];
                    inputs.extend(args.iter().map(|&x| self.ptr(x)));
                    if sig.name == crate::host::CUT {
                        inputs.push("%v1".into())
                    }
                    self.runtime(name, &inputs);
                } else {
                    self.instruction(inst)?;
                }
            }
            if tail {
                continue;
            }
            if frame != 0 && matches!(b.exit, Exit::Return(_)) {
                self.emit("store ptr %frame, ptr @next_frame");
            }
            self.exit(&b.exit, sig.result)?;
        }
        self.finish(&signature);
        Ok(())
    }
}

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
        let id = match target {
            Target::Function(c) => Some(c.function),
            _ => None,
        };
        self.invoke(&function, &params, id, false);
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
                self.abi_function(&format!("@method{id}"), params.len());
                let linkage = if self.mlir() { "" } else { "internal " };
                self.declare(format!("define {linkage}void @method{id}({}) {{\n{code}  call void @f{}({})\n  ret void\n}}",arguments(&params),c.function,arguments(&call)));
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
            let last = services(sig).count() - 1;
            let mut args = vec!["%out".into()];
            if sig.name == host::SERVE {
                args.push(format!("%s{}", last - 1));
            }
            args.push(format!("%s{last}"));
            self.runtime(name, &args);
            self.ret();
            self.finish_function(i, &params);
            return Ok(());
        }
        let frame = if self.module.reserve != 0 || current().backend == Backend::Thumb {
            frames::frame(self.body)
        } else {
            0
        };
        if frame != 0 {
            self.frame_start(frame);
        }
        for (n, (x, l)) in self.body.locals.iter().enumerate() {
            let p = self.ptr(x);
            if n < captures || (n < count && matches!(l.0, Ty::Buffer(_))) {
                if self.mlir() {
                    self.emit(format!(
                        "{p} = llvm.getelementptr %arg{n}[0] : (!llvm.ptr) -> !llvm.ptr, i8"
                    ));
                } else {
                    self.emit(format!("{p} = getelementptr i8, ptr %arg{n}, i64 0"));
                }
            } else if let Some(&r) = self.body.borrowed_buffers.get(x) {
                let base = self.ptr(r);
                if self.mlir() {
                    self.emit(format!(
                        "{p} = llvm.getelementptr {base}[1] : (!llvm.ptr) -> !llvm.ptr, i64"
                    ));
                } else {
                    self.emit(format!("{p} = getelementptr i64, ptr {base}, i64 1"));
                }
            } else {
                let words = self.words(l.0);
                self.alloc(&p, "i64", words);
                if n < count {
                    self.copy(&p, &format!("%arg{n}"), words);
                }
            }
        }
        for (slot, h) in self.body.installations.iter().enumerate() {
            self.alloc(&format!("%h{slot}"), "i64", h.methods.len() * 2);
        }
        self.install();
        self.jump(&label(self.body.entry));
        for (id, b) in self.body.blocks.iter() {
            self.block(&label(id));
            let mut tail = false;
            for inst in &b.instructions {
                self.location = self
                    .module
                    .app
                    .as_ref()
                    .map(|_| self.body.sites[inst.site].start);
                if let Op::Call(Target::Tail(next), args, _) = &inst.op {
                    if frame != 0 {
                        self.frame_end();
                    }
                    for (n, x) in args.iter().enumerate() {
                        self.copy(&format!("%arg{n}"), &self.ptr(*x), self.words(self.ty(*x)));
                    }
                    self.invoke(&format!("@f{next}"), &params, Some(*next), true);
                    self.ret();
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
            self.location = self
                .module
                .app
                .as_ref()
                .map(|_| self.body.sites[b.site].start);
            if frame != 0 && matches!(b.exit, Exit::Return(_)) {
                self.frame_end();
            }
            self.exit(&b.exit, sig.result)?;
        }
        self.finish_function(i, &params);
        Ok(())
    }
}

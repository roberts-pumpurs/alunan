use super::*;

impl Module {
    // Network I/O waits on both readiness and cancellation. The same binding
    // must apply to a direct instruction and to a service table entry.
    pub(super) fn adapter(&self, name: &str) -> String {
        let local = match name {
            "read_input" => "read",
            "Stdout_line" => "stdout_line",
            "Stderr_line" => "stderr_line",
            "Stdout_write" => "stdout_write",
            "Stderr_write" => "stderr_write",
            "Stdout_writeWhenReady"
            | "Stderr_writeWhenReady"
            | "Threads_post"
            | "Threads_receiveWord"
            | "Threads_count"
            | "Threads_stopping" => name,
            _ => return name.to_owned(),
        };
        if self.host.network {
            format!("net_{name}")
        } else {
            local.to_owned()
        }
    }
}

impl Function<'_> {
    pub(super) fn stdio(&mut self, out: String, name: &str, x: LocalId) {
        self.runtime(
            &self.module.adapter(name),
            &[out, "null".into(), self.ptr(x)],
        );
    }

    fn configure(&mut self, i: usize, used: &BTreeSet<usize>) -> Vec<&'static str> {
        let sig = &self.program.signatures[i];
        let host = &self.module.host;
        let network = host.network;
        let uses = |s: &str| {
            host.actions
                .values()
                .chain(host.bindings.values())
                .any(|&entry| entry == s)
        };

        let one = uses("consume_worker") || uses("mutate_worker");
        let split = uses("split_workers") || uses("partition_workers") || uses("cut_workers");
        let parallel = uses("run_parallel");
        let threads = if split || parallel && !network {
            2
        } else {
            usize::from(one)
        };
        let shared = host.names.contains("SharedRead");
        let transfer = host.names.contains("HandleExport");
        let stop = one || split || shared || uses("FsInspect_beginTree");
        let capture = if uses("Spawn_capturePair") {
            2
        } else {
            usize::from(uses("Spawn_capture"))
        };
        let mut providers = Vec::new();
        if ["FsOpenWrite", "FsList", "FsInspect"]
            .iter()
            .any(|name| host.names.contains(name))
        {
            providers.push("managed");
        }
        if stop || transfer || host.names.contains("Spawn") || threads != 0 {
            providers.push("platform");
        }
        if network {
            providers.push("network");
        }
        for (member, family, _) in self.program.aliases.enums() {
            if let Some(name) = family.strip_prefix(crate::host::PREFIX) {
                self.module
                    .declarations
                    .insert(format!("@alu_tag_{name} = constant i64 {}", member.tag()));
            }
        }
        let task = crate::host::task_outputs(self.program, used.iter().copied());
        for (flag, v) in [
            (
                "system_allocator",
                sig.params
                    .iter()
                    .any(|(_, ty)| matches!(ty, Ty::Allocator(_))),
            ),
            ("managed_publish", host.names.contains("FsOpenWrite")),
            ("managed_list", host.names.contains("FsList")),
            ("managed_walk", host.names.contains("FsInspect")),
            ("platform_stop", stop),
            ("platform_shared", shared),
            ("platform_transfer", transfer),
            ("platform_spawn", uses("Spawn_run")),
            ("net_parallel", parallel),
            ("net_connect", host.names.contains("NetConnect")),
            ("net_resolve", host.names.contains("Resolve")),
            ("net_listen", host.names.contains("NetAccept")),
            ("net_stdin", host.names.contains("Stdin")),
            ("net_stdout", host.names.contains("Stdout")),
            ("net_stderr", host.names.contains("Stderr")),
            ("net_task_stdout", task.contains("Stdout")),
            ("net_task_stderr", task.contains("Stderr")),
        ] {
            self.module
                .declarations
                .insert(format!("@alu_{flag} = constant i64 {}", u8::from(v)));
        }
        self.module
            .declarations
            .insert(format!("@alu_platform_capture = constant i64 {capture}"));
        self.module
            .declarations
            .insert(format!("@alu_platform_threads = constant i64 {threads}"));
        if network {
            let slots = outbound_slots(self.program, i);
            self.declare(format!(
                "@alu_net_frame_bytes = constant i64 {}",
                self.module.reserve
            ));
            self.declare(format!(
                "@alu_net_outbound_streams = constant i64 {}",
                slots.thread
            ));
            self.declare(format!(
                "@alu_net_task_streams = constant i64 {}",
                slots.task
            ));
            self.declare(format!(
                "@outgoing = thread_local global [{} x i8] zeroinitializer, align 8",
                16432 * slots.thread
            ));
        }
        providers
    }
    fn streams(&mut self, sig: &Signature, managed: bool) {
        let network = self.module.host.network;
        let has = |s: &str| self.module.host.names.contains(s);
        let transfer = has("HandleExport");
        let output = has("Stdout") || has("Stderr");
        let mask =
            u8::from(has("Stdin")) + 2 * u8::from(has("Stdout")) + 4 * u8::from(has("Stderr"));
        if output && !network {
            self.declare("declare ptr @signal(i32, ptr)");
            let previous = self.value("call ptr @signal(i32 13, ptr inttoptr (i64 1 to ptr))");
            let failed = self.value(format!("icmp eq ptr {previous}, inttoptr (i64 -1 to ptr)"));
            self.emit(format!("br i1 {failed}, label %signal_error, label %start\nsignal_error:\n  ret i32 2\nstart:"));
        }
        if mask != 0
            && !network
            && (managed
                || transfer
                || sig.params.iter().any(|(_, t)| {
                    matches!(t, Ty::AppendDir(_)) && crate::host::native(self.program)
                }))
        {
            let bits = self.alloca(8);
            self.emit(format!("store i64 {mask}, ptr {bits}"));
            let bound = self.alloca(8);
            self.runtime("bind_stdio", &[bound.clone(), bits]);
            let ok = self.value(format!("load i64, ptr {bound}"));
            let ok = self.value(format!("icmp eq i64 {ok}, 0"));
            self.emit(format!("br i1 {ok}, label %streams_ok, label %streams_failed\nstreams_failed:\n  ret i32 2\nstreams_ok:"));
        }
    }
    fn service_arguments(&mut self, sig: &Signature, args: &mut Vec<String>) {
        for (id, service) in services(sig).zip(&self.program.services) {
            if let HostService::Request(error) = service {
                // A standalone launch supplies no external publisher. The operation
                // returns its declared refusal, as in the interpreter.
                let table = self.alloca(16);
                let name = format!("@request{id}");
                let tag = u64::from(error.tag()) << 16;
                self.declare(format!("define internal void {name}(ptr %out, ptr %ctx, ptr %cap, ptr %key, ptr %data) {{\n  store i64 {tag}, ptr %out\n  %value = getelementptr i64, ptr %out, i64 1\n  store i64 0, ptr %value\n  ret void\n}}"));
                self.clear(&table, 1);
                self.put_ptr(&table, 1, &name);
                args.push(table);
                continue;
            }
            let ops = &self.program.interfaces[id].operations;
            let table = self.alloca(16 * ops.len());
            self.clear(&table, 2 * ops.len());
            for (slot, op) in ops.iter().enumerate() {
                if let Some(name) = self.module.host.bindings.get(&(id, slot)) {
                    let name = self.module.adapter(name);
                    let symbol = self.runtime_symbol(&name, 2 + op.params.len());
                    self.put_ptr(&table, 2 * slot + 1, &symbol);
                }
            }
            args.push(table);
        }
    }

    pub(super) fn main(mut self, i: usize, used: &BTreeSet<usize>) -> Result<(), String> {
        let sig = &self.program.signatures[i];
        let providers = self.configure(i, used);
        self.streams(sig, providers.contains(&"managed"));
        let out = self.alloca(8);
        let mut args = vec![out.clone()];
        let mut dirs = Vec::new();
        for &(_, ty) in &sig.params {
            let p = match ty {
                Ty::Arguments => {
                    let p = self.alloca(16);
                    self.put_ptr(&p, 0, "%argv");
                    let n = self.addr(&p, 1);
                    self.emit(format!(
                        "%count = zext i32 %argc to i64\n  store i64 %count, ptr {n}"
                    ));
                    p
                }
                Ty::AppendFile(_) | Ty::Capability(..) if crate::host::native(self.program) => {
                    return Err(
                        "native provider needs an explicit launch adapter for file capabilities"
                            .into(),
                    );
                }
                Ty::AppendDir(_) if !crate::host::native(self.program) => {
                    let p = self.alloca(8);
                    self.clear(&p, 1);
                    p
                }
                Ty::AppendFile(_) | Ty::Capability(..) | Ty::Allocator(_) => {
                    let p = self.alloca(8);
                    self.clear(&p, 1);
                    p
                }
                Ty::AppendDir(scope) => {
                    let p = self.directory(scope)?;
                    dirs.push(p.clone());
                    p
                }
                Ty::SelfRef(r, Some(_)) => {
                    let n = self.words(Ty::Record(r));
                    let record = self.alloca(n * 8);
                    self.clear(&record, n);
                    let p = self.alloca(8);
                    self.put_ptr(&p, 0, &record);
                    p
                }
                _ => return Err(format!("unsupported LLVM launch input {ty:?}")),
            };
            args.push(p);
        }
        self.service_arguments(sig, &mut args);
        let check = self.alloca(8);
        for (index, service) in providers.iter().enumerate() {
            self.runtime(&format!("{service}_prepare"), std::slice::from_ref(&check));
            let status = self.value(format!("load i64, ptr {check}"));
            let ok = self.value(format!("icmp eq i64 {status}, 0"));
            self.emit(format!(
                "br i1 {ok}, label %{service}_ok, label %{service}_denied\n{service}_denied:"
            ));
            for ready in providers[..index].iter().rev() {
                self.runtime(&format!("{ready}_finish"), std::slice::from_ref(&check));
            }
            self.close_directories(&dirs, "2");
            self.emit(format!("ret i32 2\n{service}_ok:"));
        }
        self.emit(format!("call void @f{i}({})", arguments(&args)));
        if sig.result == Ty::Never {
            self.emit("unreachable");
        } else {
            let value = self.value(format!("load i64, ptr {out}"));
            let ok = self.value(format!("icmp ult i64 {value}, 256"));
            let code = self.value(format!("trunc i64 {value} to i32"));
            let code = self.value(format!("select i1 {ok}, i32 {code}, i32 2"));
            let mut code = code;
            for service in providers.iter().rev() {
                self.runtime(&format!("{service}_finish"), std::slice::from_ref(&check));
                let status = self.value(format!("load i64, ptr {check}"));
                let ok = self.value(format!("icmp eq i64 {status}, 0"));
                code = self.value(format!("select i1 {ok}, i32 {code}, i32 2"));
            }
            let code = self.close_directories(&dirs, &code);
            self.emit(format!("ret i32 {code}"));
        }
        self.finish("i32 @main(i32 %argc, ptr %argv)");
        Ok(())
    }
}

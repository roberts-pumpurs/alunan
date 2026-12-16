//! Built-in providers are identified by their declaration spans in the
//! compiler-supplied module. A user service of the same name is ordinary.
use crate::{
    compiler::Program,
    data::*,
    effects::{Effect, HostService, Provider},
};
use std::collections::BTreeSet;

pub mod linked;
pub mod wasi;

pub const PREFIX: &str = "zzAluHost";
pub const SERVE: &str = "zzAluHostServe";
pub const CONNECT: &str = "zzAluHostWithConnection";
pub const STREAM: &str = "zzAluHostTcpStream";
pub const SENSOR: &str = "zzAluHostSensorPort";
pub const LAMP: &str = "zzAluHostLamp";
pub const EVENTS: &str = "zzAluHostEvents";
pub const IRQ0: &str = "zzAluHostIrq0";
pub const LINE: &str = "zzAluHostWithLine";
pub const PARALLEL: &str = "zzAluHostParallel";
const INTERFACES: &str = concat!(include_str!("services.alu"), include_str!("chip_a.alu"));
pub fn chip_service(service: &str) -> bool {
    matches!(
        name(service),
        "ProbeRead" | "ProbeWrite" | "LampWrite" | "EventsQuery" | "OverrunAck" | "LineConfigure"
    )
}
pub fn declarations(items: &BTreeSet<String>) -> Result<String, String> {
    let mut result = String::new();
    if items.contains("PathPolicy") {
        result.push_str("trait PathPolicy { const pattern: Bytes }\n");
    }
    if items.contains("SyncError") || items.contains("FsSync") {
        result.push_str("enum SyncError { Failed }\n");
    }
    if ["OpenError", "CloseError", "ReadDir", "AppendDir"]
        .iter()
        .any(|name| items.contains(*name))
    {
        result.push_str(include_str!("files.alu"));
    }
    if items
        .iter()
        .any(|s| s.starts_with("zzAluHostNet") || matches!(s.as_str(), STREAM | SERVE | CONNECT))
    {
        result.push_str(include_str!("stream.alu"));
    }
    for service in INTERFACES.split_inclusive("\n}\n") {
        let name = service
            .split_whitespace()
            .nth(1)
            .ok_or("missing service name")?;
        if items.contains(name)
            || name == EVENTS
                && (items.contains(LINE)
                    || items.contains("zzAluHostEventsQuery")
                    || items.contains("zzAluHostOverrunAck"))
            || name == IRQ0 && (items.contains(LINE) || items.contains("zzAluHostLineConfigure"))
            || name == LAMP && items.contains("zzAluHostLampWrite")
            || name == "zzAluHostRandomError" && items.contains("zzAluHostEntropy")
            || name == "zzAluHostWallInstant" && items.contains("zzAluHostWallNow")
            || name == "zzAluHostMark" && items.contains("zzAluHostMonoNow")
            || name == "zzAluHostClockError"
                && (items.contains("zzAluHostMonoNow") || items.contains("zzAluHostWallNow"))
            || name == "zzAluHostNetAccept" && items.contains(SERVE)
            || name == "zzAluHostNetConnect" && items.contains(CONNECT)
            || name == "zzAluHostNetClose" && (items.contains(CONNECT) || items.contains(SERVE))
            || name == "zzAluHostLineConfigure" && items.contains(LINE)
            || name == "zzAluHostThreads" && items.contains(PARALLEL)
        {
            result.push_str(service);
        }
    }
    if items.contains(SERVE) {
        result.push_str(include_str!("serve.alu"));
    }
    if items.contains(CONNECT) {
        result.push_str(include_str!("connect.alu"));
    }
    if items.contains(LINE) {
        result.push_str(include_str!("line.alu"));
    }
    if items.contains(PARALLEL) {
        result.push_str(include_str!("parallel.alu"));
    }
    Ok(result)
}
pub fn device(aliases: &crate::aliases::Aliases, ty: Ty) -> Option<&'static str> {
    let Ty::SelfRef(record, Some(_)) = ty else {
        return None;
    };
    let decl = aliases.records.get(record);
    if !aliases.visibility.toolchain(&decl.span) {
        return None;
    }
    [SENSOR, LAMP, EVENTS, IRQ0]
        .into_iter()
        .find(|&slot| slot == decl.name)
        .map(name)
}

fn launch_resource(program: &Program) -> bool {
    program.command.is_some_and(|i| {
        program.signatures[i].params.iter().any(|(_, ty)| {
            matches!(ty, Ty::AppendDir(scope) if program.aliases.visibility.modular || scope.read_only)
                || device(&program.aliases, *ty).is_some()
        })
    })
}
pub fn native(program: &Program) -> bool {
    launch_resource(program)
        || program
            .services
            .iter()
            .any(|s| matches!(s, HostService::Native))
}
pub fn trusted(sig: &Signature, visibility: &crate::explicit::sources::Visibility) -> bool {
    sig.name == PARALLEL && visibility.toolchain(&sig.span)
}
pub fn line(sig: &Signature, visibility: &crate::explicit::sources::Visibility) -> bool {
    sig.name == LINE && visibility.toolchain(&sig.span)
}
fn directory_policy(program: &Program, scope: crate::adr_0031_grant_identity::FileScope) -> String {
    let policy = scope.policy.name(&program.aliases, &[]);
    if program.aliases.visibility.modular {
        return crate::adr_0067_modules::declaration_name(&policy).to_owned();
    }
    policy
}

pub fn directory_key(
    program: &Program,
    scope: crate::adr_0031_grant_identity::FileScope,
) -> String {
    let mode = if scope.read_only { "READ" } else { "APPEND" };
    let policy = directory_policy(program, scope);
    format!("ALUNAN_DIR_{mode}_{policy}")
}

pub fn validate(program: &Program) -> crate::diagnostic::Result<()> {
    let visibility = &program.aliases.visibility;
    if let Some(main) = program.command
        && native(program)
    {
        let root = &program.signatures[main];
        let mut keys = std::collections::BTreeMap::new();
        let mut devices = std::collections::BTreeMap::new();
        for (name, ty) in &root.params {
            if let Some(slot) = device(&program.aliases, *ty)
                && let Some(first) = devices.insert(slot, name)
            {
                return Err(crate::diagnostic::Error::new(
                    root.span.clone(),
                    format!(
                        "only one {slot} is available, {first} and {name} request the same device"
                    ),
                ));
            }
            if let Ty::AppendDir(scope) = ty {
                let key = directory_key(program, *scope);
                if let Some(first) = keys.insert(key.clone(), name) {
                    return Err(crate::diagnostic::Error::new(
                        root.span.clone(),
                        format!(
                            "ambiguous directory grant: {first} and {name} both request {key}. Use distinct policy names or share one input"
                        ),
                    ));
                }
            }
        }
    }
    for (sig, body) in program.signatures.iter().zip(&program.bodies) {
        for installation in &body.installations {
            let service = &program.interfaces[installation.service];
            if !service.callback
                && service.name.starts_with(PREFIX)
                && visibility.toolchain(&service.operations[0].span)
            {
                return Err(crate::diagnostic::Error::new(
                    installation.span.clone(),
                    "cannot replace a trusted service with a handler",
                ));
            }
        }
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            if let Op::Call(Target::Operation { service, .. }, ..) = &inst.op {
                let svc = &program.interfaces[*service];
                if matches!(name(&svc.name), "NetAccept" | "NetConnect" | "NetClose")
                    && visibility.toolchain(&svc.operations[0].span)
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "socket acquisition and close require serve or withConnection",
                    ));
                }
                if matches!(name(&svc.name), "ProbeRead" | "ProbeWrite")
                    && visibility.toolchain(&svc.operations[0].span)
                    && !visibility.toolchain(&sig.span)
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "use SensorPort.writeRead for a complete controller transaction",
                    ));
                }
                if svc.name == "zzAluHostLineConfigure"
                    && visibility.toolchain(&svc.operations[0].span)
                    && !line(sig, visibility)
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "only the scoped withLine provider can change delivery",
                    ));
                }
            }
            let Op::Call(Target::Function(call), ..) = &inst.op else {
                continue;
            };
            let target = &program.signatures[call.function];
            if line(target, visibility) {
                // withLine takes the configuration provider, then onEvent and take.
                let [_, Provider::Local(slot), _] = call.providers.as_slice() else {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "withLine requires a named interrupt handler",
                    ));
                };
                let callback = &body.installations[*slot];
                let handler = &program.signatures[callback.methods[0].function];
                for effect in &handler.needs {
                    if let Effect::User(index) = *effect {
                        let service = &program.interfaces[index];
                        if chip_service(&service.name)
                            && visibility.toolchain(&service.operations[0].span)
                        {
                            continue;
                        }
                    }
                    return Err(crate::diagnostic::Error::new(
                        callback.span.clone(),
                        "interrupt handler requires a foreground service",
                    )
                    .related(
                        handler.span.clone(),
                        "only admitted chip effects may cross into the interrupt",
                    ));
                }
                continue;
            }
            let serving = target.name == SERVE && visibility.toolchain(&target.span);
            if !serving && !trusted(target, visibility) {
                continue;
            }
            let fail = |msg| crate::diagnostic::Error::new(body.sites[inst.site].clone(), msg);
            let Some(Provider::Local(slot)) = call.providers.last() else {
                return Err(fail(if serving {
                    "serve requires a named connection callback"
                } else {
                    "parallel requires a named worker"
                }));
            };
            if !body.installations[*slot].captures.is_empty() {
                return Err(fail(
                    "workers and concurrent connections require an unbound callback",
                ));
            }
            let entry = body.installations[*slot].methods[0].function;
            let mut pending = vec![entry];
            let mut visited = BTreeSet::new();
            while let Some(i) = pending.pop() {
                if !visited.insert(i) {
                    continue;
                }
                let callee = &program.signatures[i];
                if serving
                    && visibility.toolchain(&callee.span)
                    && matches!(callee.name.as_str(), SERVE | CONNECT)
                {
                    return Err(fail(
                        "a connection callback cannot start another socket scope",
                    ));
                }
                if trusted(callee, visibility) {
                    return Err(fail("a worker cannot start another parallel group"));
                }
                pending.extend(program.bodies[i].callees().map(|(f, _)| f));
            }
            let worker = &program.signatures[entry];
            for effect in &worker.needs {
                let allowed = match *effect {
                    Effect::Stall | Effect::Suspend | Effect::Stdout => true,
                    Effect::User(i) => {
                        let service = &program.interfaces[i];
                        service.name.starts_with(PREFIX)
                            && visibility.toolchain(&service.operations[0].span)
                    }
                    _ => false,
                };
                if !allowed {
                    return Err(fail(
                        "worker cannot share a borrowed handler, allocator, or unverified provider",
                    ));
                }
            }
        }
    }
    Ok(())
}
pub fn name(name: &str) -> &str {
    name.strip_prefix(PREFIX).unwrap_or(name)
}

// A zero callback result means success. The native directory returns
// one plus the declared variant index. Embedded tables use a boolean.
pub fn file_statuses(program: &Program, c: &mut String) {
    if !program.aliases.visibility.modular || !native(program) {
        return;
    }
    for (_, family, variants) in program.aliases.enums() {
        if matches!(family, "OpenError" | "CloseError") {
            for (index, variant) in variants.iter().enumerate() {
                c.push_str(&format!("#define {family}_{variant} {}\n", index + 1));
            }
        }
    }
}

pub fn emit(
    program: &Program,
    entry: usize,
    used: &BTreeSet<usize>,
    c: &mut String,
) -> BTreeSet<(usize, usize)> {
    let mut names = BTreeSet::new();
    let mut bindings = BTreeSet::new();
    for &i in used {
        let sig = &program.signatures[i];
        if program.aliases.visibility.toolchain(&sig.span) {
            match sig.name.as_str() {
                SERVE => {
                    names.insert("NetAccept");
                }
                CONNECT => {
                    names.insert("NetConnect");
                }
                _ => {}
            }
        }
        if trusted(sig, &program.aliases.visibility) {
            names.insert("Parallel");
        }
        for inst in program.bodies[i]
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
        {
            match &inst.op {
                Op::Read(_) => names.insert("Stdin"),
                Op::FileRead(..) => names.insert("FsRead"),
                Op::FileAppend(..) => names.insert("FsAppend"),
                Op::FileAppendSome(..) => names.insert("FsAppendSome"),
                Op::SyncFile(..) => names.insert("FsSync"),
                Op::Call(Target::Operation { service, slot, .. }, ..) => {
                    let s = &program.interfaces[*service];
                    if s.callback || !program.aliases.visibility.toolchain(&s.operations[0].span) {
                        continue;
                    }
                    bindings.insert((*service, *slot));
                    names.insert(name(&s.name))
                }
                _ => continue,
            };
        }
    }
    if crate::adr_0069_compilation_targets::current().backend
        == crate::adr_0069_compilation_targets::Backend::Thumb
    {
        if used
            .iter()
            .any(|&i| line(&program.signatures[i], &program.aliases.visibility))
        {
            c.push_str("\n#define ALU_IRQ\n");
        }
        c.push_str(include_str!("chip_a.c"));
        return bindings;
    }
    // Error tags depend on the enums in the linked program. Use the same
    // declaration and variant indices as the Alunan match expressions.
    for (member, family, variants) in program.aliases.enums() {
        if !matches!(family, "zzAluHostRandomError" | "zzAluHostClockError") {
            continue;
        }
        let family = name(family);
        c.push_str(&format!("\n#define ALU_{family}\n"));
        let tag = member.tag();
        for (index, variant) in variants.iter().enumerate() {
            let constructor = if program.aliases.payload(member, index).is_some() {
                format!(
                    "(n) ((Result){{.error={tag},.variant={},.value=(n)}})",
                    index + 1
                )
            } else {
                format!(" ((Result){{.error={tag},.value={index}}})")
            };
            c.push_str(&format!("#define {family}_{variant}{constructor}\n"));
        }
    }
    for (service, record) in [("WallNow", "WallInstant"), ("MonoNow", "Mark")] {
        if names.contains(service) {
            let id = program
                .aliases
                .record(&format!("{PREFIX}{record}"))
                .unwrap()
                .id;
            c.push_str(&format!(
                "#define {service}Result RecordResult{id}\n\
                 static {service}Result {service}_failed(Result e) {{\n\
                     return ({service}Result){{.error=e.error, .variant=e.variant, .value=e.value}};\n\
                 }}\n"
            ));
        }
    }
    if let crate::adr_0069_compilation_targets::Backend::Wasi(version) =
        crate::adr_0069_compilation_targets::current().backend
    {
        c.push_str(&format!("\n#define VERSION \"{version}\"\n"));
        if version == "0.3.3" {
            c.push_str("#define P3\n");
        }
        if names.contains("Entropy") || names.contains("Stdin") && version == "0.2.12" {
            c.push_str("#define USE_LIST\n");
        }
        c.push_str(include_str!("wasi.c"));
        return bindings;
    }
    let network = names.iter().any(|s| s.starts_with("Net"));
    if network {
        // The shared stdio loops precede the target provider.
        c.insert_str(0, "#define ALU_NETWORK\n");
    }
    for (service, flag) in [
        ("NetAccept", "LISTEN"),
        ("NetConnect", "CONNECT"),
        ("Parallel", "PARALLEL"),
        ("Stdout", "OUTPUT"),
    ] {
        if names.contains(service) {
            c.push_str(&format!("\n#define ALU_{flag}\n"));
        }
    }
    c.push_str(include_str!("native.c"));
    if network {
        let outbound = if names.contains("NetConnect") {
            crate::adr_0039_native_backend::outbound_slots(program, entry)
        } else {
            0
        };
        c.push_str(&format!("\n#define ALU_OUTBOUND_STREAMS {outbound}\n"));
        c.push_str(include_str!("network.c"));
    }
    c.push_str(include_str!("launch.c"));
    if program.command.is_some_and(|i| {
        program.signatures[i]
            .params
            .iter()
            .any(|(_, ty)| matches!(ty, Ty::AppendDir(_)))
    }) {
        // Taking a function's address in a table can keep its imports alive
        // even when the program never calls that slot.
        for (operation, slot, callback) in [
            ("FsRead", "READ", "read_regular"),
            ("FsAppend", "APPEND", "append_regular"),
            ("FsAppendSome", "PREFIX", "append_prefix"),
            ("FsSync", "SYNC", "sync_regular"),
        ] {
            let value = if names.contains(operation) {
                callback
            } else {
                "NULL"
            };
            c.push_str(&format!("#define ALU_FILE_{slot} {value}\n"));
        }
        c.push_str(include_str!("files.c"));
    }
    bindings
}

// Save one predecessor per body. Only diagnostics and explain need
// to reconstruct a source path. Each root points to itself.
struct Calls {
    order: Vec<usize>,
    parent: Vec<Option<usize>>,
}

impl Calls {
    fn walk(program: &Program, roots: impl IntoIterator<Item = usize>) -> Self {
        let mut pending = roots.into_iter().map(|i| (i, i)).collect::<Vec<_>>();
        let mut order = Vec::new();
        let mut parent = vec![None; program.bodies.len()];
        while let Some((i, from)) = pending.pop() {
            if parent[i].is_none() {
                parent[i] = Some(from);
                order.push(i);
                pending.extend(program.bodies[i].callees().map(|(next, _)| (next, i)));
            }
        }
        Self { order, parent }
    }

    fn chain(&self, program: &Program, mut i: usize) -> String {
        let mut names = Vec::new();
        loop {
            names.push(crate::adr_0067_modules::readable(
                &program.signatures[i].name,
            ));
            let from = self.parent[i].unwrap();
            if from == i {
                break;
            }
            i = from;
        }
        names.reverse();
        names.join(" -> ")
    }
}

pub fn reachable(program: &Program, entry: usize) -> Vec<usize> {
    Calls::walk(program, [entry]).order
}

// Check every source body, including dependencies and private helpers.
// Follow calls into bundled code. An import can bring in a file just for
// one type, so unrelated adapters in that file are not roots.
pub fn validate_bindings(
    program: &Program,
    target: crate::adr_0069_compilation_targets::Target,
) -> crate::diagnostic::Result<bool> {
    let roots = program
        .signatures
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, sig)| program.aliases.visibility.package_source(&sig.span))
        .map(|(i, _)| i);
    let calls = Calls::walk(program, roots);
    let mut needs_provider = false;
    for &i in &calls.order {
        for request in requests(program, i) {
            if !request.host {
                continue;
            }
            needs_provider = true;
            if !target.supports(request.service) {
                let chain = calls.chain(program, i);
                return Err(crate::diagnostic::Error::new(
                    request.site.clone(),
                    format!(
                        "{} has no binding for {}\nrequest {chain} -> {}",
                        target.name,
                        request.service,
                        request.operation()
                    ),
                ));
            }
        }
    }
    Ok(needs_provider)
}

struct Request<'a> {
    service: &'a str,
    method: Option<&'a str>,
    site: &'a Span,
    host: bool,
}

impl Request<'_> {
    fn operation(&self) -> String {
        let service = crate::adr_0067_modules::readable(self.service);
        match self.method {
            Some(method) => format!("{service}.{method}"),
            None => service,
        }
    }
}

fn requests(program: &Program, i: usize) -> Vec<Request<'_>> {
    let body = &program.bodies[i];
    let visibility = &program.aliases.visibility;
    let mut result = Vec::new();
    for inst in body.blocks.values().flat_map(|b| &b.instructions) {
        let site = &body.sites[inst.site];
        let (service, method, host) = match &inst.op {
            Op::Read(_) => ("Stdin", Some("read"), true),
            Op::Write(_) => ("Stdout", Some("line"), true),
            Op::FileRead(..) => ("FsRead", None, true),
            Op::FileAppend(..) | Op::FileAppendSome(..) => ("FsAppend", None, true),
            Op::SyncFile(..) => ("FsSync", None, true),
            Op::OpenFile { dir, .. } if body.locals[*dir].0.file_policy().unwrap().read_only => {
                ("FsOpenRead", None, true)
            }
            Op::OpenFile { .. } => ("FsOpenAppend", None, true),
            Op::CloseFile(..) => ("FsClose", None, true),
            // The caller supplies storage. An arena needs no host grant.
            Op::Free { .. } => ("Free", None, false),
            Op::Reset(_) => ("Reset", None, false),
            Op::Concat(..)
            | Op::Append {
                allocator: Some(_), ..
            } => ("Alloc", None, false),
            Op::Call(Target::Operation { service, slot, .. }, ..) => {
                let s = &program.interfaces[*service];
                if s.callback {
                    continue;
                }
                let host = visibility.toolchain(&s.operations[0].span);
                let service = if host { name(&s.name) } else { &s.name };
                (service, Some(s.operations[*slot].name.as_str()), host)
            }
            Op::Call(Target::Function(call), ..) => {
                let sig = &program.signatures[call.function];
                if !visibility.toolchain(&sig.span) {
                    continue;
                }
                match sig.name.as_str() {
                    SERVE | CONNECT => {
                        result.push(Request {
                            service: "NetClose",
                            method: Some("close"),
                            site,
                            host: true,
                        });
                        if sig.name == SERVE {
                            ("NetAccept", Some("next"), true)
                        } else {
                            ("NetConnect", Some("open"), true)
                        }
                    }
                    PARALLEL => ("Threads", Some("parallel"), true),
                    _ => continue,
                }
            }
            _ => continue,
        };
        result.push(Request {
            service,
            method,
            site,
            host,
        });
    }
    result
}

pub fn missing_binding(
    program: &Program,
    main: usize,
    service: &str,
    message: String,
) -> crate::diagnostic::Error {
    let calls = Calls::walk(program, [main]);
    for &i in &calls.order {
        for request in requests(program, i) {
            if request.host && request.service == service {
                let chain = calls.chain(program, i);
                let op = request.operation();
                return crate::diagnostic::Error::new(
                    request.site.clone(),
                    format!("{message}\nrequest {chain} -> {op}"),
                );
            }
        }
    }
    // A declared requirement can exceed the operations in the current body.
    crate::diagnostic::Error::new(program.signatures[main].span.clone(), message)
}

pub fn explain(program: &Program, source: &str, target: &str) -> Result<String, String> {
    use std::fmt::Write;
    let mut out = String::new();
    let main = program.command.ok_or("expected command entry main")?;
    writeln!(
        out,
        "entry main\ntarget {target}\nresult {:?}",
        program.signatures[main].result
    )
    .unwrap();
    for (name, ty) in &program.signatures[main].params {
        match ty {
            Ty::AppendDir(scope) if native(program) => {
                let role = if scope.read_only {
                    "ReadDir"
                } else {
                    "AppendDir"
                };
                let key = directory_key(program, *scope);
                let policy = directory_policy(program, *scope);
                writeln!(
                    out,
                    "launch {name} {role} {key}=managed:<directory> policy={policy} borrowed"
                )
            }
            ty if let Some(slot) = device(&program.aliases, *ty) => {
                writeln!(out, "launch {name} {slot} exclusive borrow")
            }
            Ty::Arguments => writeln!(out, "launch {name} Arguments borrowed"),
            Ty::Allocator(_) => writeln!(out, "launch {name} Allocator exclusive borrow"),
            _ => writeln!(out, "launch {name} {ty:?} borrowed from embedding"),
        }
        .unwrap();
    }
    use crate::adr_0069_compilation_targets::{Backend, current};
    match program.signatures[main].result {
        Ty::Never => writeln!(out, "completion no normal return"),
        result => {
            if result == Ty::Unit {
                writeln!(out, "status Unit maps to 0").unwrap();
            } else {
                writeln!(out, "status Int in 0..=255, otherwise 2").unwrap();
            }
            match current().backend {
                Backend::Wasi(_) => writeln!(
                    out,
                    "completion cli/run success for 0, unit failure otherwise"
                ),
                Backend::Thumb => writeln!(out, "completion virtual Chip A status register"),
                _ => writeln!(
                    out,
                    "completion native status, launch or cleanup failure maps to 2"
                ),
            }
        }
    }
    .unwrap();
    let mut operations = BTreeSet::new();
    let mut local_sites = BTreeSet::new();
    let locate = |span: &Span| {
        program
            .aliases
            .visibility
            .location(span, 1 + source[..span.start].matches('\n').count())
    };
    let calls = Calls::walk(program, [main]);
    for &i in &calls.order {
        let sig = &program.signatures[i];
        let chain = calls.chain(program, i);
        writeln!(out, "reachable {chain} at {}", locate(&sig.span)).unwrap();
        for request in requests(program, i) {
            let op = request.operation();
            let first = if request.host {
                operations.insert(op.clone())
            } else {
                local_sites.insert((i, request.site.start, op.clone()))
            };
            if first {
                writeln!(out, "request {chain} -> {op} at {}", locate(request.site)).unwrap();
            }
        }
    }
    if !operations.is_empty() || launch_resource(program) {
        writeln!(
            out,
            "provider {target} v1 {}",
            crate::adr_0074_trusted_declarations::identity()
        )
        .unwrap();
    }
    if operations.contains("NetConnect.open") {
        let slots = crate::adr_0039_native_backend::outbound_slots(program, main);
        writeln!(out, "outbound TCP slots per thread {slots}").unwrap();
    }
    for op in operations {
        let grant = match op.as_str() {
            "Threads.parallel" => "ALUNAN_THREADS=all",
            "NetAccept.next" => "ALUNAN_LISTEN=IPv4:port",
            "NetConnect.open" => "ALUNAN_CONNECT=IPv4:port",
            "NetReceive.read" | "NetReceive.wait" | "NetSend.write" | "NetClose.close" => {
                "scoped TcpStream loan"
            }
            n if chip_service(n.split('.').next().unwrap()) => "virtual Chip A, fixed register",
            _ => "launcher or explicit provider",
        };
        writeln!(out, "binding {op}  {grant}").unwrap();
    }
    Ok(out)
}

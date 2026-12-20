//! Built-in providers are identified by their declaration spans in the
//! compiler-supplied module. A user service of the same name is ordinary.
use crate::{
    compiler::Program,
    data::*,
    effects::{Effect, HostService, Provider},
};
use std::collections::{BTreeMap, BTreeSet};

mod bindings;
pub mod linked;
pub mod wasi;

pub const PREFIX: &str = "zzAluHost";
pub const SERVE: &str = "zzAluHostWithConnections";
pub const CONNECTION_RESULTS: &str = "zzAluHostConnectionResults";
pub const RESOLVED_RESULTS: &str = "zzAluHostResolvedConnectionResults";
pub const RESOLVED_CONNECT: &str = "zzAluHostWithResolvedConnection";
pub const RESOLVED_CONNECT_TO: &str = "zzAluHostWithResolvedConnectionTo";
pub const CONNECT: &str = "zzAluHostWithConnection";
const CONNECT_SCOPES: &[&str] = &[CONNECT, RESOLVED_CONNECT, RESOLVED_CONNECT_TO];
pub const STREAM: &str = "zzAluHostTcpStream";
pub const SENSOR: &str = "zzAluHostSensorPort";
pub const LAMP: &str = "zzAluHostLamp";
pub const EVENTS: &str = "zzAluHostEvents";
pub const IRQ0: &str = "zzAluHostIrq0";
pub const LINE: &str = "zzAluHostWithLine";
pub const EXCHANGE_LOOPBACK: &str = "zzAluHostExchangeLoopback";
fn loopback_service(symbol: &str) -> bool {
    symbol
        .strip_prefix(PREFIX)
        .is_some_and(|s| bindings::LOOPBACK.iter().any(|b| b.service == s))
}
fn stream_service(symbol: &str) -> bool {
    matches!(
        symbol,
        "zzAluHostNetAccept"
            | "zzAluHostNetConnect"
            | "zzAluHostNetReceive"
            | "zzAluHostNetSend"
            | "zzAluHostNetClose"
    )
}
pub const READ_PREOPENED: &str = "zzAluHostReadPreopened";
pub const READ_TRANSFERRED: &str = "zzAluHostReadTransferred";
const TRANSFER: &[(&str, &str)] = &[
    ("HandleImport", "acceptRead"),
    ("SocketPair", "local"),
    ("NetSend", "sendHandle"),
    ("NetReceive", "receiveHandle"),
    ("HandleClose", "releasePair"),
    ("FsRead", "readReceived"),
    ("FsClose", "closeReceived"),
];
fn transfer_service(symbol: &str) -> bool {
    matches!(
        symbol,
        "zzAluHostHandleExport"
            | "zzAluHostHandleImport"
            | "zzAluHostSocketPair"
            | "zzAluHostHandleClose"
            | "zzAluHostFsRead"
    )
}
pub const REPLACE_FILE: &str = "zzAluHostReplaceFile";
const PUBLICATION: &[(&str, &str)] = &[
    ("FsCreate", "reserve"),
    ("FsWrite", "populate"),
    ("FsSync", "syncSibling"),
    ("FsSync", "syncDirectory"),
    ("FsClose", "release"),
    ("FsRemove", "removeSibling"),
    ("FsRename", "publish"),
];
fn publication_service(symbol: &str) -> bool {
    symbol
        .strip_prefix(PREFIX)
        .is_some_and(|s| s == "FsOpenWrite" || PUBLICATION.iter().any(|&(service, _)| service == s))
}
const WALK_TREE: &str = "zzAluHostwalkTree";
pub const WALK_ENTRIES: &str = "zzAluHostWalkEntries";
pub const READ_DIR: &str = "zzAluHostReadDir";
pub const READ_SHARED: &str = "zzAluHostReadShared";
const SHARED: &[(&str, &str)] = &[
    ("SharedInspect", "size"),
    ("SharedAttach", "readOnly"),
    ("SharedDetach", "release"),
];
fn shared_service(symbol: &str) -> bool {
    symbol
        .strip_prefix(PREFIX)
        .is_some_and(|s| s == "SharedRead" || SHARED.iter().any(|&(service, _)| service == s))
}
pub const APPEND_TOOL_ENTRY: &str = "zzAluHostAppendToolEntry";
pub const RUN_TOOL: &str = "zzAluHostRunTool";
pub const RUN_TOOL_PAIR: &str = "zzAluHostRunToolPair";
const CHILD_SCOPES: &[&str] = &[RUN_CHILD, RUN_TOOL, RUN_TOOL_PAIR];
pub const RUN_CHILD: &str = "zzAluHostRunChild";
const WORKER_SCOPES: &[&str] = &[PARALLEL, CONSUME, MUTATE, SPLIT, PARTITION, CUT];
pub const CUT: &str = "zzAluHostCutOnWorkers";
const WORKER_CUT: &str = "zzAluHostWorkerCut";
pub const SPLIT: &str = "zzAluHostSplitOnWorkers";
pub const PARTITION: &str = "zzAluHostPartitionOnWorkers";
pub const MUTATE: &str = "zzAluHostMutateOnWorker";
pub const CONSUME: &str = "zzAluHostConsumeOnWorker";
pub const PARALLEL: &str = "zzAluHostParallel";
pub fn chip_service(service: &str) -> bool {
    crate::adr_0069_compilation_targets::Backend::Thumb
        .bindings()
        .any(|b| b.service == name(service))
}
// Keep each provider's original file and spans. Selection works on parsed
// declarations, so comments or braces inside a method cannot change it.
pub fn files(items: &BTreeSet<String>) -> Vec<(&'static str, &'static str)> {
    let mut files = Vec::new();
    let transfer = items.contains(READ_TRANSFERRED);
    let connect = CONNECT_SCOPES.iter().any(|s| items.contains(*s));
    macro_rules! select {
        ($file:literal) => {
            files.push((
                concat!("src/adr_0071_host_environments/", $file),
                include_str!($file),
            ))
        };
    }
    if [
        "PathPolicy",
        "SyncError",
        "FsSync",
        "OpenError",
        "CloseError",
        "ReadDir",
        "AppendDir",
    ]
    .iter()
    .any(|name| items.contains(*name))
    {
        select!("files.alu");
    }
    if items.iter().any(|s| {
        transfer_service(s) || matches!(s.as_str(), READ_TRANSFERRED | "zzAluHostTransferError")
    }) {
        select!("transfer.alu");
    }
    if transfer
        || connect
        || items
            .iter()
            .any(|s| stream_service(s) || matches!(s.as_str(), STREAM | SERVE))
    {
        select!("stream.alu");
    }
    if items.iter().any(|s| s.starts_with(PREFIX)) {
        select!("services.alu");
    }
    if items
        .iter()
        .any(|s| chip_service(s) || matches!(s.as_str(), EVENTS | IRQ0 | LINE))
    {
        select!("chip_a.alu");
    }
    if items
        .iter()
        .any(|s| shared_service(s) || matches!(s.as_str(), READ_SHARED | "zzAluHostSharedError"))
    {
        select!("shared.alu");
    }
    if items.contains(SERVE) {
        select!("serve.alu");
    }
    if connect {
        select!("connect.alu");
    }
    if items.contains(LINE) {
        select!("line.alu");
    }
    if items.iter().any(|s| {
        CHILD_SCOPES.contains(&s.as_str())
            || matches!(
                s.as_str(),
                APPEND_TOOL_ENTRY
                    | "zzAluHostToolError"
                    | "zzAluHostToolOutput"
                    | "zzAluHostToolPairOutput"
                    | "zzAluHostSpawn"
                    | "zzAluHostChildWait"
                    | "zzAluHostSignalSend"
                    | "zzAluHostChildError"
            )
    }) {
        select!("child.alu");
    }
    if items.iter().any(|s| {
        matches!(
            s.as_str(),
            READ_DIR
                | WALK_ENTRIES
                | "zzAluHostFsInspect"
                | "zzAluHostFsOpenRead"
                | "zzAluHostFsList"
                | "zzAluHostListError"
        )
    }) {
        select!("list.alu");
    }
    if transfer
        || items.iter().any(|s| {
            publication_service(s)
                || matches!(
                    s.as_str(),
                    REPLACE_FILE | "zzAluHostPublishCleanup" | "zzAluHostPublishError"
                )
        })
    {
        select!("publish.alu");
    }
    if items.iter().any(|s| {
        loopback_service(s) || matches!(s.as_str(), EXCHANGE_LOOPBACK | "zzAluHostWasiTcpError")
    }) {
        select!("wasi_tcp.alu");
    }
    if items.iter().any(|s| {
        matches!(
            s.as_str(),
            READ_PREOPENED
                | "zzAluHostWasiFileError"
                | "zzAluHostWasiFileRead"
                | "zzAluHostWasiOpen"
                | "zzAluHostWasiPreopens"
        )
    }) {
        select!("wasi_file.alu");
    }
    if items.contains(WORKER_CUT) || WORKER_SCOPES.iter().any(|name| items.contains(*name)) {
        select!("parallel.alu");
    }
    files
}

pub fn selected(items: &BTreeSet<String>, decl: &crate::syntax::Declaration) -> bool {
    use crate::syntax::Declaration;
    let name = match decl {
        Declaration::Struct { name, .. }
        | Declaration::Constants { name, .. }
        | Declaration::Enum { name, .. }
        | Declaration::Effect { name, .. }
        | Declaration::Trait { name, .. }
        | Declaration::Impl { record: name, .. } => name.as_str(),
        Declaration::Function(f) => &f.header.name,
        _ => return false,
    };
    if items.contains(name) {
        return true;
    }
    let any = |names: &[&str]| names.iter().any(|s| items.contains(*s));
    if items.contains(READ_TRANSFERRED)
        && (transfer_service(name)
            || matches!(
                name,
                STREAM
                    | "zzAluHostNetSend"
                    | "zzAluHostNetReceive"
                    | "zzAluHostWriteDeadline"
                    | "zzAluHostReadDeadline"
                    | "zzAluHostFsClose"
            ))
    {
        return true;
    }
    match name {
        "OpenError" | "CloseError" => any(&["ReadDir", "AppendDir", "OpenError", "CloseError"]),
        "SyncError" => items.contains("FsSync"),
        STREAM => {
            items.contains(SERVE) || any(CONNECT_SCOPES) || items.iter().any(|s| stream_service(s))
        }
        EVENTS => any(&[
            LINE,
            "zzAluHostEventsQuery",
            "zzAluHostEventDma",
            "zzAluHostOverrunAck",
        ]),
        IRQ0 => any(&[LINE, "zzAluHostLineConfigure"]),
        "zzAluHostReadDeadline" => items.contains("zzAluHostNetReceive"),
        "zzAluHostWriteDeadline" => items.contains("zzAluHostNetSend"),
        "zzAluHostRandomError" => items.contains("zzAluHostEntropy"),
        "zzAluHostWallInstant" => items.contains("zzAluHostWallNow"),
        "zzAluHostMark" => items.contains("zzAluHostMonoNow"),
        "zzAluHostClockError" => any(&["zzAluHostMonoNow", "zzAluHostWallNow"]),
        "zzAluHostNetAccept" => items.contains(SERVE),
        RESOLVED_CONNECT => items.contains(RESOLVED_CONNECT_TO),
        RESOLVED_RESULTS | "zzAluHostResolve" => any(&[RESOLVED_CONNECT, RESOLVED_CONNECT_TO]),
        CONNECTION_RESULTS => items.contains(CONNECT),
        "zzAluHostConnectError" | "zzAluHostSocketCloseError" | "zzAluHostNetConnect" => {
            any(CONNECT_SCOPES)
        }
        "zzAluHostNetClose" => items.contains(SERVE) || any(CONNECT_SCOPES),
        "zzAluHostLineConfigure" => items.contains(LINE),
        "zzAluHostTransferError" => any(&[READ_TRANSFERRED, "zzAluHostHandleExport"]),
        "zzAluHostPublishCleanup" => any(&[
            REPLACE_FILE,
            "zzAluHostFsOpenWrite",
            "zzAluHostPublishError",
        ]),
        "zzAluHostPublishError" => any(&[REPLACE_FILE, "zzAluHostFsOpenWrite"]),
        s if publication_service(s) => items.contains(REPLACE_FILE),
        "zzAluHostWasiTcpError" => any(&[EXCHANGE_LOOPBACK, "zzAluHostTcpConnect"]),
        s if loopback_service(s) => items.contains(EXCHANGE_LOOPBACK),
        "zzAluHostWasiFileError" => any(&[READ_PREOPENED, "zzAluHostWasiFileRead"]),
        "zzAluHostWasiPreopens" | "zzAluHostWasiOpen" | "zzAluHostWasiFileRead" => {
            items.contains(READ_PREOPENED)
        }
        "zzAluHostListError" => any(&[
            READ_DIR,
            WALK_ENTRIES,
            "zzAluHostFsList",
            "zzAluHostFsInspect",
        ]),
        "zzAluHostFsList" => any(&[READ_DIR, WALK_ENTRIES]),
        "zzAluHostFsInspect" | "zzAluHostFsOpenRead" => items.contains(WALK_ENTRIES),
        "zzAluHostSharedError" => any(&[READ_SHARED, "zzAluHostSharedRead"]),
        s if shared_service(s) => items.contains(READ_SHARED),
        "zzAluHostEncodeToolEntry" => items.contains(APPEND_TOOL_ENTRY),
        "zzAluHostChildError" => {
            any(CHILD_SCOPES) || any(&[APPEND_TOOL_ENTRY, "zzAluHostSpawn", "zzAluHostToolError"])
        }
        "zzAluHostToolError" => any(CHILD_SCOPES) || any(&[APPEND_TOOL_ENTRY, "zzAluHostSpawn"]),
        "zzAluHostToolOutput" => {
            any(CHILD_SCOPES) || any(&["zzAluHostSpawn", "zzAluHostToolPairOutput"])
        }
        "zzAluHostToolPairOutput" => any(CHILD_SCOPES) || items.contains("zzAluHostSpawn"),
        "zzAluHostSpawn" | "zzAluHostChildWait" | "zzAluHostSignalSend" => any(CHILD_SCOPES),
        "zzAluHostThreads" => any(WORKER_SCOPES),
        WORKER_CUT => items.contains(CUT),
        _ => false,
    }
}
pub fn device(aliases: &crate::aliases::Aliases, ty: Ty) -> Option<&'static str> {
    let Ty::SelfRef(record, Some(_)) = ty else {
        return None;
    };
    device_name(aliases, record)
}

pub fn device_name(
    aliases: &crate::aliases::Aliases,
    record: crate::adr_0035_library_policies::Record,
) -> Option<&'static str> {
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
    WORKER_SCOPES.contains(&sig.name.as_str()) && visibility.toolchain(&sig.span)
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
    let mut driver_ops = BTreeMap::new();
    let mut drivers = BTreeSet::new();
    let mut inbox_ops = BTreeMap::new();
    let mut workers = BTreeSet::new();
    let mut visitors = BTreeSet::new();
    for (index, (sig, body)) in program.signatures.iter().zip(&program.bodies).enumerate() {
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
            if let Op::Call(Target::Operation { service, slot, .. }, ..) = &inst.op {
                let svc = &program.interfaces[*service];
                if svc.name == "zzAluHostThreads"
                    && visibility.toolchain(&svc.operations[0].span)
                    && matches!(svc.operations[*slot].name.as_str(), "post" | "receiveWord")
                {
                    inbox_ops.entry(index).or_insert(inst.site);
                }
                if svc.name == "zzAluHostNetAccept"
                    && visibility.toolchain(&svc.operations[0].span)
                    && matches!(
                        svc.operations[*slot].name.as_str(),
                        "poll" | "pollFor" | "ready" | "resume"
                    )
                {
                    driver_ops.entry(index).or_insert(inst.site);
                    continue;
                }
                if matches!(
                    name(&svc.name),
                    "NetAccept" | "NetConnect" | "NetClose" | "Resolve"
                ) && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == RESOLVED_CONNECT_TO
                        && visibility.toolchain(&sig.span)
                        && name(&svc.name) == "Resolve"
                        && svc.operations[*slot].name == "matches")
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        if name(&svc.name) == "Resolve" {
                            "name resolution requires withResolvedConnection or withResolvedConnectionTo"
                        } else {
                            "socket acquisition and close require withConnections or withConnection or withResolvedConnection or withResolvedConnectionTo"
                        },
                    ));
                }
                if loopback_service(&svc.name)
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == EXCHANGE_LOOPBACK && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "WASI TCP operations require exchangeLoopback",
                    ));
                }
                if svc.name.starts_with("zzAluHostWasi")
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == READ_PREOPENED && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "preopened file operations require readPreopened",
                    ));
                }
                if shared_service(&svc.name)
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == READ_SHARED && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "shared memory operations require readShared",
                    ));
                }
                if transfer_service(&svc.name)
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == READ_TRANSFERRED && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "descriptor transfer requires readTransferred",
                    ));
                }
                if publication_service(&svc.name)
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == REPLACE_FILE && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "publication operations require replaceFile",
                    ));
                }
                if matches!(
                    svc.name.as_str(),
                    "zzAluHostFsInspect" | "zzAluHostFsOpenRead"
                ) && visibility.toolchain(&svc.operations[0].span)
                    && !(matches!(sig.name.as_str(), WALK_ENTRIES | WALK_TREE)
                        && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "directory traversal requires walkEntries, walkDir or walkTree",
                    ));
                }
                if svc.name == "zzAluHostFsList"
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(sig.name == READ_DIR && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "directory enumeration requires readDir",
                    ));
                }
                if matches!(name(&svc.name), "Spawn" | "ChildWait" | "SignalSend")
                    && visibility.toolchain(&svc.operations[0].span)
                    && !(CHILD_SCOPES.contains(&sig.name.as_str())
                        && visibility.toolchain(&sig.span))
                {
                    return Err(crate::diagnostic::Error::new(
                        body.sites[inst.site].clone(),
                        "child operations require runChild or runTool or runToolPair",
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
            if serving {
                let Some(Provider::Local(driver)) = call.providers.iter().rev().nth(1) else {
                    return Err(fail("withConnections requires a named driver"));
                };
                drivers.insert((index, *driver));
                let driver = &body.installations[*driver];
                let signature = &program.signatures[driver.methods[0].function];
                if !driver.captures.is_empty()
                    || signature.needs.iter().any(|e| match e {
                        Effect::Stall
                        | Effect::Suspend
                        | Effect::Alloc(None)
                        | Effect::Free(None)
                        | Effect::Reset => false,
                        Effect::User(id) => {
                            let service = &program.interfaces[*id];
                            !matches!(
                                service.name.as_str(),
                                "zzAluHostNetAccept" | "zzAluHostThreads" | "zzAluHostMonoNow"
                            ) || !visibility.toolchain(&service.operations[0].span)
                        }
                        _ => true,
                    })
                {
                    return Err(fail(
                        "connection drivers require an unbound callback using only NetAccept, Threads, MonoNow, local arena effects, Stall and Suspend",
                    ));
                }
            }
            let Some(Provider::Local(slot)) = call.providers.last() else {
                return Err(fail(if serving {
                    "withConnections requires a named connection callback"
                } else {
                    "worker scope requires a named worker"
                }));
            };
            if !body.installations[*slot].captures.is_empty() {
                return Err(fail(
                    "workers and concurrent connections require an unbound callback",
                ));
            }
            if target.name == PARALLEL {
                workers.insert((index, *slot));
            }
            let entry = body.installations[*slot].methods[0].function;
            if serving {
                visitors.insert(entry);
            }
            let mut pending = vec![entry];
            let mut visited = BTreeSet::new();
            while let Some(i) = pending.pop() {
                if !visited.insert(i) {
                    continue;
                }
                let callee = &program.signatures[i];
                if serving && visibility.toolchain(&callee.span) && callee.name == SERVE {
                    return Err(fail(
                        "a connection callback cannot start another listener loop",
                    ));
                }
                if serving && visibility.toolchain(&callee.span) && callee.name == RESOLVED_CONNECT
                {
                    return Err(fail(
                        "a connection callback cannot block its worker on name resolution",
                    ));
                }
                if callee.name == READ_TRANSFERRED && visibility.toolchain(&callee.span) {
                    return Err(fail("a worker cannot share the inherited file offset"));
                }
                if callee.name == REPLACE_FILE && visibility.toolchain(&callee.span) {
                    return Err(fail("a worker cannot publish a file"));
                }
                if serving
                    && matches!(callee.name.as_str(), READ_DIR | WALK_ENTRIES | WALK_TREE)
                    && visibility.toolchain(&callee.span)
                {
                    return Err(fail(
                        "a connection callback cannot block its worker on directory enumeration",
                    ));
                }
                if CHILD_SCOPES.contains(&callee.name.as_str())
                    && visibility.toolchain(&callee.span)
                {
                    return Err(fail("a worker cannot supervise a child process"));
                }
                if trusted(callee, visibility) {
                    return Err(fail("a worker cannot start another parallel group"));
                }
                pending.extend(program.bodies[i].callees().map(|(f, _)| f));
            }
            let worker = &program.signatures[entry];
            for effect in &worker.needs {
                let allowed = match *effect {
                    // A parallel entry has no captures or allocator parameter.
                    // It may open a private fixed arena in its own frame.
                    Effect::Alloc(None) | Effect::Free(None) | Effect::Reset => {
                        target.name == PARALLEL
                    }
                    Effect::Stall | Effect::Suspend | Effect::Stdout | Effect::Stderr => true,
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
    // A blocking inbox wait in a connection would stall its sibling streams.
    if !inbox_ops.is_empty() {
        for i in Calls::walk(program, visitors).order {
            if let Some(wait) = requests(program, i)
                .into_iter()
                .find(|r| r.service == "Threads" && r.method == Some("receiveWord"))
            {
                return Err(crate::diagnostic::Error::new(
                    wait.site.clone(),
                    "a connection callback cannot block its worker on an inbox",
                ));
            }
        }
    }
    // Libraries may export callbacks. Check every path from a command root,
    // cutting only the callback edges that establish the required scope.
    for (ops, entries, message) in [
        (
            driver_ops,
            drivers,
            "NetAccept.poll, pollFor, ready and resume require a withConnections driver",
        ),
        (
            inbox_ops,
            workers,
            "Threads.post and receiveWord require a parallel worker",
        ),
    ] {
        let Some(main) = program.command else { break };
        if ops.is_empty() {
            continue;
        }
        let mut pending = vec![main];
        let mut visited = BTreeSet::new();
        while let Some(i) = pending.pop() {
            if !visited.insert(i) {
                continue;
            }
            let body = &program.bodies[i];
            if let Some(&site) = ops.get(&i) {
                return Err(crate::diagnostic::Error::new(
                    body.sites[site].clone(),
                    message,
                ));
            }
            pending.extend(
                body.callees_with_installations(|slot| !entries.contains(&(i, slot)))
                    .map(|(f, _)| f),
            );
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
        if matches!(family, "OpenError" | "CloseError" | "SyncError") {
            for (index, variant) in variants.iter().enumerate() {
                c.push_str(&format!("#define {family}_{variant} {}\n", index + 1));
            }
        }
    }
}

// Resolve each checked operation once. The native backends use the same
// reachable providers, including scoped calls with no service-table slot.
#[derive(Default)]
pub(crate) struct HostPlan {
    pub names: BTreeSet<&'static str>,
    pub bindings: BTreeMap<(usize, usize), &'static str>,
    pub actions: BTreeMap<(&'static str, &'static str), &'static str>,
    pub network: bool,
}

pub(crate) fn host_plan(program: &Program, used: &BTreeSet<usize>) -> HostPlan {
    let backend = crate::adr_0069_compilation_targets::current().backend;
    let mut names = BTreeSet::new();
    let mut bindings = BTreeMap::new();
    let mut actions = BTreeMap::new();
    let mut network = false;
    for &i in used {
        for request in requests(program, i).into_iter().filter(|r| r.host) {
            let row = request.binding(backend).expect("checked host operation");
            names.insert(row.service);
            network |= row.source == "src/adr_0071_host_environments/network.c";
            if let Some(slot) = request.slot {
                bindings.insert(slot, row.entry);
            } else {
                actions.insert((row.service, row.method), row.entry);
            }
        }
    }
    HostPlan {
        names,
        bindings,
        actions,
        network,
    }
}

pub fn emit(
    program: &Program,
    entry: usize,
    used: &BTreeSet<usize>,
    c: &mut String,
) -> Option<BTreeMap<(usize, usize), &'static str>> {
    use crate::adr_0069_compilation_targets::Backend;
    let backend = crate::adr_0069_compilation_targets::current().backend;
    if !native(program) && !matches!(backend, Backend::Wasi(_)) {
        return None;
    }
    let HostPlan {
        names,
        bindings,
        actions,
        network,
    } = host_plan(program, used);
    // A declared service can have no reachable requests. Directory arguments
    // still require acquisition at entry, even if the body never opens a file.
    let directory = program.signatures[entry]
        .params
        .iter()
        .any(|(_, ty)| matches!(ty, Ty::AppendDir(_)));
    if matches!(backend, Backend::Darwin | Backend::Linux(_)) && names.is_empty() && !directory {
        return None;
    }
    if backend == Backend::Thumb {
        if let Some(status) = program.aliases.value_enum("zzAluHostProbeStatus") {
            let (_, variants) = program.aliases.enum_decl(status);
            for (index, variant) in variants.iter().enumerate() {
                c.push_str(&format!("#define ProbeStatus_{variant} {index}\n"));
            }
        }
        if used
            .iter()
            .any(|&i| line(&program.signatures[i], &program.aliases.visibility))
        {
            c.push_str("\n#define ALU_IRQ\n");
        }
        c.push_str(include_str!("chip_a.c"));
        return Some(bindings);
    }
    // Error tags depend on the enums in the linked program. Use the same
    // declaration and variant indices as the Alunan match expressions.
    for (member, family, variants) in program.aliases.enums() {
        if family == "zzAluHostPublishCleanup" {
            for (index, variant) in variants.iter().enumerate() {
                c.push_str(&format!("#define PublishCleanup_{variant} {index}\n"));
            }
            continue;
        }
        if family == "zzAluHostPublishError" {
            let tag = member.tag();
            let cleanup = program
                .aliases
                .errors("zzAluHostPublishCleanup")
                .unwrap()
                .tag();
            for (index, variant) in variants.iter().enumerate() {
                c.push_str(&format!("#define PublishError_{variant}(n) ((WideResult){{.error={tag},.variant={},.value=(n),.next_cause={cleanup}}})\n", index + 1));
            }
            continue;
        }
        if !matches!(
            family,
            "zzAluHostRandomError"
                | "zzAluHostSharedError"
                | "zzAluHostTransferError"
                | "zzAluHostWasiFileError"
                | "zzAluHostWasiTcpError"
                | "zzAluHostListError"
                | "zzAluHostChildError"
                | "zzAluHostToolError"
                | "zzAluHostClockError"
                | "zzAluHostConnectError"
                | "zzAluHostSocketCloseError"
        ) {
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
    if let Backend::Wasi(version) = backend {
        c.push_str(&format!("\n#define VERSION \"{version}\"\n"));
        if version == "0.3.3" {
            c.push_str("#define P3\n");
        }
        if names.contains("WasiFileRead") || names.contains("TcpConnect") {
            c.push_str("#define NESTED_LIST\n#define USE_LIST\n");
        } else if names.contains("Entropy") || names.contains("Stdin") && version == "0.2.12" {
            c.push_str("#define USE_LIST\n");
        }
        c.push_str(include_str!("wasi.c"));
        if names.contains("WasiFileRead") {
            c.push_str(include_str!("wasi_file.c"));
        }
        if names.contains("TcpConnect") {
            c.push_str(include_str!("wasi_tcp.c"));
        }
        return Some(bindings);
    }
    if network {
        // The shared stdio loops precede the target provider.
        c.insert_str(0, "#define ALU_NETWORK\n");
    }
    let managed = names.contains("FsList") || names.contains("FsOpenWrite");
    if directory || network || managed || names.contains("HandleExport") {
        c.push_str("\n#define ALU_BIND_STDIO\n");
        for service in ["Stdin", "Stdout", "Stderr"] {
            let used = u8::from(names.contains(service));
            c.push_str(&format!(
                "\n#define ALU_USE_{} {used}\n",
                service.to_ascii_uppercase()
            ));
        }
        let outputs = if names.contains("NetAccept") {
            task_outputs(program, used.iter().copied())
        } else {
            BTreeSet::new()
        };
        for service in ["Stdout", "Stderr"] {
            c.push_str(&format!(
                "#define ALU_TASK_{} {}\n",
                service.to_ascii_uppercase(),
                u8::from(outputs.contains(service))
            ));
        }
    }
    for (service, flag) in [
        ("NetAccept", "LISTEN"),
        ("NetConnect", "CONNECT"),
        ("Resolve", "RESOLVE"),
        ("SharedRead", "SHARED"),
        ("Spawn", "CHILD"),
        ("FsList", "LIST_DIR"),
        ("FsInspect", "WALK_DIR"),
        ("HandleExport", "TRANSFER"),
        ("FsOpenWrite", "PUBLISH"),
    ] {
        if names.contains(service) {
            c.push_str(&format!("\n#define ALU_{flag}\n"));
        }
    }
    for (service, record) in [("NetReceive", "ReadDeadline"), ("NetSend", "WriteDeadline")] {
        if network && names.contains(service) {
            let id = program
                .aliases
                .record(&format!("{PREFIX}{record}"))
                .unwrap()
                .id;
            c.push_str(&format!(
                "\n#define {record}Result RecordResult{id}\ntypedef R{id} {record};\n"
            ));
        }
    }
    if bindings.values().any(|entry| *entry == "Spawn_run") {
        c.push_str("\n#define ALU_RUN_CHILD\n");
    }
    let pair = bindings.values().any(|entry| *entry == "Spawn_capturePair");
    if pair || bindings.values().any(|entry| *entry == "Spawn_capture") {
        let id = program.aliases.record("zzAluHostToolOutput").unwrap().id;
        c.push_str(&format!(
            "\n#define ALU_TOOL\ntypedef RecordResult{id} ToolResult;\n"
        ));
    }
    if pair {
        let id = program
            .aliases
            .record("zzAluHostToolPairOutput")
            .unwrap()
            .id;
        c.push_str(&format!(
            "\n#define ALU_TOOL_PAIR\ntypedef RecordResult{id} ToolPairResult;\n"
        ));
    }
    if bindings
        .values()
        .any(|entry| *entry == "FsInspect_beginTree")
    {
        c.push_str("\n#define ALU_WALK_TREE\n");
    }
    if names.contains("Stdout") || names.contains("Stderr") {
        c.push_str("\n#define ALU_OUTPUT\n");
    }
    if actions.contains_key(&("Threads", "splitOnWorkers")) {
        c.push_str("\n#define ALU_SPLIT_WORKERS\n");
    }
    let partition = actions.contains_key(&("Threads", "partitionOnWorkers"));
    if partition {
        c.push_str("\n#define ALU_PARTITION_WORKERS\n");
    }
    let cut = actions.contains_key(&("Threads", "cutOnWorkers"));
    if cut {
        let id = program.aliases.record(WORKER_CUT).unwrap().id;
        c.push_str(&format!(
            "\n#define ALU_CUT_WORKERS\ntypedef R{id} WorkerCut;\ntypedef Parts{id} WorkerCuts;\n"
        ));
    }
    if partition || cut || actions.contains_key(&("Threads", "parallel")) {
        c.push_str("\n#define ALU_PARALLEL\n");
    }
    if actions.contains_key(&("Threads", "consumeOnWorker"))
        || actions.contains_key(&("Threads", "mutateOnWorker"))
    {
        c.push_str("\n#define ALU_SINGLE_WORKER\n");
    }
    c.push_str(include_str!("native.c"));
    if names.contains("HandleExport") {
        c.push_str(include_str!("transfer.c"));
    }
    if managed {
        c.push_str(include_str!("managed.c"));
    }
    if names.contains("FsOpenWrite") {
        c.push_str(include_str!("publish.c"));
    }
    if names.contains("FsList") {
        c.push_str(include_str!("list.c"));
    }
    if names.contains("FsInspect") {
        c.push_str(include_str!("walk.c"));
    }
    if names.contains("SharedRead") {
        c.push_str(include_str!("shared.c"));
    }
    if names.contains("Spawn") {
        c.push_str(include_str!("child.c"));
    }
    if network {
        let outbound = if names.contains("NetConnect") {
            crate::adr_0039_native_backend::outbound_slots(program, entry)
        } else {
            Default::default()
        };
        c.push_str(&format!(
            "\n#define ALU_OUTBOUND_STREAMS {}\n#define ALU_TASK_STREAMS {}\n",
            outbound.thread, outbound.task
        ));
        c.push_str(include_str!("network.c"));
    }
    c.push_str(include_str!("launch.c"));
    if directory {
        // Taking a function's address in a table can keep its imports alive
        // even when the program never calls that slot.
        for (service, method, slot) in [
            ("FsRead", "read", "READ"),
            ("FsAppend", "append", "APPEND"),
            ("FsAppend", "appendSome", "PREFIX"),
            ("FsSync", "sync", "SYNC"),
        ] {
            let value = actions.get(&(service, method)).copied().unwrap_or("NULL");
            c.push_str(&format!("#define ALU_FILE_{slot} {value}\n"));
        }
        c.push_str(include_str!("files.c"));
    }
    Some(bindings)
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
            let name = &program.signatures[i].name;
            let rust = &program.aliases.visibility.rust;
            names.push(if let Some((_, import)) = rust.function(name) {
                let dep = &rust.dependencies[import.dependency];
                format!("rust::{}::{}", dep.alias, import.path.join("::"))
            } else {
                crate::adr_0067_modules::readable(name)
            });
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

// Only the selected visit callback runs on the dispatcher. A worker can
// also print before serve or after it returns, on its own thread.
pub(crate) fn task_outputs(program: &Program, used: impl Iterator<Item = usize>) -> BTreeSet<&str> {
    let mut callbacks = BTreeSet::new();
    for i in used {
        let body = &program.bodies[i];
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            let Op::Call(Target::Function(call), ..) = &inst.op else {
                continue;
            };
            let target = &program.signatures[call.function];
            if target.name == SERVE && program.aliases.visibility.toolchain(&target.span) {
                let Some(Provider::Local(slot)) = call.providers.last() else {
                    unreachable!("serve has a checked connection callback")
                };
                callbacks.insert(body.installations[*slot].methods[0].function);
            }
        }
    }
    Calls::walk(program, callbacks)
        .order
        .into_iter()
        .flat_map(|i| requests(program, i))
        .filter(|r| r.host && matches!(r.service, "Stdout" | "Stderr"))
        .map(|r| r.service)
        .collect()
}

// Check every source body, including dependencies and private helpers.
// Follow calls into bundled code. An import can bring in a file just for
// one type, so unrelated adapters in that file are not roots.
pub fn validate_bindings(
    program: &Program,
    target: crate::adr_0069_compilation_targets::Target,
) -> crate::diagnostic::Result<()> {
    use crate::adr_0069_compilation_targets::Backend;
    use crate::adr_0074_trusted_declarations::admit;
    let roots = program
        .signatures
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, sig)| program.aliases.visibility.package_source(&sig.span))
        .map(|(i, _)| i);
    let calls = Calls::walk(program, roots);
    let mut admitted = false;
    for &i in &calls.order {
        for request in requests(program, i) {
            if !request.host {
                continue;
            }
            if request.binding(target.backend).is_none() {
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
            if !admitted {
                admit().map_err(|error| {
                    let chain = calls.chain(program, i);
                    crate::diagnostic::Error::new(
                        request.site.clone(),
                        format!("{error}\nrequest {chain} -> {}", request.operation()),
                    )
                })?;
                admitted = true;
            }
        }
    }
    if !admitted && (native(program) || matches!(target.backend, Backend::Wasi(_))) {
        let span = program
            .command
            .map(|i| program.signatures[i].span.clone())
            .unwrap_or_default();
        admit().map_err(|error| crate::diagnostic::Error::new(span, error))?;
    }
    Ok(())
}

struct Request<'a> {
    service: &'a str,
    method: Option<&'a str>,
    site: &'a Span,
    host: bool,
    // A scoped operation like accept uses the enclosing function's ABI.
    // Only an actual service call needs a callback in the entry table.
    slot: Option<(usize, usize)>,
}

impl Request<'_> {
    fn binding(
        &self,
        backend: crate::adr_0069_compilation_targets::Backend,
    ) -> Option<&'static bindings::Binding> {
        use crate::adr_0069_compilation_targets::Backend;
        let method = self.method?;
        if self.slot.is_none()
            && method == "line"
            && matches!(backend, Backend::Darwin | Backend::Linux(_))
        {
            return match self.service {
                "Stdout" => Some(&bindings::FLAT_LINE),
                "Stderr" => Some(&bindings::FLAT_DIAGNOSTIC),
                _ => None,
            };
        }
        backend.binding(self.service, method)
    }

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
        let mut dispatch = None;
        let (service, method, host) = match &inst.op {
            Op::Read(_) => ("Stdin", Some("read"), true),
            Op::Write(LineOutput::Stdout, _) => ("Stdout", Some("line"), true),
            Op::Write(LineOutput::Stderr, _) => ("Stderr", Some("line"), true),
            Op::FileRead(_, None, _) => ("FsRead", Some("read"), true),
            Op::FileRead(_, Some(_), _) => ("FsRead", Some("readAt"), true),
            Op::FileAppend(..) => ("FsAppend", Some("append"), true),
            Op::FileAppendSome(..) => ("FsAppend", Some("appendSome"), true),
            Op::SyncFile(..) => ("FsSync", Some("sync"), true),
            Op::OpenFile { dir, .. } if body.locals[*dir].0.file_policy().unwrap().read_only => {
                ("FsOpenRead", Some("openRead"), true)
            }
            Op::OpenFile { .. } => ("FsOpenAppend", Some("openAppend"), true),
            Op::CloseFile(..) => ("FsClose", Some("close"), true),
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
                dispatch = Some((*service, *slot));
                let service = if host { name(&s.name) } else { &s.name };
                if host {
                    let mut require = |service, method| {
                        result.push(Request {
                            service,
                            method: Some(method),
                            site,
                            host,
                            slot: None,
                        });
                    };
                    let scoped = match service {
                        "Spawn" => &[("ChildWait", "wait"), ("SignalSend", "cancel")][..],
                        "SharedRead" => SHARED,
                        "TcpConnect" => {
                            for row in bindings::LOOPBACK
                                .iter()
                                .filter(|row| row.service != service)
                            {
                                require(row.service, row.method);
                            }
                            &[]
                        }
                        "HandleExport" => TRANSFER,
                        "FsOpenWrite" => PUBLICATION,
                        "FsInspect" => &[("FsList", "scan"), ("FsOpenRead", "descend")],
                        "WasiFileRead" => {
                            &[("WasiPreopens", "directories"), ("WasiOpen", "openAt")]
                        }
                        _ => &[],
                    };
                    for &(service, method) in scoped {
                        require(service, method);
                    }
                }
                (service, Some(s.operations[*slot].name.as_str()), host)
            }
            Op::Call(Target::Function(call), ..) => {
                let sig = &program.signatures[call.function];
                if !visibility.toolchain(&sig.span) {
                    continue;
                }
                match sig.name.as_str() {
                    SERVE | CONNECTION_RESULTS | RESOLVED_RESULTS => {
                        if sig.name == RESOLVED_RESULTS {
                            result.push(Request {
                                service: "Resolve",
                                method: Some("lookup"),
                                site,
                                host: true,
                                slot: None,
                            });
                        }
                        result.push(Request {
                            service: "NetClose",
                            method: Some("close"),
                            site,
                            host: true,
                            slot: None,
                        });
                        if sig.name == SERVE {
                            ("NetAccept", Some("next"), true)
                        } else {
                            ("NetConnect", Some("open"), true)
                        }
                    }
                    PARALLEL => ("Threads", Some("parallel"), true),
                    CONSUME => ("Threads", Some("consumeOnWorker"), true),
                    SPLIT => ("Threads", Some("splitOnWorkers"), true),
                    PARTITION => ("Threads", Some("partitionOnWorkers"), true),
                    CUT => ("Threads", Some("cutOnWorkers"), true),
                    MUTATE => ("Threads", Some("mutateOnWorker"), true),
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
            slot: dispatch,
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
    use crate::adr_0069_compilation_targets::{Backend, current};
    use crate::adr_0074_trusted_declarations::{identity, manifest};
    use std::fmt::Write;
    let backend = current().backend;
    let mut out = String::new();
    let main = program.command.ok_or(crate::compiler::ENTRY_ERROR)?;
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
                    "launch {name} {role} {key}=managed:<directory> policy={policy} borrowed at src/adr_0071_host_environments/files.c::directory_grant"
                )
            }
            ty if let Some(slot) = device(&program.aliases, *ty) => {
                writeln!(out, "launch {name} {slot} exclusive borrow at src/adr_0071_host_environments/startup.c::_start")
            }
            Ty::Arguments => writeln!(out, "launch {name} Arguments borrowed at src/adr_0039_native_backend/mod.rs::emit"),
            Ty::Allocator(_) => writeln!(out, "launch {name} Allocator exclusive borrow at src/adr_0039_native_backend/runtime.c::system_allocator"),
            _ => writeln!(out, "launch {name} {ty:?} borrowed from embedding"),
        }
        .unwrap();
    }
    match program.signatures[main].result {
        Ty::Never => writeln!(out, "completion no normal return"),
        result => {
            if result == Ty::Unit {
                writeln!(out, "status Unit maps to 0").unwrap();
            } else {
                writeln!(out, "status Int in 0..=255, otherwise 2").unwrap();
            }
            match backend {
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
    let mut operations = BTreeMap::new();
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
                let row = request
                    .binding(backend)
                    .ok_or_else(|| format!("no binding for {op}"))?;
                operations.insert(op.clone(), row).is_none()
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
            "provider {target} v1 {} at {}",
            identity(),
            manifest(backend)
        )
        .unwrap();
    }
    if operations.contains_key("TcpConnect.exchange") {
        writeln!(out, "launch ALUNAN_WASI_CONNECT=127.0.0.1:port, adapter checks peer under Wasmtime inherit-network").unwrap();
    }
    if operations.contains_key("WasiPreopens.directories") {
        writeln!(out, "launch ALUNAN_WASI_INPUT=absolute directory as /input").unwrap();
    }
    if operations.contains_key("NetConnect.open") {
        let slots = crate::adr_0039_native_backend::outbound_slots(program, main);
        writeln!(out, "outbound TCP slots per thread {}", slots.thread).unwrap();
        if slots.task > 0 {
            writeln!(out, "outbound TCP slots per connection task {}", slots.task).unwrap();
        }
    }
    if operations.contains_key("NetAccept.next") {
        for service in task_outputs(program, calls.order.iter().copied()) {
            writeln!(
                out,
                "launch {service} requires O_NONBLOCK when open for a connection task"
            )
            .unwrap();
        }
    }
    for (op, row) in operations {
        writeln!(out, "declaration {op} at {}", row.declaration()).unwrap();
        let grant = row.grant(backend);
        if row.service.starts_with("Fs") && !native(program) {
            writeln!(out, "binding {op}  {grant} via embedding").unwrap();
            continue;
        }
        let source = row.source;
        let entry = row.entry;
        let access = match backend {
            Backend::Wasi(version) => format!("wasi:{grant}@{version}"),
            _ => grant.to_owned(),
        };
        writeln!(out, "binding {op}  {access}  {source}::{entry}").unwrap();
    }
    writeln!(out, "linked sizes unavailable before build").unwrap();
    Ok(out)
}

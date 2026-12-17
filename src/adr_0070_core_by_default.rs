use crate::syntax::names::Space;

// Provider files use ordinary module resolution too. Admission covers their source.
pub struct Source {
    pub provider: bool,
    pub module: &'static str,
    pub exports: &'static [&'static str],
    types: &'static [&'static str],
    pub path: &'static str,
    pub text: &'static str,
}
macro_rules! library {
    ($module:literal, $file:literal, $($item:literal),* $(; $($ty:literal),+)?) => {
        Source {
            provider: false,
            module: $module,
            exports: &[$($item,)* $($($ty),+)?],
            types: &[$($($ty),+)?],
            path: concat!("src/library/", $file, ".alu"),
            text: include_str!(concat!("library/", $file, ".alu")),
        }
    };
}
pub const SOURCES: &[Source] = &[
    library!("std::net", "readExact", "readExact", "readExactWith", "ProgressReads", "DeadlineReads"; "ReceiveFailure", "StreamInput"),
    library!("std::net", "readLineBefore", "readLineBefore"; "LineError"),
    library!("std::net", "sendAll", "sendAll", "sendAllBefore"; "SendFailure"),
    library!("std::io", "visitLines", "visitLines"),
    library!("std::io", "line", "line"; "NewlineFailure"),
    library!("std::io", "writeAll", "writeAll", "writeAllWhenReady"; "WriteFailure"),
    library!("std::io", "stdin", "readExact", "readToEnd"; "InputFailure"),
    library!("std::random", "fillAll", "fillAll"),
    library!("std::fs", "append", "append"),
    library!("std::fs", "copy", "copy"; "CopyError"),
    library!("std::fs", "record", "record"; "RecordError"),
    library!("std::fs", "recordSynced", "recordSynced"; "SyncedError"),
    library!("std::fs", "readInto", "readInto"),
    library!("std::fs", "readAt", "readAt"),
    library!("std::fs", "readFile", "readFile"),
    library!("std::fs", "visitDir", "visitDir"),
    Source {
        provider: true,
        ..library!("std::fs::walk", "walkDir", "walkDir", "walkTree"; "EntryKind")
    },
    library!("std::time", "elapsed", "elapsed"),
    library!("std::time", "elapsedSince", "elapsedSince"),
    Source {
        provider: true,
        ..library!("std::board::chipA", "sensor", ; "SensorPort", "ProbeRead", "ProbeWrite", "ProbeStatus")
    },
    Source {
        provider: true,
        ..library!("std::board::chipA", "lamp", ; "Lamp", "LampWrite")
    },
    library!("std::hal::adc", "adc", ; "Format", "Sample", "SampleError"),
    library!("std::hal::pwm", "pwm", ; "Ticks", "Duty", "DutyError"),
    library!("std::hal::time", "delay", ; "Delay", "DelayError"),
    library!("std::hal::gpio", "gpio", ; "InputPin", "OutputPin", "OutputState", "PinError"),
    library!(
        "std::hal::i2c", "i2c", "read", "write", "writeRead";
        "BusError", "BusPhase", "TransferError", "State", "Stop",
        "I2cRead", "I2cWrite", "I2cWriteRead", "I2cController"
    ),
    library!(
        "std::hal::spi", "spi", "write", "exchange", "transact";
        "Operation", "Segment", "Step", "Mode", "BitOrder", "Config",
        "SetupError", "TransferError", "WorkError", "ReleaseError", "BusError",
        "SpiWrite", "SpiExchange", "SpiTransaction", "SpiController"
    ),
    library!("std::hal::serial", "serial", ; "Receive", "Transmit", "Drain", "Progress", "SerialFault", "SerialError"),
    library!("core::rust", "rust", ; "RustError"),
    library!("core::bytes", "find", "find"),
    library!(
        "core::bytes",
        "fields",
        "fieldEnd",
        "splitField",
        "trimAsciiStart",
        "trimAsciiEnd",
        "trimAscii"
    ),
    library!(
        "core::bytes",
        "bytes",
        "equal",
        "equalAscii",
        "validUtf8",
        "utf8Prefix",
        "copyBytes",
        "xorCycle",
        "readBig",
        "writeBig"
    ),
    library!("core::fmt", "formatInto", "formatInto"),
    library!("core::fmt", "formatMatchInto", "formatMatchInto"),
    library!(
        "core::uri",
        "uri",
        "validHttpHost",
        "validOriginForm",
        "validHttpTarget"
    ),
    library!("core::encoding", "sha1", "sha1"),
];
impl Source {
    pub fn space(&self, name: &str) -> Space {
        if self.types.contains(&name) {
            Space::Type
        } else {
            Space::Value
        }
    }

    pub fn prefix(&self) -> String {
        format!("Lib_{}_", self.module.replace("::", "_"))
    }

    pub fn symbol(&self, name: &str) -> String {
        if self.provider {
            return format!("{}{name}", crate::host::PREFIX);
        }
        format!("zzAlu{}{name}", self.prefix())
    }
}

const LIBRARIES: &[(&str, &[&str])] = &[
    (
        "core",
        &[
            "Unit", "Bool", "usize", "Int", "Bytes", "Result", "Option", "Text", "u8", "u32",
            "u64", "i64", "Float", "Never",
        ],
    ),
    (
        "alloc",
        &[
            "Allocator",
            "Buffer",
            "Sequence",
            "OutOfMemory",
            "Arena",
            "appendGrowing",
            "String",
        ],
    ),
    (
        "std::io",
        &["Stdin", "Stdout", "Stderr", "ReadError", "WriteError"],
    ),
    (
        "std::net",
        &[
            "TcpStream",
            "ReadDeadline",
            "WriteDeadline",
            "serve",
            "withConnection",
            "withResolvedConnection",
            "withResolvedConnectionTo",
            "Resolve",
            "ConnectError",
            "SocketCloseError",
            "NetAccept",
            "NetConnect",
            "NetReceive",
            "NetSend",
            "NetClose",
        ],
    ),
    (
        "std::board::chipA",
        &[
            "Events",
            "Irq0",
            "EventsQuery",
            "EventDma",
            "OverrunAck",
            "LineConfigure",
            "withLine",
        ],
    ),
    (
        "std::thread",
        &[
            "Threads",
            "parallel",
            "consumeOnWorker",
            "mutateOnWorker",
            "splitOnWorkers",
            "partitionOnWorkers",
            "WorkerCut",
            "cutOnWorkers",
        ],
    ),
    (
        "std::shared",
        &[
            "SharedInspect",
            "SharedAttach",
            "SharedRead",
            "SharedDetach",
            "SharedError",
            "readShared",
        ],
    ),
    (
        "std::process",
        &[
            "Spawn",
            "ChildWait",
            "SignalSend",
            "ChildError",
            "ToolError",
            "ToolOutput",
            "ToolPairOutput",
            "runChild",
            "runTool",
            "runToolPair",
            "appendToolEntry",
        ],
    ),
    (
        "std::time",
        &["MonoNow", "WallNow", "ClockError", "Mark", "WallInstant"],
    ),
    ("std::random", &["Entropy", "RandomError"]),
    (
        "std::wasi",
        &[
            "WasiPreopens",
            "WasiOpen",
            "WasiFileRead",
            "WasiFileError",
            "readPreopened",
            "Environment",
            "Network",
            "TcpCreate",
            "TcpConnect",
            "Poll",
            "TcpSend",
            "TcpReceive",
            "WasiTcpError",
            "exchangeLoopback",
        ],
    ),
    (
        "std::fs",
        &[
            "FsList",
            "ListError",
            "readDir",
            "PathPolicy",
            "ReadDir",
            "ReadFile",
            "FsOpenRead",
            "FsRead",
            "AppendDir",
            "AppendFile",
            "OpenError",
            "CloseError",
            "File",
            "FsOpenAppend",
            "FsAppend",
            "FsSync",
            "SyncError",
            "FsClose",
        ],
    ),
    (
        "std::fs::walk",
        &[
            "FsList",
            "FsOpenRead",
            "FsInspect",
            "ListError",
            "walkEntries",
        ],
    ),
    (
        "std::fs::transfer",
        &[
            "HandleExport",
            "HandleImport",
            "SocketPair",
            "NetSend",
            "NetReceive",
            "HandleClose",
            "FsRead",
            "FsClose",
            "TransferError",
            "readTransferred",
        ],
    ),
    (
        "std::fs::publish",
        &[
            "FsOpenWrite",
            "FsCreate",
            "FsWrite",
            "FsSync",
            "FsClose",
            "FsRemove",
            "FsRename",
            "PublishError",
            "PublishCleanup",
            "replaceFile",
        ],
    ),
];
pub fn module(path: &str) -> bool {
    LIBRARIES
        .iter()
        .map(|(m, _)| *m)
        .chain(SOURCES.iter().map(|s| s.module))
        .any(|m| {
            m == path
                || m.strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with("::"))
        })
}
pub fn origin(word: &str) -> String {
    LIBRARIES
        .iter()
        .find(|(_, items)| items.contains(&word))
        .map(|(m, _)| format!("{m}::{word}"))
        .unwrap_or_default()
}
pub fn optional(word: &str) -> bool {
    LIBRARIES[1..]
        .iter()
        .any(|(_, items)| items.contains(&word))
}
pub fn resolve(path: &str) -> Result<(Space, String), String> {
    if let Some((module, name)) = path.rsplit_once("::")
        && let Some(src) = SOURCES
            .iter()
            .find(|s| s.module == module && s.exports.contains(&name))
    {
        return Ok((src.space(name), src.symbol(name)));
    }
    if let Some((m, name)) = path.rsplit_once("::")
        && LIBRARIES
            .iter()
            .any(|(n, items)| *n == m && items.contains(&name))
    {
        let space = match name {
            "parallel"
            | "consumeOnWorker"
            | "mutateOnWorker"
            | "splitOnWorkers"
            | "partitionOnWorkers"
            | "cutOnWorkers"
            | "readPreopened"
            | "exchangeLoopback"
            | "readTransferred"
            | "replaceFile"
            | "readDir"
            | "walkEntries"
            | "readShared"
            | "runChild"
            | "runTool"
            | "runToolPair"
            | "appendToolEntry"
            | "serve"
            | "withConnection"
            | "withResolvedConnection"
            | "withResolvedConnectionTo"
            | "withLine"
            | "appendGrowing" => Space::Value,
            _ => Space::Type,
        };
        return Ok((
            space,
            match (m, name) {
                ("std::board::chipA", "withLine") => crate::host::LINE.into(),
                ("std::net", "serve") => crate::host::SERVE.into(),
                ("std::net", "withConnection") => crate::host::CONNECT.into(),
                ("std::net", "withResolvedConnection") => crate::host::RESOLVED_CONNECT.into(),
                ("std::net", "withResolvedConnectionTo") => crate::host::RESOLVED_CONNECT_TO.into(),
                ("std::wasi", "exchangeLoopback") => crate::host::EXCHANGE_LOOPBACK.into(),
                ("std::wasi", "readPreopened") => crate::host::READ_PREOPENED.into(),
                ("std::fs::transfer", "readTransferred") => crate::host::READ_TRANSFERRED.into(),
                ("std::fs::publish", "replaceFile") => crate::host::REPLACE_FILE.into(),
                ("std::fs::walk", "walkEntries") => crate::host::WALK_ENTRIES.into(),
                ("std::fs", "readDir") => crate::host::READ_DIR.into(),
                ("std::shared", "readShared") => crate::host::READ_SHARED.into(),
                ("std::process", "appendToolEntry") => crate::host::APPEND_TOOL_ENTRY.into(),
                ("std::process", "runTool") => crate::host::RUN_TOOL.into(),
                ("std::process", "runToolPair") => crate::host::RUN_TOOL_PAIR.into(),
                ("std::process", "runChild") => crate::host::RUN_CHILD.into(),
                ("std::thread", "parallel") => crate::host::PARALLEL.into(),
                ("std::thread", "consumeOnWorker") => crate::host::CONSUME.into(),
                ("std::thread", "mutateOnWorker") => crate::host::MUTATE.into(),
                ("std::thread", "splitOnWorkers") => crate::host::SPLIT.into(),
                ("std::thread", "partitionOnWorkers") => crate::host::PARTITION.into(),
                ("std::thread", "cutOnWorkers") => crate::host::CUT.into(),
                ("std::wasi", _)
                | ("std::fs::publish" | "std::fs::walk" | "std::fs::transfer", _)
                | ("std::fs", "FsList" | "ListError")
                | ("std::io", "Stdout" | "Stderr")
                | (
                    "std::board::chipA" | "std::net" | "std::thread" | "std::process"
                    | "std::random" | "std::time" | "std::shared",
                    _,
                ) => {
                    format!("{}{name}", crate::host::PREFIX)
                }
                _ => name.into(),
            },
        ));
    }
    Err(format!("unknown toolchain path {path}"))
}

// The original single-file resolver keeps its local names and spans.
// Consume only complete module-level library globs. Aliases, qualified
// names and user modules go through the full module resolver.
pub fn flat_imports(
    tokens: &mut Vec<crate::syntax::lexer::Spanned<'_>>,
) -> std::collections::BTreeSet<&'static str> {
    use crate::syntax::lexer::Token::{Fixed, Name};
    let mut imports = std::collections::BTreeSet::new();
    let mut depth = 0;
    let mut n = 0;
    let mut i = 0;
    while i < tokens.len() {
        if depth == 0
            && let [(_, Name("use"), _), rest @ ..] = &tokens[i..]
        {
            let glob = match rest {
                [
                    (_, Name("alloc"), _),
                    (_, Fixed(":"), _),
                    (_, Fixed(":"), _),
                    (_, Fixed("*"), _),
                    (_, Fixed(";"), _),
                    ..,
                ] => Some(("alloc", 6)),
                [
                    (_, Name("std"), _),
                    (_, Fixed(":"), _),
                    (_, Fixed(":"), _),
                    (_, Name(m @ ("io" | "fs")), _),
                    (_, Fixed(":"), _),
                    (_, Fixed(":"), _),
                    (_, Fixed("*"), _),
                    (_, Fixed(";"), _),
                    ..,
                ] => Some((if *m == "io" { "std::io" } else { "std::fs" }, 9)),
                _ => None,
            };
            if let Some((module, count)) = glob {
                imports.insert(module);
                i += count;
                continue;
            }
        }
        match tokens[i].1 {
            Fixed("{") => depth += 1,
            Fixed("}") => depth -= 1,
            _ => {}
        }
        tokens.swap(i, n);
        i += 1;
        n += 1;
    }
    tokens.truncate(n);
    imports
}

pub fn check_flat(
    sources: &crate::explicit::sources::Sources,
) -> Result<(), crate::diagnostic::Failure> {
    use crate::syntax::lexer::{self, Token};
    for (path, text, _) in sources.files() {
        let mut tokens = lexer::lex(text, &mut vec![]);
        let imports = flat_imports(&mut tokens);
        // In the flat resolver these types are supplied by source
        // declarations, including declarations from imported files.
        for (start, t, end) in tokens {
            if let Token::Name(word) = t
                && optional(word)
                && !matches!(
                    word,
                    "OpenError" | "CloseError" | "SyncError" | "PathPolicy" | "File"
                )
            {
                let full = origin(word);
                let (module, _) = full.rsplit_once("::").unwrap();
                if matches!(module, "std::fs" | "alloc" | "std::io") && !imports.contains(module) {
                    let message = format!("{word} requires an explicit use of {full}");
                    let line = 1 + text[..start].matches('\n').count();
                    return Err(crate::diagnostic::Failure::at(
                        path,
                        start..end,
                        message,
                        Some(line),
                    ));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn registered_exports_have_reviewed_bindings() {
    let inventory = std::fs::read_to_string("docs/research/library-inventory-alunan.tsv").unwrap();
    let mut reviewed = std::collections::BTreeMap::new();
    for row in inventory.lines().skip(1) {
        let mut fields = row.split('\t');
        let [path, route, kind, _, symbol] = std::array::from_fn(|_| fields.next().unwrap());
        let space = match kind {
            "fn" | "handler" => Space::Value,
            _ => Space::Type,
        };
        assert!(reviewed.insert(path, (route, space, symbol)).is_none());
    }

    assert_eq!(LIBRARIES[0].0, "core");
    let builtin = LIBRARIES
        .iter()
        .map(|&(module, names)| (module, names, true));
    let sources = SOURCES.iter().map(|s| (s.module, s.exports, false));
    for (module, names, is_builtin) in builtin.chain(sources) {
        for name in names {
            let path = format!("{module}::{name}");
            let Some((route, space, symbol)) = reviewed.remove(path.as_str()) else {
                panic!("unreviewed or duplicate export {path}, see ADR 1100");
            };
            let (actual, binding) = resolve(&path).unwrap();
            assert_eq!((actual, binding.as_str()), (space, symbol), "{path}");
            assert_eq!(is_builtin, route.starts_with("LIBRARIES"), "{path}");
            if is_builtin {
                assert_eq!(optional(name), module != "core", "{path}");
            }
        }
    }
}

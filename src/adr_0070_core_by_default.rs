pub use crate::host::declarations;

// Ordinary library files get the same name resolution and checking as
// package modules. Only the reserved provider declarations are trusted.
pub struct Source {
    pub module: &'static str,
    pub exports: &'static [&'static str],
    pub path: &'static str,
    pub text: &'static str,
}
macro_rules! library {
    ($module:literal, $file:literal, $($item:literal),+) => {
        Source {
            module: $module,
            exports: &[$($item),+],
            path: concat!("src/library/", $file, ".alu"),
            text: include_str!(concat!("library/", $file, ".alu")),
        }
    };
}
pub const SOURCES: &[Source] = &[
    library!("std::net", "readExact", "readExact", "ReceiveFailure"),
    library!("std::net", "sendAll", "sendAll", "SendFailure"),
    library!("std::io", "writeAll", "writeAll", "WriteFailure"),
    library!("std::io", "stdin", "readExact", "readToEnd", "InputFailure"),
    library!("std::random", "fillAll", "fillAll"),
    library!("std::fs", "append", "append"),
    library!("std::fs", "copy", "copy", "CopyError"),
    library!("std::fs", "record", "record", "RecordError"),
    library!("std::fs", "recordSynced", "recordSynced", "SyncedError"),
    library!("std::fs", "readFile", "readFile"),
    library!("std::time", "elapsed", "elapsed"),
    library!("std::time", "elapsedSince", "elapsedSince"),
    library!("std::hal::i2c", "i2c", "BusError", "I2cWriteRead"),
    library!("core::bytes", "find", "find"),
    library!(
        "core::bytes",
        "bytes",
        "equal",
        "equalAscii",
        "validUtf8",
        "copyBytes",
        "xorCycle",
        "readBig",
        "writeBig"
    ),
    library!("core::encoding", "base64", "base64"),
    library!("core::encoding", "sha1", "sha1"),
];
impl Source {
    pub fn prefix(&self) -> String {
        format!("Lib_{}_", self.module.replace("::", "_"))
    }

    pub fn symbol(&self, name: &str) -> String {
        format!("zzAlu{}{name}", self.prefix())
    }
}

const LIBRARIES: &[(&str, &[&str])] = &[
    (
        "core",
        &[
            "Unit", "Bool", "usize", "Int", "Bytes", "Result", "Option", "Text", "u8", "u32",
            "u64", "Float", "Never",
        ],
    ),
    (
        "alloc",
        &[
            "Allocator",
            "Buffer",
            "OutOfMemory",
            "Arena",
            "appendGrowing",
            "String",
        ],
    ),
    ("std::io", &["Stdin", "Stdout", "ReadError", "WriteError"]),
    (
        "std::net",
        &[
            "TcpStream",
            "serve",
            "withConnection",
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
            "ProbeRead",
            "ProbeWrite",
            "LampWrite",
            "EventsQuery",
            "OverrunAck",
            "LineConfigure",
            "withLine",
        ],
    ),
    ("std::thread", &["Threads", "parallel"]),
    ("std::time", &["MonoNow", "WallNow", "ClockError"]),
    ("std::random", &["Entropy", "RandomError"]),
    (
        "std::fs",
        &[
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
];
pub fn module(path: &str) -> bool {
    LIBRARIES.iter().any(|(m, _)| *m == path) || SOURCES.iter().any(|s| s.module == path)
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
pub fn resolve(path: &str) -> Result<String, String> {
    if let Some((module, name)) = path.rsplit_once("::")
        && let Some(src) = SOURCES
            .iter()
            .find(|s| s.module == module && s.exports.contains(&name))
    {
        return Ok(src.symbol(name));
    }
    if let Some((m, name)) = path.rsplit_once("::")
        && LIBRARIES
            .iter()
            .any(|(n, items)| *n == m && items.contains(&name))
    {
        return Ok(match (m, name) {
            ("std::board::chipA", "withLine") => crate::host::LINE.into(),
            ("std::net", "serve") => crate::host::SERVE.into(),
            ("std::net", "withConnection") => crate::host::CONNECT.into(),
            ("std::thread", "parallel") => crate::host::PARALLEL.into(),
            ("std::io", "Stdout")
            | ("std::board::chipA" | "std::net" | "std::thread" | "std::random" | "std::time", _) =>
            {
                format!("{}{name}", crate::host::PREFIX)
            }
            _ => name.into(),
        });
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

pub fn check_flat(sources: &crate::explicit::sources::Sources) -> Result<(), String> {
    use crate::syntax::lexer::{self, Token};
    for (path, text, _) in sources.files() {
        let mut tokens = lexer::lex(text, &mut vec![]);
        let imports = flat_imports(&mut tokens);
        // In the flat resolver these types are supplied by source
        // declarations, including declarations from imported files.
        for (start, t, _) in tokens {
            if let Token::Name(word) = t
                && optional(word)
                && !matches!(
                    word,
                    "OpenError"
                        | "CloseError"
                        | "SyncError"
                        | "PathPolicy"
                        | "File"
                        | "parallel"
                        | "Threads"
                        | "Entropy"
                        | "WallNow"
                        | "MonoNow"
                )
            {
                let full = origin(word);
                let (module, _) = full.rsplit_once("::").unwrap();
                if !imports.contains(module) {
                    return Err(format!(
                        "{}:{}: {word} requires an explicit use of {full}",
                        path.display(),
                        1 + text[..start].matches('\n').count()
                    ));
                }
            }
        }
    }
    Ok(())
}

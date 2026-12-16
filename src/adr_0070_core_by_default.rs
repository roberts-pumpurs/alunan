pub use crate::host::declarations;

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
    (
        "std::io",
        &[
            "Stdin",
            "Stdout",
            "ReadError",
            "WriteError",
            "writeAll",
            "readExact",
        ],
    ),
    (
        "std::net",
        &[
            "NetAccept",
            "NetConnect",
            "NetReceive",
            "NetSend",
            "NetClose",
            "sendAll",
            "readExact",
        ],
    ),
    (
        "std::board::chipA",
        &[
            "ProbeRead",
            "LampWrite",
            "EventsQuery",
            "OverrunAck",
            "LineConfigure",
        ],
    ),
    ("std::thread", &["Threads", "parallel"]),
    ("std::time", &["MonoNow", "WallNow"]),
    ("std::random", &["Entropy", "fillAll"]),
    ("std::encoding", &["Encoding"]),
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
    LIBRARIES.iter().any(|(m, _)| *m == path)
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
    if let Some((m, name)) = path.rsplit_once("::")
        && LIBRARIES
            .iter()
            .any(|(n, items)| *n == m && items.contains(&name))
    {
        return Ok(match (m, name) {
            ("std::thread", "parallel") => crate::host::PARALLEL.into(),
            ("std::io", "readExact") => "zzAluHoststdinExact".into(),
            ("std::io", "Stdout" | "writeAll")
            | (
                "std::board::chipA" | "std::net" | "std::thread" | "std::random" | "std::time"
                | "std::encoding",
                _,
            ) => {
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
                        | "Encoding"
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

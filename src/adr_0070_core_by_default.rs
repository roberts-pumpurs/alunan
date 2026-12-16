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
    ("std::io", &["Stdin", "Stdout", "ReadError", "WriteError"]),
    (
        "std::net",
        &[
            "NetAccept",
            "NetConnect",
            "NetReceive",
            "NetSend",
            "NetClose",
        ],
    ),
    ("std::thread", &["Threads", "parallel"]),
    ("std::time", &["MonoNow", "WallNow"]),
    ("std::random", &["Entropy"]),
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
            ("std::io", "Stdout")
            | ("std::net" | "std::thread" | "std::random" | "std::time" | "std::encoding", _) => {
                format!("{}{name}", crate::host::PREFIX)
            }
            _ => name.into(),
        });
    }
    Err(format!("unknown toolchain path {path}"))
}

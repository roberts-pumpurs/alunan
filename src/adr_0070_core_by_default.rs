use std::collections::BTreeSet;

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
        "std::fs",
        &[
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
        return Ok(name.into());
    }
    Err(format!("unknown toolchain path {path}"))
}
pub fn declarations(_items: &BTreeSet<String>) -> Result<String, String> {
    Ok(String::new())
}

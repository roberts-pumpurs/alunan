use std::collections::BTreeSet;

pub fn distinct(bytes: &[u8]) -> u32 {
    let words: BTreeSet<_> = bytes
        .split(u8::is_ascii_whitespace)
        .filter(|part| !part.is_empty())
        .collect();
    words.len().try_into().unwrap_or(u32::MAX)
}

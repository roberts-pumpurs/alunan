use std::collections::HashMap;

pub fn peak_frequency(bytes: &[u8]) -> u32 {
    let mut counts = HashMap::new();
    for word in bytes
        .split(u8::is_ascii_whitespace)
        .filter(|w| !w.is_empty())
    {
        let count = counts.entry(word).or_insert(0u32);
        *count = count.saturating_add(1);
    }
    counts.into_values().max().unwrap_or(0)
}

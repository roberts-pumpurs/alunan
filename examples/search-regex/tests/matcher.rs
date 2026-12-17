pub struct Pattern(u8);

pub fn compile(pattern: &[u8]) -> Result<Pattern, u32> {
    eprintln!("probe: compile");
    match pattern {
        [byte] if byte.is_ascii_alphabetic() => Ok(Pattern(*byte)),
        _ => Err(2),
    }
}

pub fn find(pattern: &Pattern, input: &[u8]) -> Result<u32, u32> {
    let at = input.iter().position(|&b| b == pattern.0).ok_or(3u32)?;
    // Narrow the offset so a short input can trigger the caller's overflow path.
    u8::try_from(at).map(u32::from).map_err(|_| 4)
}

impl Drop for Pattern {
    fn drop(&mut self) {
        eprintln!("probe: release");
    }
}

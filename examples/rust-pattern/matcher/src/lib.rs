use regex::bytes::Regex;

const INVALID_UTF8: u32 = 1;
const INVALID_PATTERN: u32 = 2;
const NO_MATCH: u32 = 3;
const OFFSET_OVERFLOW: u32 = 4;

pub struct Pattern(Regex);

pub fn compile(pattern: &[u8]) -> Result<Pattern, u32> {
    let source = std::str::from_utf8(pattern).map_err(|_| INVALID_UTF8)?;
    Regex::new(source).map(Pattern).map_err(|_| INVALID_PATTERN)
}

pub fn find(pattern: &Pattern, input: &[u8]) -> Result<u32, u32> {
    let hit = pattern.0.find(input).ok_or(NO_MATCH)?;
    u32::try_from(hit.start()).map_err(|_| OFFSET_OVERFLOW)
}

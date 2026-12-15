use crate::{adr_0025_bytes_and_text::read_line, compiler::Program};
use std::io::{self, Write};

// Stdin framing belongs to the host until the streaming pilot compiles.
pub fn run(program: &Program, pattern: &[u8]) -> Result<u8, String> {
    if pattern.is_empty() || pattern.contains(&b'\n') {
        return Err("expected a nonempty pattern without a newline".into());
    }
    let reporter = program.reporter()?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    let mut found = false;
    while read_line(&mut input, &mut line).map_err(|e| format!("read failed: {e}"))? {
        found |= reporter
            .report(&line, pattern, &mut output)
            .map_err(|e| format!("write failed: {e}"))?;
    }
    output.flush().map_err(|e| format!("write failed: {e}"))?;
    Ok(if found { 0 } else { 1 })
}

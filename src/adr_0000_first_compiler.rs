use crate::{adr_0025_bytes_and_text::read_line, compiler::Program};
use std::io::{self, Write};

// Select the input protocol from the checked entry signature.
pub fn run(program: &Program, pattern: &[u8]) -> Result<u8, String> {
    if pattern.is_empty() || pattern.contains(&b'\n') {
        return Err("expected a nonempty pattern without a newline".into());
    }
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let found = if let Some(result) = program.stream(pattern, &mut input, &mut output) {
        use crate::stream::Failure;
        result.map_err(|error| match error {
            Failure::Read(kind) => format!("read failed: {kind}"),
            Failure::Write(kind) => format!("write failed: {kind}"),
            Failure::OutOfMemory => "out of memory".to_owned(),
            Failure::Full => "buffer full".to_owned(),
            Failure::LineTooLong => "read failed: line too long".to_owned(),
        })?
    } else {
        let reporter = program.reporter()?;
        let mut line = Vec::new();
        let mut found = false;
        while read_line(&mut input, &mut line).map_err(|e| format!("read failed: {e}"))? {
            found |= reporter
                .report(&line, pattern, &mut output)
                .map_err(|e| format!("write failed: {e}"))?;
        }
        found
    };
    output.flush().map_err(|e| format!("write failed: {e}"))?;
    Ok(if found { 0 } else { 1 })
}

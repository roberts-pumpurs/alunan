use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

fn decode() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut header = [0; 2];
    let mut payload = [0; 1024];

    while !input.fill_buf()?.is_empty() {
        input.read_exact(&mut header)?;
        let len = usize::from(u16::from_be_bytes(header));
        if len > payload.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        input.read_exact(&mut payload[..len])?;
        output.write_all(&payload[..len])?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match decode() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(2),
    }
}

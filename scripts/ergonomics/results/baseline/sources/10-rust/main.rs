use std::io::{self, Read, Write};
use std::process::ExitCode;

fn acquire(lease: &[u8]) -> io::Result<bool> {
    io::stdout().write_all(lease)?;
    io::stdout().flush()?;
    let mut reply = [0];
    io::stdin().read_exact(&mut reply)?;
    Ok(reply[0] == b'+')
}

fn main() -> io::Result<ExitCode> {
    if !acquire(b"A")? {
        return Ok(ExitCode::from(2));
    }
    if !acquire(b"B")? {
        io::stdout().write_all(b"a")?;
        return Ok(ExitCode::from(2));
    }
    io::stdout().write_all(b"!ba")?;
    Ok(ExitCode::SUCCESS)
}

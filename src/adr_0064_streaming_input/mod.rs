use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Failure {
    Read(io::ErrorKind),
    LineTooLong,
    ReadBinding,
    WriteBinding,
    OutOfMemory,
    Full,
    Overflow,
    BoundsError,
    Panic(u8),
    Utf8 { offset: usize, incomplete: bool },
    Variant(crate::data::Errors, usize),
    Write(io::ErrorKind),
}

pub fn read(input: &mut dyn io::Read, into: &mut [u8]) -> Result<usize, Failure> {
    if into.is_empty() {
        return Ok(0);
    }
    loop {
        match input.read(into) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Failure::Read(e.kind())),
            Ok(n) if n <= into.len() => return Ok(n),
            Ok(_) => return Err(Failure::ReadBinding),
        }
    }
}

#[cfg(test)]
mod tests;

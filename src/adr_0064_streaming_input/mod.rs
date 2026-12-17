use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Failure {
    Read(io::ErrorKind),
    LineTooLong,
    ReadCancelled,
    WriteCancelled,
    WriteClosed,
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

impl Failure {
    // ErrorKind has no distinct cancellation variant.
    pub fn from_read(error: io::Error) -> Self {
        if error.raw_os_error() == Some(rustix::io::Errno::CANCELED.raw_os_error()) {
            Self::ReadCancelled
        } else {
            Self::Read(error.kind())
        }
    }

    pub fn from_write(error: io::Error) -> Self {
        if error.raw_os_error() == Some(rustix::io::Errno::CANCELED.raw_os_error()) {
            Self::WriteCancelled
        } else if error.raw_os_error() == Some(rustix::io::Errno::BADF.raw_os_error()) {
            Self::WriteClosed
        } else {
            Self::Write(error.kind())
        }
    }
}

pub fn read(input: &mut dyn io::Read, into: &mut [u8]) -> Result<usize, Failure> {
    if into.is_empty() {
        return Ok(0);
    }
    loop {
        match input.read(into) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Failure::from_read(e)),
            Ok(n) if n <= into.len() => return Ok(n),
            Ok(_) => return Err(Failure::ReadBinding),
        }
    }
}

#[cfg(test)]
mod tests;

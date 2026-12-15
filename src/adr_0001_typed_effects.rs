use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Output,
    Alloc,
}

pub trait Output {
    fn line(&mut self, bytes: &[u8]) -> io::Result<()>;
}

impl<W: Write> Output for W {
    fn line(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write_all(bytes)?;
        self.write_all(b"\n")
    }
}

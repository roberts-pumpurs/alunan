use crate::compiler::Program;
use std::io;

// StdinLock may read ahead. A one-byte request must leave the following
// byte available to another reader of the inherited descriptor.
struct CommandInput;

impl io::Read for CommandInput {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(rustix::io::read(io::stdin(), buf)?)
    }
}

pub fn run(program: &Program, argv: &[&[u8]]) -> Result<u8, String> {
    let status = program
        .command_outcome(
            argv,
            &mut CommandInput,
            &mut io::stdout().lock(),
            &mut io::stderr().lock(),
            &mut crate::allocation::System,
        )
        .ok_or(crate::compiler::ENTRY_ERROR)?;
    Ok(status.unwrap_or(crate::adr_0047_abort::STATUS))
}

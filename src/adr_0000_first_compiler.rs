use crate::{
    adr_0025_bytes_and_text::read_line,
    compiler::Program,
    data::{ResultShape, Ty},
    effects::Effect,
};
use std::io::{self, BufReader, Write};

// StdinLock may read ahead. A one-byte request must leave the following
// byte available to another reader of the inherited descriptor.
struct CommandInput;

impl io::Read for CommandInput {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(rustix::io::read(io::stdin(), buf)?)
    }
}

impl Program {
    pub fn stream_entry(&self, allocators: usize) -> Option<usize> {
        self.signatures.iter().position(|f| {
            f.name == "main"
                && matches!(f.params.first(), Some((_, Ty::Bytes)))
                && f.params[1..]
                    .iter()
                    .all(|(_, t)| matches!(t, Ty::Allocator(_)))
                && f.params.len() - 1 <= allocators
                && matches!(f.result, Ty::Result(ResultShape::BOOL, _))
        })
    }

    pub fn reporter_entry(&self) -> Result<usize, &'static str> {
        let entry = self
            .signatures
            .iter()
            .position(|f| f.name == "main")
            .or_else(|| {
                self.signatures
                    .iter()
                    .position(|f| self.aliases.visibility.root_report(f))
            })
            .ok_or("expected a main or report function")?;
        let sig = &self.signatures[entry];
        if sig.policy.is_some()
            || !sig.callbacks.is_empty()
            || !sig
                .params
                .iter()
                .map(|(_, ty)| *ty)
                .eq([Ty::Bytes, Ty::Bytes])
            || sig.result != Ty::REPORT
        {
            return Err(
                "expected a command main(argv: &[Bytes], ...) -> Int or Never, a streaming main with a pattern and at most one allocator, or (Bytes, Bytes) -> Result<Bool, WriteError>",
            );
        }
        if sig.needs.contains(&Effect::Stdin) {
            return Err(
                "stdin requires a streaming main(Bytes) -> Result<Bool, ReadError | WriteError>",
            );
        }
        if sig.needs.iter().any(|e| matches!(e, Effect::User(_))) {
            return Err("install a handler for each user-defined effect at the entry point");
        }
        Ok(entry)
    }
}

// Select the input protocol from the checked entry signature.
pub fn run(program: &Program, argv: &[&[u8]]) -> Result<u8, String> {
    let mut input = CommandInput;
    let mut diagnostics = io::stderr().lock();
    let mut output = io::stdout().lock();
    if let Some(status) = program.command_outcome(
        argv,
        &mut input,
        &mut output,
        &mut diagnostics,
        &mut crate::allocation::System,
    ) {
        return Ok(status.unwrap_or(crate::adr_0047_abort::STATUS));
    }
    let [_, pattern] = argv else {
        return Err("this entry point expects one pattern".into());
    };
    if pattern.is_empty() || pattern.contains(&b'\n') {
        return Err("expected a nonempty pattern without a newline".into());
    }
    let found = if let Some(result) = program.stream_outcome(
        pattern,
        &mut input,
        &mut output,
        &mut diagnostics,
        &mut [&mut crate::allocation::System],
    ) {
        let Ok(result) = result else {
            return Ok(crate::adr_0047_abort::STATUS);
        };
        use crate::stream::Failure;
        result.map_err(|error| match error {
            Failure::ReadCancelled => "read failed: cancelled".into(),
            Failure::WriteCancelled => "write failed: cancelled".into(),
            Failure::ReadBinding => "read failed: invalid provider count".into(),
            Failure::WriteBinding => "write failed: invalid provider count".into(),
            Failure::Read(kind) => format!("read failed: {kind}"),
            Failure::Write(kind) => format!("write failed: {kind}"),
            Failure::OutOfMemory => "out of memory".to_owned(),
            Failure::Full => "buffer full".to_owned(),
            Failure::Overflow => "offset overflow".to_owned(),
            Failure::Variant(_, _) => "unhandled enum error in streaming entry".into(),
            Failure::Utf8 { offset, incomplete } => format!(
                "{} UTF-8 at byte {offset}",
                if incomplete { "incomplete" } else { "invalid" }
            ),
            Failure::Panic(code) => format!("panic code {code}"),
            Failure::BoundsError => "byte index out of bounds".to_owned(),
            Failure::LineTooLong => "read failed: line too long".to_owned(),
        })?
    } else {
        let reporter = program.reporter()?;
        let mut input = BufReader::new(input);
        let mut line = Vec::new();
        let mut found = false;
        while read_line(&mut input, &mut line).map_err(|e| format!("read failed: {e}"))? {
            let Ok(result) = reporter.report_outcome(&line, pattern, &mut output, &mut diagnostics)
            else {
                return Ok(crate::adr_0047_abort::STATUS);
            };
            found |= result.map_err(|e| format!("write failed: {e}"))?;
        }
        found
    };
    output.flush().map_err(|e| format!("write failed: {e}"))?;
    Ok(if found { 0 } else { 1 })
}

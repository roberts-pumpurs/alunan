use super::Failure;
use crate::compiler::compile;
use std::io::{self, ErrorKind, Read};

const STREAM: &str = include_str!("../../examples/stream.alu");

struct ShortReads<'a> {
    remaining: &'a [u8],
    limit: usize,
    fail_at_end: bool,
}

impl Read for ShortReads<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining.is_empty() && self.fail_at_end {
            return Err(ErrorKind::ConnectionReset.into());
        }
        let count = buf.len().min(self.limit);
        self.remaining.read(&mut buf[..count])
    }
}

#[test]
fn short_reads_preserve_split_patterns_raw_bytes_and_the_final_line() {
    let draft = include_str!("../../examples/grep.alu");
    let helpers = crate::compiler::helpers(STREAM);
    assert!(draft.ends_with(&helpers[helpers.find("fn report(").unwrap()..]));
    assert!(draft.contains(&STREAM[..STREAM.find("\n\n").unwrap()]));
    let program = compile(STREAM).unwrap();
    let bytes = b"xxxxxxxarkyyyyyyy\n\nark\0\xff\r\noak\nark ark\nbark";
    for limit in 1..=bytes.len() {
        let mut reader = ShortReads {
            remaining: bytes,
            limit,
            fail_at_end: false,
        };
        let mut out = vec![];
        assert_eq!(
            program.stream(b"ark", &mut reader, &mut out),
            Some(Ok(true))
        );
        assert_eq!(
            out, b"xxxxxxxarkyyyyyyy\nark\0\xff\r\nark ark\nbark\n",
            "read size {limit}"
        );
    }
    for mut bytes in [&b""[..], b"\n", b"a\nrk", b"quiet\n"] {
        let mut out = vec![];
        assert_eq!(
            program.stream(b"ark", &mut bytes, &mut out),
            Some(Ok(false))
        );
        assert!(out.is_empty());
    }
}

#[test]
fn unavailable_output_is_distinct_from_a_broken_pipe_and_other_errors() {
    struct Closed;
    impl crate::effects::HostOutput for Closed {
        fn line(&mut self, _: &[u8]) -> io::Result<()> {
            Err(rustix::io::Errno::BADF.into())
        }
    }
    let program = compile(STREAM).unwrap();
    assert_eq!(
        program.stream(b"ark", &mut &b"ark\n"[..], &mut Closed),
        Some(Err(Failure::WriteClosed))
    );
    assert_ne!(
        Failure::from_write(ErrorKind::BrokenPipe.into()),
        Failure::WriteClosed
    );
    assert_ne!(
        Failure::from_write(ErrorKind::Other.into()),
        Failure::WriteClosed
    );
}

#[test]
fn cancelled_streams_preserve_the_cause_across_handlers() {
    struct Cancelled;
    impl Read for Cancelled {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(rustix::io::Errno::CANCELED.into())
        }
    }
    impl io::Write for Cancelled {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(rustix::io::Errno::CANCELED.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let program = compile(STREAM).unwrap();
    assert_eq!(
        program.stream(b"ark", &mut Cancelled, &mut Vec::new()),
        Some(Err(Failure::ReadCancelled))
    );
    assert_eq!(
        program.stream(b"ark", &mut &b"ark\n"[..], &mut Cancelled),
        Some(Err(Failure::WriteCancelled))
    );
}

#[test]
fn errors_stop_the_loop_without_reporting_an_unfinished_line() {
    let program = compile(STREAM).unwrap();
    let mut input = ShortReads {
        remaining: b"ark\nbark",
        limit: 1,
        fail_at_end: true,
    };
    let mut output = vec![];
    assert_eq!(
        program.stream(b"ark", &mut input, &mut output),
        Some(Err(Failure::Read(ErrorKind::ConnectionReset)))
    );
    assert_eq!(output, b"ark\n");
    input.remaining = b"ark\nbark";
    assert_eq!(
        program.stream(b"ark", &mut input, &mut &mut [][..]),
        Some(Err(Failure::Write(ErrorKind::WriteZero)))
    );
    assert_eq!(input.remaining, b"bark");
}

#[test]
fn a_stateful_source_can_replace_stdin_and_forward_a_mutable_argument() {
    let source = STREAM
        .replace("needs Stdin, Stdout, Stall", "needs Stdout, Stall")
        .replace(
            "handle (handle search(pattern, alloc) with StandardInput) with Terminal",
            "
            let mut data = [97u8; 3];
            data[1] = 114u8;
            data[2] = 107u8;
            let mut position = 0;
            handle (handle search(pattern, alloc) with Replay(&mut data, &mut position)) with Terminal",
        )
        + "
        fn put(buf: &mut [u8], value: u8) -> Result<{ k: usize | k <= buf.len() }, ReadError> {
            if buf.len() == 0 { return Ok(0); }
            buf[0] = value;
            Ok(1)
        }
        handler Replay(source: &mut [u8], cursor: &mut usize) implements Input {
            fn read(dest: &mut [u8]) -> Result<{ count: usize | count <= dest.len() }, ReadError> {
                if cursor < source.len() {
                    let n = put(&mut dest, source[cursor])?;
                    cursor += 1;
                    return Ok(n);
                }
                Ok(0)
            }
        }";
    let p = compile(&source).unwrap();
    let mut input = &b"untouched"[..];
    let mut output = Vec::new();
    assert_eq!(p.stream(b"ark", &mut input, &mut output), Some(Ok(true)));
    assert_eq!(output, b"ark\n");
    assert_eq!(input, b"untouched");
}

fn reject(source: &str, message: &str) {
    let Err(err) = compile(source) else {
        panic!("accepted {source}")
    };
    assert!(
        err.message.contains(message),
        "expected {message}, got {err:?}"
    );
}

#[test]
fn the_read_bound_is_checked_on_every_return_and_follows_the_named_parameter() {
    reject(
        &STREAM.replace(
            "Stdin.read(&mut into)",
            "if into.len() == 0 { return Ok(1); } Ok(0)",
        ),
        "read count fits",
    );
    reject("fn bad(a: &mut [u8], b: &mut [u8]) -> Result<{ n: usize | n <= a.len() }, ReadError> needs Stdin {
        Stdin.read(&mut b)
    }", "read count fits");
    reject(
        &STREAM.replace("n <= into.len()", "m <= into.len()"),
        "read count bounded",
    );
    reject(
        &STREAM.replacen("{ n: usize | n <= into.len() }", "usize", 1),
        "does not match Input.read",
    );
    // Keep the first failing loop iteration within the solver's work limit.
    let small = STREAM.replace("8192", "2");
    reject(
        &small.replace("{ n: usize | n <= into.len() }", "usize"),
        "cannot prove the byte index",
    );
    reject(
        &small.replace("while i < n", "while i <= n"),
        "cannot prove the byte index",
    );
}

#[test]
fn require_both_host_permissions_and_stall_through_calls() {
    for (from, to, message) in [
        ("needs Stdin {", "{", "Stdin.read requires Stdin"),
        (
            "Stdin, Stdout, Stall",
            "Stdout, Stall",
            "StandardInput.read requires Stdin",
        ),
        (
            "Input, Output, Stall",
            "Input, Output",
            "stream loop requires Stall",
        ),
        (
            "Stdin, Stdout, Stall",
            "Stdin, Stdout",
            "search requires Stall",
        ),
    ] {
        reject(&STREAM.replace(from, to), message);
    }
    reject(
        "fn read(buf: &mut [u8]) -> Result<Bool, WriteError> needs Stdin {
        discard Stdin.read(&mut buf)?;
        Ok(false)
    }",
        "cannot propagate ReadError",
    );
    reject(
        "fn bad() -> Unit needs Stall { loop {} }",
        "unconditional read",
    );
    reject(
        "fn bad() -> Unit { let mut n = 0; while n < 2 { n += 1; if n == 1 { n = 0; } } }",
        "loop progress",
    );
}

#[test]
fn array_arguments_are_exclusive_and_slices_are_checked_before_the_call() {
    for (body, message) in [
        ("pair(&mut b, &mut b);", "already borrowed"),
        ("mixed(&b[0..1], &mut b);", "already borrowed"),
        ("mixed(&b[1..0], &mut c);", "slice range"),
        ("mixed(&b[0..3], &mut c);", "slice range"),
        (
            "let view = &b[0..1]; b[0] = 2u8; discard view.len();",
            "borrowed bytes",
        ),
        (
            "let data = [0u8; 2]; pair(&mut b, &mut data);",
            "mutable byte array",
        ),
    ] {
        reject(
            &format!(
                "
            fn pair(x: &mut [u8], y: &mut [u8]) -> Unit {{}}
            fn mixed(x: Bytes, y: &mut [u8]) -> Unit {{}}
            fn id(x: Bytes) -> Bytes {{ x }}
            fn test() -> Unit {{
                let mut b = [0u8; 2];
                let mut c = [0u8; 2];
                {body}
            }}"
            ),
            message,
        );
    }
}

#[test]
fn shared_arguments_can_overlap_but_a_later_handler_cannot_refill_the_array() {
    compile(
        "fn both(a: Bytes, b: Bytes) -> Unit {}
        fn test() -> Unit {
            let buf = [1u8; 3];
            both(&buf[0..2], &buf[1..buf.len()]);
        }",
    )
    .unwrap();
    reject(
        "effect Fill { fn run() -> Bool; }
        handler Clear(a: &mut [u8]) implements Fill {
            fn run() -> Bool { if a.len() > 0 { a[0] = 0u8; } true }
        }
        fn both(a: Bytes, b: Bool) -> Unit {}
        fn test() -> Unit {
            let mut buf = [1u8; 3];
            both(&buf[0..2], handle Fill.run() with Clear(&mut buf));
        }",
        "already borrowed",
    );
}

#[test]
fn the_host_retries_interruption_and_rejects_an_impossible_count() {
    struct InvalidReader(bool);
    impl Read for InvalidReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0 {
                self.0 = false;
                return Err(ErrorKind::Interrupted.into());
            }
            Ok(buf.len() + 1)
        }
    }
    let mut reader = InvalidReader(true);
    assert_eq!(
        super::read(&mut reader, &mut [0; 1]),
        Err(Failure::ReadBinding)
    );
}

const PILOT: &str = include_str!("../../examples/grep.alu");

#[test]
fn grep_pilot_preserves_bytes_at_each_read_size() {
    let p = compile(PILOT).unwrap();
    for (bytes, want) in [
        (&b""[..], &b""[..]),
        (b"quiet\n", b""),
        (b"bark\nark ark\noak\n", b"bark\nark ark\n"),
        (b"bark", b"bark\n"),
        (b"ark\r\n", b"ark\r\n"),
        (b"ark\0\n", b"ark\0\n"),
        (b"ark\nark\n", b"ark\nark\n"),
        (b"ark\nbark", b"ark\nbark\n"),
        (b"xxxxxxxarkyyyyyyy\n", b"xxxxxxxarkyyyyyyy\n"),
        (b"ark\n\n\nark\xff\n", b"ark\nark\xff\n"),
    ] {
        for limit in [1, 8, usize::MAX] {
            let mut reader = ShortReads {
                remaining: bytes,
                limit,
                fail_at_end: false,
            };
            let mut out = vec![];
            let mut err = vec![];
            let code = p.command(
                &[b"grep", b"ark"],
                &mut reader,
                &mut out,
                &mut err,
                &mut crate::allocation::System,
            );
            assert_eq!(code, Some(want.is_empty() as u8), "{err:?}");
            assert_eq!(out, want);
            assert!(err.is_empty());
        }
    }
}

#[test]
fn grep_pilot_validates_before_reading_and_survives_a_failed_diagnostic() {
    let p = compile(PILOT).unwrap();
    for argv in [
        &[&b"grep"[..]][..],
        &[b"grep", b"a", b"b"],
        &[b"grep", b""],
        &[b"grep", b"ark\n"],
        &[b"grep", b"\nark"],
    ] {
        let mut input = &b"unread"[..];
        let mut out = vec![];
        let mut err = vec![];
        assert_eq!(
            p.command(
                argv,
                &mut input,
                &mut out,
                &mut err,
                &mut crate::allocation::System
            ),
            Some(2)
        );
        assert_eq!(input, b"unread");
        assert!(out.is_empty());
        let want = if argv.len() == 2 {
            &b"grep: expected a nonempty pattern without a newline\n"[..]
        } else {
            b"usage: grep PATTERN\n"
        };
        assert_eq!(err, want);
        assert_eq!(
            p.command(
                argv,
                &mut input,
                &mut out,
                &mut &mut [][..],
                &mut crate::allocation::System
            ),
            Some(2)
        );
    }
}

#[test]
fn grep_pilot_rejects_unsafe_changes_before_execution() {
    for (from, to, reason) in [
        (
            "if !validPattern(pattern)",
            "if false",
            "cannot prove validPattern",
        ),
        ("argv.len() != 2", "argv.len() == 2", "index"),
        (
            "if report(line, pattern)?",
            "pending.clear(); if report(line, pattern)?",
            "borrowed bytes",
        ),
        (
            "Err(error: WriteError) => fail(b\"grep: write failed\"),",
            "",
            "WriteError",
        ),
        (
            "defer Buffer.free(move pending, alloc);",
            "",
            "without Buffer.free",
        ),
    ] {
        let err = compile(&PILOT.replace(from, to)).err().unwrap();
        assert!(err.message.contains(reason), "{err:?}");
    }
    let fake = "effect Output { fn line(x: Bool) -> Result<Unit, WriteError>; }
        fn main(argv: &[Bytes]) -> Int needs Output { discard Output.line(true); 0 }";
    assert!(
        compile(fake)
            .err()
            .unwrap()
            .message
            .contains("requires a handler")
    );
}

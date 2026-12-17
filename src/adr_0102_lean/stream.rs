// The interpreter is private to the binary. tests/lean.py runs this probe
// against the same source it gives dump-c and dump-lean.
use crate::{
    allocation::{Allocator, System},
    compiler::compile,
    effects::HostOutput,
    stream::Failure,
};
use std::io::{self, Read};

struct Chunks<'a> {
    remaining: &'a [u8],
    first: usize,
    cancelled: bool,
}

impl Read for Chunks<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.remaining.is_empty() && self.cancelled {
            print!(" read {} Cancelled", into.len());
            return Err(rustix::io::Errno::CANCELED.into());
        }
        let n = self.first.min(self.remaining.len()).min(into.len());
        self.first = usize::MAX;
        let (chunk, rest) = self.remaining.split_at(n);
        self.remaining = rest;
        into[..n].copy_from_slice(chunk);
        print!(" read {} {chunk:?}", into.len());
        Ok(n)
    }
}

struct Lines {
    broken_pipe: bool,
}

impl HostOutput for Lines {
    fn line(&mut self, bytes: &[u8]) -> io::Result<()> {
        print!(" write {bytes:?}");
        if self.broken_pipe {
            print!(" BrokenPipe");
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(())
    }
}

struct Blocks {
    requests: usize,
    fail: usize,
    live: std::collections::HashMap<*const u8, usize>,
}

impl Allocator for Blocks {
    fn allocate(&mut self, size: usize) -> Result<Vec<u8>, Failure> {
        self.requests += 1;
        print!(" alloc {size}");
        if self.requests == self.fail {
            print!(" failed");
            return Err(Failure::OutOfMemory);
        }
        let block = System.allocate(size)?;
        assert!(self.live.insert(block.as_ptr(), self.requests).is_none());
        Ok(block)
    }

    fn free(&mut self, block: Vec<u8>) {
        let request = self.live.remove(&block.as_ptr()).unwrap();
        print!(" free {request} {block:?}");
        System.free(block);
    }
}

#[test]
#[ignore = "tests/lean.py compares the trace with Lean and C"]
fn interpreter_trace() {
    let path =
        std::env::var_os("ALUNAN_TEST_STREAM").unwrap_or_else(|| "examples/stream.alu".into());
    let source = std::fs::read_to_string(path).unwrap();
    let program = compile(&source).unwrap();
    let trace = |case: &str, remaining: &[u8], first, fail| {
        let mut input = Chunks {
            remaining,
            first,
            cancelled: case == "cancelled",
        };
        let mut output = Lines {
            broken_pipe: case == "brokenPipe",
        };
        let mut blocks = Blocks {
            requests: 0,
            fail,
            live: Default::default(),
        };
        print!("\ntrace {case}");
        let result =
            program.stream_with_allocators(b"a", &mut input, &mut output, &mut [&mut blocks]);
        println!(" {result:?}");
        assert!(blocks.live.is_empty());
    };
    for cut in 1..=5 {
        trace(&format!("success {cut}"), b"abc\na", cut, 0);
    }
    for request in 1..=2 {
        trace(&format!("refusal {request}"), b"abc\na", 2, request);
    }
    trace("cancelled", b"a", 1, 0);
    trace("brokenPipe", b"a", 1, 0);
}

#[test]
#[ignore = "tests/lean.py compares the trace with Lean and C"]
fn scan_trace() {
    let path = std::env::var_os("ALUNAN_TEST_SCAN")
        .unwrap_or_else(|| "tests/programs/fallible-cursor.alu".into());
    let source = std::fs::read_to_string(path).unwrap();
    let program = compile(&source).unwrap();
    let cases = std::env::var("ALUNAN_TEST_CASES").unwrap_or_else(|_| "cancellation 0 0 0".into());
    for case in cases.lines() {
        let mut fields = case.split_whitespace();
        let name = fields.next().unwrap();
        let mode: usize = fields.next().unwrap().parse().unwrap();
        let fail = fields.next().unwrap().parse().unwrap();
        let broken_pipe = fields.next().unwrap() == "1";
        let mut blocks = Blocks {
            requests: 0,
            fail,
            live: Default::default(),
        };
        print!("\ntrace {name}");
        let result = program.command(
            &[b"scan".as_slice(), b"x", b"y"][..=mode],
            &mut io::empty(),
            &mut Lines { broken_pipe },
            &mut io::sink(),
            &mut blocks,
        );
        let status = result.unwrap();
        println!(" {status}");
        if name == "cancellation" {
            assert_eq!(status, 1);
            assert_eq!(blocks.requests, 2);
        }
        assert!(blocks.live.is_empty());
    }
}

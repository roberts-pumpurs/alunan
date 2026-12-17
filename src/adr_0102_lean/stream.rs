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
}

impl Read for Chunks<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let n = self.first.min(self.remaining.len()).min(into.len());
        self.first = usize::MAX;
        let (chunk, rest) = self.remaining.split_at(n);
        self.remaining = rest;
        into[..n].copy_from_slice(chunk);
        print!(" read {} {chunk:?}", into.len());
        Ok(n)
    }
}

struct Lines;

impl HostOutput for Lines {
    fn line(&mut self, bytes: &[u8]) -> io::Result<()> {
        print!(" write {bytes:?}");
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
#[ignore = "tests/lean.py supplies the source and compares the trace with Lean and C"]
fn interpreter_trace() {
    let source = std::fs::read_to_string(std::env::var_os("ALUNAN_TEST_STREAM").unwrap()).unwrap();
    let program = compile(&source).unwrap();
    for (first, fail) in [(1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (2, 1), (2, 2)] {
        let mut input = Chunks {
            remaining: b"abc\na",
            first,
        };
        let mut blocks = Blocks {
            requests: 0,
            fail,
            live: Default::default(),
        };
        print!("\ntrace {first} {fail}");
        let result =
            program.stream_with_allocators(b"a", &mut input, &mut Lines, &mut [&mut blocks]);
        println!(" {result:?}");
        assert!(blocks.live.is_empty());
    }
}

use super::{Allocator, Buffer, System};
use crate::effects::FailingLine;
use crate::{compiler::compile, stream::Failure};
use std::io::{self, ErrorKind, Read};

const STREAM: &str = include_str!("../../examples/stream.alu");
#[test]
fn allocation_permission_crosses_helper_boundaries() {
    let source = "fn outer() -> Bool { middle() }
            fn middle() -> Bool needs Alloc { inner() }
            fn inner() -> Bool needs Alloc { true }";
    let Err(err) = compile(source) else {
        panic!("missed an allocation requirement")
    };
    assert_eq!(&source[err.span], "middle()");
    assert!(err.message.contains("requires Alloc"));
    compile(&source.replace("outer() -> Bool", "outer() -> Bool needs Alloc")).unwrap();
}

#[derive(Default)]
struct Counting {
    requests: Vec<usize>,
    released: Vec<Vec<u8>>,
    fail_at: Option<usize>,
}

impl Allocator for Counting {
    fn allocate(&mut self, size: usize) -> Result<Vec<u8>, Failure> {
        self.requests.push(size);
        if self.fail_at == Some(self.requests.len()) {
            return Err(Failure::OutOfMemory);
        }
        System.allocate(size)
    }

    fn free(&mut self, block: Vec<u8>) {
        self.released.push(block);
    }
}

#[test]
fn complete_lines_borrow_the_chunk_even_when_the_allocator_refuses_every_request() {
    let program = compile(STREAM).unwrap();
    let mut allocator = Counting {
        fail_at: Some(1),
        ..Default::default()
    };
    let mut output = Vec::new();
    let result = program.stream_with_allocators(
        b"ark",
        &mut &b"bark\noak\nark\n"[..],
        &mut output,
        &mut [&mut allocator],
    );
    assert_eq!(result, Some(Ok(true)));
    assert_eq!(output, b"bark\nark\n");
    assert!(allocator.requests.is_empty());
    assert!(allocator.released.is_empty());
}

#[test]
fn growing_replaces_the_old_block_and_clear_retains_capacity() {
    let program = compile(&STREAM.replace("8192", "4")).unwrap();
    let mut allocator = Counting::default();
    let mut output = Vec::new();
    let result = program.stream_with_allocators(
        b"ark",
        &mut &b"xxxxark\nyyyyark\nark"[..],
        &mut output,
        &mut [&mut allocator],
    );
    assert_eq!(result, Some(Ok(true)));
    assert_eq!(output, b"xxxxark\nyyyyark\nark\n");
    assert_eq!(allocator.requests, [4, 8]);
    assert_eq!(allocator.released, [b"xxxx".to_vec(), b"ark".to_vec()]);
}

#[test]
fn failed_growth_keeps_the_prefix_until_cleanup_and_propagates_out_of_memory() {
    let program = compile(&STREAM.replace("8192", "4")).unwrap();
    for fail_at in [1, 2] {
        let mut allocator = Counting {
            fail_at: Some(fail_at),
            ..Default::default()
        };
        let mut output = Vec::new();
        let result = program.stream_with_allocators(
            b"ark",
            &mut &b"ark\nxxxxark\n"[..],
            &mut output,
            &mut [&mut allocator],
        );
        assert_eq!(result, Some(Err(Failure::OutOfMemory)));
        assert_eq!(output, b"ark\n");
        assert_eq!(allocator.requests.len(), fail_at);
        assert_eq!(allocator.released.len(), fail_at - 1);
        if fail_at == 2 {
            assert_eq!(allocator.released[0], b"xxxx");
        }
    }
}

#[test]
fn read_and_write_errors_release_the_pending_block_once() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(ErrorKind::ConnectionReset.into())
        }
    }
    let program = compile(STREAM).unwrap();
    let mut allocator = Counting::default();
    let read = program.stream_with_allocators(
        b"ark",
        &mut (&b"bark"[..]).chain(Broken),
        &mut Vec::new(),
        &mut [&mut allocator],
    );
    assert_eq!(read, Some(Err(Failure::Read(ErrorKind::ConnectionReset))));
    assert_eq!(allocator.released, [b"bark"]);
    let write = program.stream_with_allocators(
        b"ark",
        &mut &b"ark"[..],
        &mut &mut [][..],
        &mut [&mut allocator],
    );
    assert_eq!(write, Some(Err(Failure::Write(ErrorKind::WriteZero))));
    assert_eq!(allocator.released, [b"bark".to_vec(), b"ark".to_vec()]);
}

#[test]
fn within_capacity_preserves_contents_on_full_and_never_grows() {
    let mut allocator = Counting::default();
    let mut buf = Buffer::default();
    buf.append(b"12345678", Some(&mut allocator)).unwrap();
    buf.clear();
    buf.append(b"abcdefgh", None).unwrap();
    assert_eq!(buf.append(b"!", None), Err(Failure::Full));
    assert_eq!(buf.bytes(), b"abcdefgh");
    assert_eq!(allocator.requests, [8]);
    buf.free(&mut allocator);
    let p = compile(
        "
        fn put<X>(b: &mut Buffer<X>, bytes: Bytes) -> Result<Unit, Full> {
            appendWithinCapacity(b, bytes)
        }
        fn run<A>(pattern: Bytes, a: &mut Allocator<A>) -> Result<Bool, Full> needs Free<A> {
            let mut b: Buffer<A> = Buffer.empty();
            defer Buffer.free(move b, a);
            put(&mut b, pattern)?;
            Ok(true)
        }",
    )
    .unwrap();
    assert_eq!(
        p.stream(b"x", &mut io::empty(), &mut Vec::new()),
        Some(Err(Failure::Full))
    );
}

const TWO: &str = "
    fn put<X>(b: &mut Buffer<X>, part: Bytes, a: &mut Allocator<X>)
        -> Result<Unit, OutOfMemory> needs Alloc<X>, Free<X> {
        appendGrowing(b, part, a)
    }
    fn run<P, S>(pattern: Bytes, saved: &mut Allocator<P>, scratch: &mut Allocator<S>)
        -> Result<Bool, OutOfMemory> needs Alloc<S>, Free<S> {
        let mut line: Buffer<S> = Buffer.empty();
        defer Buffer.free(move line, scratch);
        put(&mut line, pattern, scratch)?;
        Ok(true)
    }";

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
fn helper_substitution_connects_the_owner_effects_and_selected_allocator() {
    let program = compile(TWO).unwrap();
    let mut saved = Counting::default();
    let mut scratch = Counting::default();
    assert_eq!(
        program.stream_with_allocators(
            b"abc",
            &mut io::empty(),
            &mut Vec::new(),
            &mut [&mut saved, &mut scratch]
        ),
        Some(Ok(true))
    );
    assert!(saved.requests.is_empty() && saved.released.is_empty());
    assert_eq!(scratch.requests, [3]);
    assert_eq!(scratch.released, [b"abc"]);
    reject(
        &TWO.replace("pattern, scratch", "pattern, saved"),
        "identity mismatch",
    );
    reject(
        &TWO.replace("move line, scratch", "move line, saved"),
        "identity mismatch",
    );
    reject(&TWO.replace("Alloc<S>", "Alloc<P>"), "requires Alloc<S>");
    reject(&TWO.replace("Free<S>", "Free<P>"), "requires Free<S>");
    reject(&TWO.replace("Alloc<X>", "Alloc"), "put requires Alloc");
    reject(&TWO.replace("Free<X>", "Free"), "put requires Free");
    compile(&TWO.replace("Alloc<S>, Free<S>", "Alloc, Free")).unwrap();
}

#[test]
fn growth_requires_an_explicit_allocator_both_effects_and_an_error_path() {
    reject(
        &TWO.replace("b, part, a)", "b, part)"),
        "expects a buffer, bytes and an allocator",
    );
    reject(
        &TWO.replace("Alloc<X>, ", ""),
        "appendGrowing requires Alloc<X>",
    );
    reject(
        &TWO.replace(", Free<X>", ""),
        "appendGrowing requires Free<X>",
    );
    reject(
        &TWO.replace("Bool, OutOfMemory", "Bool, WriteError"),
        "cannot propagate OutOfMemory",
    );
}

#[test]
fn a_newline_beyond_the_old_megabyte_limit_preserves_every_byte() {
    let program = compile(STREAM).unwrap();
    let mut input = vec![b'x'; 1024 * 1024];
    input.extend_from_slice(b"ark\n");
    let mut output = Vec::new();
    assert_eq!(
        program.stream(b"ark", &mut input.as_slice(), &mut output),
        Some(Ok(true))
    );
    assert!(output == input);
}

#[test]
fn handler_effects_follow_the_captured_allocator_even_if_no_call_grows() {
    let source = "
        effect Save { fn write(part: Bytes) -> Result<Unit, OutOfMemory>; }
        handler Growing<A>(dest: &mut Buffer<A>, alloc: &mut Allocator<A>) implements Save {
            fn write(part: Bytes) -> Result<Unit, OutOfMemory> needs Alloc<A>, Free<A> {
                appendGrowing(dest, part, alloc)
            }
        }
        fn run<P,S>(pattern: Bytes, other: &mut Allocator<P>, saved: &mut Allocator<S>)
            -> Result<Bool, OutOfMemory> needs Alloc<S>, Free<S> {
            let mut buf: Buffer<S> = Buffer.empty();
            defer Buffer.free(move buf, saved);
            (handle Save.write(pattern) with Growing(&mut buf, &mut saved))?;
            Ok(buf.len() == pattern.len())
        }";
    let p = compile(source).unwrap();
    let mut saved = Counting::default();
    assert_eq!(
        p.stream_with_allocators(
            b"abc",
            &mut io::empty(),
            &mut Vec::new(),
            &mut [&mut System, &mut saved]
        ),
        Some(Ok(true))
    );
    assert_eq!(saved.released, [b"abc"]);
    reject(
        &source.replace("Alloc<S>", "Alloc<P>"),
        "Growing.write requires Alloc<S>",
    );
    reject(
        &source.replace("&mut saved))", "&mut other))"),
        "identity mismatch",
    );
    reject(
        &source.replace("defer Buffer.free", "Buffer.free"),
        "released buffer",
    );
}

#[test]
fn deferred_releases_run_in_reverse_order_at_their_lexical_exit() {
    let source = "
        fn run<A>(pattern: Bytes, a: &mut Allocator<A>) -> Result<Bool, OutOfMemory>
            needs Alloc<A>, Free<A> {
            let mut first: Buffer<A> = Buffer.empty();
            defer Buffer.free(move first, a);
            appendGrowing(&mut first, pattern, a)?;
            let mut i = 0;
            while i < 2 {
                let mut scratch: Buffer<A> = Buffer.empty();
                defer Buffer.free(move scratch, a);
                let bytes = [42u8; 1];
                appendGrowing(&mut scratch, &bytes[0..1], a)?;
                i += 1;
            }
            let mut last: Buffer<A> = Buffer.empty();
            defer Buffer.free(move last, a);
            let tail = [90u8; 1];
            appendGrowing(&mut last, &tail[0..1], a)?;
            return Ok(true);
        }";
    let p = compile(source).unwrap();
    let mut allocator = Counting::default();
    assert_eq!(
        p.stream_with_allocators(
            b"abc",
            &mut io::empty(),
            &mut Vec::new(),
            &mut [&mut allocator]
        ),
        Some(Ok(true))
    );
    assert_eq!(
        allocator.released,
        [b"*".to_vec(), b"*".to_vec(), b"Z".to_vec(), b"abc".to_vec()]
    );
}

#[test]
fn break_releases_only_the_scopes_it_leaves() {
    let p = compile(include_str!("../../tests/programs/break.alu")).unwrap();
    let mut allocator = Counting::default();
    let mut out = Vec::new();
    assert_eq!(
        p.stream_with_allocators(b"outer", &mut io::empty(), &mut out, &mut [&mut allocator]),
        Some(Ok(true))
    );
    assert_eq!(out, b"outer\n");
    assert_eq!(allocator.released, [b"inner", b"outer"]);
    let bad = include_str!("../../tests/programs/bad-break.alu");
    assert!(
        compile(bad)
            .err()
            .unwrap()
            .message
            .contains("break outside a loop")
    );
}

#[test]
fn grep_pilot_reports_failures_after_cleanup_and_stops_writing() {
    struct Reader<'a>(&'a [u8], usize, bool);
    impl Read for Reader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() && self.2 {
                return Err(ErrorKind::ConnectionReset.into());
            }
            let n = self.1.min(buf.len());
            self.0.read(&mut buf[..n])
        }
    }
    struct Writer(Vec<u8>, usize);
    impl crate::effects::HostOutput for Writer {
        fn line(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.1 += 1;
            if self.1 == 2 {
                return Err(ErrorKind::BrokenPipe.into());
            }
            self.0.line(bytes)
        }
    }
    let p = compile(include_str!("../../examples/grep.alu")).unwrap();
    for (input, limit, fail_at, read_error, want) in [
        (&b"ark"[..], 8, None, true, "grep: read failed\n"),
        (b"ark\nark\nark\n", 1, None, false, "grep: write failed\n"),
        (b"ark\nbark", 8, None, false, "grep: write failed\n"),
        (b"ark\n", 1, Some(1), false, "grep: out of memory\n"),
        (b"ark\n", 1, Some(2), false, "grep: out of memory\n"),
        (b"ark\n", 8, Some(1), false, ""),
    ] {
        let mut allocator = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = Writer(vec![], 0);
        let mut err = vec![];
        let code = p.command(
            &[b"grep", b"ark"],
            &mut Reader(input, limit, read_error),
            &mut out,
            &mut err,
            &mut allocator,
        );
        assert_eq!(code, Some(if want.is_empty() { 0 } else { 2 }));
        assert_eq!(err, want.as_bytes());
        let failed = usize::from(want.contains("memory"));
        assert_eq!(allocator.requests.len(), allocator.released.len() + failed);
        if want.is_empty() {
            assert!(allocator.requests.is_empty());
        }
        let writes = if want.contains("write") {
            2
        } else if want.is_empty() {
            1
        } else {
            0
        };
        assert_eq!(out.1, writes);
        assert_eq!(out.0, if writes > 0 { &b"ark\n"[..] } else { b"" });
    }
}

#[test]
fn else_if_releases_the_inner_buffer_when_a_test_propagates_an_error() {
    check_attempts(include_str!("../../tests/programs/else-if-attempt.alu"), 3);
}

#[test]
fn nested_attempts_release_only_the_scopes_they_exit() {
    check_attempts(include_str!("../../tests/programs/attempt.alu"), 0);
}

#[test]
fn errdefer_runs_in_reverse_order_on_escaped_errors() {
    check_attempts(include_str!("../../tests/programs/errdefer.alu"), 3);
}

fn check_attempts(source: &str, three: u8) {
    let program = compile(source).unwrap();
    let args: &[&[u8]] = &[b"program", b"pattern"];
    for (argv, fail_at, status, blocks) in [
        (args, None, 0, vec![b"inner".to_vec(), b"outer".to_vec()]),
        (
            &[b"p".as_slice(), b"a", b"b"][..],
            None,
            three,
            vec![b"inner".to_vec(), b"outer".to_vec()],
        ),
        (
            &args[..1],
            None,
            1,
            vec![b"inner".to_vec(), b"outer".to_vec()],
        ),
        (args, Some(1), 2, vec![]),
        (args, Some(2), 1, vec![b"outer".to_vec()]),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(argv, &mut io::empty(), &mut out, &mut vec![], &mut alloc),
            Some(status)
        );
        assert_eq!(out, if status >= 2 { &b""[..] } else { b"outer\n" });
        assert_eq!(alloc.released, blocks);
        assert_eq!(alloc.requests.len(), if status == 2 { 1 } else { 2 });
    }
}

#[test]
fn consuming_calls_release_once_on_success_or_write_failure() {
    let source = include_str!("../../tests/programs/move-buffer.alu");
    let program = compile(source).unwrap();
    for (fail_at, broken, status) in [(None, false, 0), (None, true, 2), (Some(1), false, 1)] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        let mut sink = &mut [][..];
        let writer: &mut dyn crate::effects::HostOutput = if broken { &mut sink } else { &mut out };
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                writer,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(alloc.requests, [4]);
        assert_eq!(alloc.released.len(), usize::from(fail_at.is_none()));
        assert_eq!(out, if status == 0 { &b"sent\n"[..] } else { b"" });
    }
}

#[test]
fn returned_owners_move_the_block_without_allocating_again() {
    let source = include_str!("../../tests/programs/return-owner.alu");
    let program = compile(source).unwrap();
    for (fail_at, expected) in [
        (None, &b"moved\nmoved\n"[..]),
        (Some(1), b"\nmoved\n"),
        (Some(2), b"moved\n\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(0)
        );
        assert_eq!(alloc.requests, [5, 5]);
        assert_eq!(alloc.released.len(), 2 - usize::from(fail_at.is_some()));
        assert_eq!(out, expected);
    }
}

#[test]
fn owned_results_transfer_one_release_obligation_only_on_success() {
    for source in [
        include_str!("../../tests/programs/owned-result.alu"),
        include_str!("../../tests/programs/map-err-owner.alu"),
        include_str!("../../tests/programs/owned-match.alu"),
        include_str!("../../tests/programs/panic.alu"),
        include_str!("../../tests/programs/raise-owned.alu"),
        include_str!("../../tests/programs/method-owned.alu"),
        include_str!("../../tests/programs/borrow-pattern-owned.alu"),
        include_str!("../../tests/programs/callback-owned.alu"),
        include_str!("../../tests/programs/handler-owned.alu"),
    ] {
        let p = compile(source).unwrap();
        let args: &[&[u8]] = &[b"program", b"pattern"];
        for (argv, fail_at, status) in [(args, None, 0), (args, Some(1), 1), (&args[..1], None, 3)]
        {
            let mut alloc = Counting {
                fail_at,
                ..Default::default()
            };
            let mut output = vec![];
            assert_eq!(
                p.command(argv, &mut io::empty(), &mut output, &mut vec![], &mut alloc),
                Some(status)
            );
            assert_eq!(output, if status == 0 { &b"sent\n"[..] } else { b"" });
            assert_eq!(alloc.requests, [4]);
            assert_eq!(alloc.released.len(), usize::from(fail_at.is_none()));
        }
    }
}

#[test]
fn errdefer_join_transfers_the_last_allocation_from_either_branch() {
    let program = compile(include_str!("../../tests/programs/errdefer-join.alu")).unwrap();
    let args: &[&[u8]] = &[b"program", b"short"];
    for (argv, fail_at, expected, requests) in [
        (args, None, &b"one\n"[..], &[3][..]),
        (&args[..1], None, b"one two\n", &[3, 7]),
        (&args[..1], Some(1), b"", &[3]),
        (&args[..1], Some(2), b"", &[3, 7]),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut output = Vec::new();
        let status = program.command(argv, &mut io::empty(), &mut output, &mut vec![], &mut alloc);
        assert_eq!(status, Some(u8::from(fail_at.is_some())));
        assert_eq!(output, expected);
        assert_eq!(alloc.requests, requests);
        assert_eq!(
            alloc.released.len(),
            requests.len() - usize::from(fail_at.is_some())
        );
    }
}

#[test]
fn match_ownership_releases_the_original_or_replacement_block() {
    let p = compile(include_str!("../../tests/programs/borrow-result.alu")).unwrap();
    for (fail_at, status, bytes, requests) in [
        (None, 0, &b"one\none two\n"[..], &[3, 7][..]),
        (Some(1), 1, b"empty\n", &[3]),
        (Some(2), 2, b"one\none\n", &[3, 7]),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut output = Vec::new();
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut output,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(output, bytes);
        assert_eq!(alloc.requests, requests);
        assert_eq!(
            alloc.released.len(),
            requests.len() - usize::from(fail_at.is_some())
        );
    }
}

#[test]
fn callback_effects_charge_growth_and_release_to_the_captured_allocator() {
    let source = include_str!("../../tests/programs/callback-allocator.alu");
    check_callback_growth(source);
    reject(
        &source.replace("needs Alloc<A>, Free<A>, Stdout", "needs Free<A>, Stdout"),
        "Growing.write requires Alloc<A>",
    );
}

#[test]
fn callback_storage_preserves_the_original_buffer_on_failed_growth() {
    check_callback_growth(include_str!("../../tests/programs/callback-storage.alu"));
}

fn check_callback_growth(source: &str) {
    let program = compile(source).unwrap();
    for (fail_at, requests, bytes) in [
        (None, &[3, 7][..], &b"one two\n"[..]),
        (Some(1), &[3], b"\n"),
        (Some(2), &[3, 7], b"one\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut output = Vec::new();
        let status = program.command(
            &[b"test"],
            &mut io::empty(),
            &mut output,
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(status, Some(u8::from(fail_at.is_some())));
        assert_eq!(output, bytes);
        assert_eq!(alloc.requests, requests);
        assert_eq!(
            alloc.released.len(),
            requests.len() - usize::from(fail_at.is_some())
        );
    }
}

#[test]
fn abort_skips_a_live_release_but_read_failure_executes_it() {
    let source = include_str!("../../tests/programs/abort.alu");
    for (exit, fail_at, releases, returned) in [
        ("abort();", None, 0, None),
        ("return Err(ReadError.Failed);", None, 1, Some(2)),
        ("abort();", Some(1), 0, Some(1)),
    ] {
        let program = compile(&source.replace("abort();", exit)).unwrap();
        let mut allocator = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        let outcome = program
            .command_outcome(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut allocator,
            )
            .unwrap();
        assert_eq!(outcome.ok(), returned);
        assert_eq!(allocator.requests, [2]);
        assert_eq!(allocator.released.len(), releases);
        assert_eq!(
            out,
            if returned.is_none() {
                &b""[..]
            } else {
                b"returned\n"
            }
        );
    }
}

#[test]
fn handoff_either_releases_or_transfers_the_allocation_once() {
    let program = compile(include_str!("../../tests/programs/handoff.alu")).unwrap();
    for args in [
        &[b"test".as_slice()][..],
        &[b"test".as_slice(), b"local"][..],
    ] {
        for fail_at in [None, Some(1)] {
            let mut allocator = Counting {
                fail_at,
                ..Default::default()
            };
            let outcome = program
                .command_outcome(
                    args,
                    &mut io::empty(),
                    &mut vec![],
                    &mut vec![],
                    &mut allocator,
                )
                .unwrap();
            assert!(outcome.is_err());
            assert_eq!(allocator.requests, [2]);
            if fail_at.is_some() {
                assert!(allocator.released.is_empty());
            } else {
                assert_eq!(allocator.released, [b"ab"]);
            }
        }
    }
}

#[test]
fn text_search_releases_pattern_then_source_without_copying_the_match() {
    let source = include_str!("../../tests/programs/text-search-owner.alu");
    for (input, failure, status) in [
        (source.to_owned(), None, 0),
        (source.to_owned(), Some(1), 2),
        (source.to_owned(), Some(2), 2),
        (source.replace("caf\\xC3\\xA9", "caf\\xFF"), None, 1),
        (
            source.replace("pattern, b\"\\xC3\\xA9", "pattern, b\"\\xC3"),
            None,
            1,
        ),
    ] {
        let p = compile(&input).unwrap();
        let mut alloc = Counting {
            fail_at: failure,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(out, if status == 0 { &b"\xC3\xA9\n"[..] } else { b"" });
        assert_eq!(
            alloc.requests.len(),
            if input.contains("caf\\xFF") || failure == Some(1) {
                1
            } else {
                2
            }
        );
        assert_eq!(
            alloc.released.len(),
            alloc.requests.len() - usize::from(failure.is_some())
        );
        if status == 0 {
            assert_eq!(
                alloc.released,
                [b"\xc3\xa9".to_vec(), b"caf\xc3\xa9".to_vec()]
            );
        }
    }
}

#[test]
fn owned_strings_release_each_successful_request_even_when_writing_fails() {
    struct Closed;
    impl crate::effects::HostOutput for Closed {
        fn line(&mut self, _: &[u8]) -> io::Result<()> {
            Err(ErrorKind::BrokenPipe.into())
        }
    }
    for (source, requests) in [
        (
            include_str!("../../tests/programs/string-concat.alu"),
            &[11][..],
        ),
        (
            include_str!("../../tests/programs/string-append.alu"),
            &[6, 12][..],
        ),
    ] {
        let p = compile(source).unwrap();
        for failure in 0..=requests.len() + 1 {
            let fail_write = failure > requests.len();
            let fail_at = (failure != 0 && !fail_write).then_some(failure);
            let mut alloc = Counting {
                fail_at,
                ..Default::default()
            };
            let mut out = vec![];
            let mut closed = Closed;
            let status = p.command(
                &[b"test"],
                &mut io::empty(),
                if fail_write { &mut closed } else { &mut out },
                &mut vec![],
                &mut alloc,
            );
            assert_eq!(
                status,
                Some(if fail_write {
                    2
                } else if failure == 0 {
                    0
                } else {
                    1
                })
            );
            assert_eq!(
                out,
                if failure == 0 { "grep: café\n" } else { "" }.as_bytes()
            );
            assert_eq!(
                alloc.requests,
                &requests[..fail_at.unwrap_or(requests.len())]
            );
            let mut blocks = vec![];
            if requests.len() == 2 && fail_at != Some(1) {
                blocks.push("grep: ".as_bytes());
            }
            if fail_at.is_none() {
                blocks.push("grep: café".as_bytes());
            }
            assert_eq!(alloc.released, blocks);
        }
    }
}

#[test]
fn owned_strings_append_whole_code_points_or_preserve_the_original_prefix() {
    let p = compile(include_str!("../../tests/programs/string-capacity.alu")).unwrap();
    for (argv, fail_at, status, requests, expected, blocks) in [
        (
            &[&b"test"[..]][..],
            Some(2),
            0,
            &[8][..],
            "grep: é\n",
            &["grep: é"][..],
        ),
        (
            &[&b"test"[..], &b"x"[..]],
            Some(2),
            1,
            &[7, 14],
            "grep: \ngrep: \n",
            &["grep: "],
        ),
        (
            &[&b"test"[..], &b"x"[..]],
            None,
            0,
            &[7, 14],
            "grep: \ngrep: é\n",
            &["grep: ", "grep: é"],
        ),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            p.command(argv, &mut io::empty(), &mut out, &mut vec![], &mut alloc),
            Some(status)
        );
        assert_eq!(out, expected.as_bytes());
        assert_eq!(alloc.requests, requests);
        assert_eq!(
            alloc.released,
            blocks.iter().map(|b| b.as_bytes()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn owned_strings_empty_parts_need_no_block_and_still_produce_valid_views() {
    let p = compile(include_str!("../../tests/programs/string-empty.alu")).unwrap();
    let mut alloc = Counting {
        fail_at: Some(1),
        ..Default::default()
    };
    let mut out = vec![];
    assert_eq!(
        p.command(
            &[b"test"],
            &mut io::empty(),
            &mut out,
            &mut vec![],
            &mut alloc
        ),
        Some(0)
    );
    assert_eq!(out, "\né\n".as_bytes());
    assert!(alloc.requests.is_empty() && alloc.released.is_empty());
}

#[test]
fn paired_errors_release_once_before_inspecting_a_failed_buffer_result() {
    let program = compile(include_str!("../../tests/programs/paired-buffer.alu")).unwrap();
    let args: &[&[u8]] = &[b"program", b"extra"];
    for (argv, fail_at, status) in [(&args[..1], None, 0), (args, None, 2), (args, Some(1), 1)] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        assert_eq!(
            program.command(argv, &mut io::empty(), &mut vec![], &mut vec![], &mut alloc),
            Some(status)
        );
        assert_eq!(alloc.requests, [4]);
        if fail_at.is_some() {
            assert!(alloc.released.is_empty());
        } else {
            assert_eq!(alloc.released, [b"sent"]);
        }
    }
}

#[test]
fn finish_owned_releases_the_completed_value_once_and_keeps_the_cleanup_error() {
    check_finished_owner(include_str!("../../tests/programs/finish-owned.alu"));
}

#[test]
fn nested_cause_preserves_the_cleanup_code_alongside_the_completed_buffer() {
    check_finished_owner(include_str!("../../tests/programs/nested-cause-owned.alu"));
}

#[test]
fn finish_record_preserves_field_changes_and_error_offsets_after_a_failed_close() {
    check_finished_owner(include_str!("../../tests/programs/finish-record.alu"));
}

fn check_finished_owner(src: &str) {
    let program = compile(src).unwrap();
    let args: &[&[u8]] = &[b"program", b"fail"];
    for (argv, fail_at, status) in [
        (&args[..1], None, 0),
        (&args[..1], Some(1), 1),
        (args, None, 2),
        (args, Some(1), 3),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(argv, &mut io::empty(), &mut out, &mut vec![], &mut alloc),
            Some(status)
        );
        assert_eq!(alloc.requests, [4]);
        if fail_at.is_some() {
            assert!(alloc.released.is_empty() && out.is_empty());
        } else {
            assert_eq!(out, b"sent\n");
            assert_eq!(alloc.released, [b"sent"]);
        }
    }
}

#[test]
fn finish_owned_exclusive_match_updates_the_returned_string_in_place() {
    let program = compile(include_str!("../../tests/programs/finish-string.alu")).unwrap();
    for (fail_at, status, expected, requests, released) in [
        (
            None,
            0,
            "café\ncafé!\n",
            &[5, 10][..],
            &["café", "café!"][..],
        ),
        (Some(1), 1, "\n", &[5], &[]),
        (Some(2), 2, "café\ncafé\n", &[5, 10], &["café"]),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(out, expected.as_bytes());
        assert_eq!(alloc.requests, requests);
        assert_eq!(
            alloc.released,
            released.iter().map(|b| b.as_bytes()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn result_transfer_moves_the_original_allocation_across_three_calls() {
    let program = compile(include_str!("../../tests/programs/result-transfer.alu")).unwrap();
    let args: &[&[u8]] = &[b"program", b"fail"];
    for (argv, fail_at, status, expected) in [
        (&args[..1], None, 0, "pending\n"),
        (&args[..1], Some(1), 1, ""),
        (args, None, 2, "\n"),
        (args, Some(1), 3, ""),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(argv, &mut io::empty(), &mut out, &mut vec![], &mut alloc),
            Some(status)
        );
        assert_eq!(out, expected.as_bytes());
        assert_eq!(alloc.requests, [7]);
        if fail_at.is_some() {
            assert!(alloc.released.is_empty());
        } else {
            assert_eq!(alloc.released, [expected.trim_end().as_bytes()]);
        }
    }
}

#[test]
fn owned_remainder_moves_two_headers_and_releases_only_successful_allocations() {
    check_record_storage(include_str!("../../tests/programs/owned-remainder.alu"));
}

#[test]
fn field_storage_keeps_both_headers_in_place_until_the_split() {
    check_record_storage(include_str!("../../tests/programs/field-storage.alu"));
}

fn check_record_storage(src: &str) {
    let program = compile(src).unwrap();
    for (fail_at, expected, released) in [
        (None, "data\nlabel\n", vec!["data", "label"]),
        (Some(1), "\nlabel\n", vec!["label"]),
        (Some(2), "data\n\n", vec!["data"]),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(0)
        );
        assert_eq!(out, expected.as_bytes());
        assert_eq!(alloc.requests, [4, 5]);
        assert_eq!(
            alloc.released,
            released.into_iter().map(str::as_bytes).collect::<Vec<_>>()
        );
    }
}

#[test]
fn field_writes_reuse_capacity_and_keep_both_releases_explicit() {
    check_record_storage(include_str!("../../tests/programs/field-writes.alu"));
}

#[test]
fn field_growth_charges_the_caller_and_preserves_partial_success() {
    check_record_storage(include_str!("../../tests/programs/field-growth.alu"));
}

#[test]
fn method_growth_releases_allocations_made_before_and_after_a_split() {
    check_record_storage(include_str!("../../tests/programs/method-growth.alu"));
}

#[test]
fn borrowed_remainders_leave_the_release_obligation_with_the_original_record() {
    check_record_storage(include_str!("../../tests/programs/borrow-rest-owned.alu"));
}

#[test]
fn stored_allocator_keeps_the_input_alive_across_both_releases() {
    check_record_storage(include_str!("../../tests/programs/stored-allocator.alu"));
}

#[test]
fn arena_requests_charge_the_selected_pool_until_reset() {
    let source = include_str!("../../tests/programs/arena.alu");
    for capacity in 0..=13 {
        let program = compile(&source.replace("fixed(5)", &format!("fixed({capacity})"))).unwrap();
        let mut host = Counting {
            fail_at: Some(1),
            ..Default::default()
        };
        let mut out = vec![];
        let status = program.command(
            &[b"test"],
            &mut io::empty(),
            &mut out,
            &mut vec![],
            &mut host,
        );
        let (expected, bytes) = match capacity {
            0..=2 => (1, ""),
            3..=4 => (3, "ark\n"),
            5 => (0, "ark\ncafé\n"),
            6..=8 => (2, "ark\nark\n"),
            9..=11 => (0, "ark!\ncafé\n"),
            _ => (2, "ark!\nark\n"),
        };
        assert_eq!(status, Some(expected), "{capacity}");
        assert_eq!(out, bytes.as_bytes(), "{capacity}");
        assert!(host.requests.is_empty() && host.released.is_empty());
    }
}

#[test]
fn arena_copy_only_charges_the_saved_allocator_for_the_surviving_text() {
    let source = include_str!("../../tests/programs/arena-copy.alu");
    for (capacity, fail_at, status, requests) in
        [(4, None, 1, 0), (5, Some(1), 1, 1), (5, None, 0, 1)]
    {
        let program = compile(&source.replace("fixed(5)", &format!("fixed({capacity})"))).unwrap();
        let mut host = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut host
            ),
            Some(status)
        );
        assert_eq!(host.requests, vec![5; requests]);
        if status == 0 {
            assert_eq!(out, "café\n".as_bytes());
            assert_eq!(host.released, ["café".as_bytes()]);
        } else {
            assert!(out.is_empty() && host.released.is_empty());
        }
    }
}

#[test]
fn arena_scopes_reserve_the_pool_and_keep_the_identity_local() {
    let reset = include_str!("../../tests/programs/arena-reset.alu");
    let escape = include_str!("../../tests/programs/arena-escape.alu");
    let copy = include_str!("../../tests/programs/arena-copy.alu");
    let handler = include_str!("../../tests/programs/arena-handler.alu");
    let valid = "fn scan(pool: &mut Arena, other: &mut Arena) -> Unit needs Free, Reset {
        with allocator(pool) as scratch<S> {
            let item: Buffer<S> = Buffer.empty();
            with allocator(other) as dest<D> { Buffer.free(move item, scratch); };
        };
        pool.reset();
        with allocator(pool) as scratch<S> {
            let text = String.empty();
            String.free(move text, scratch);
        };
    }";
    compile(valid).unwrap();
    for (bad, reason) in [
        (reset.to_owned(), "already borrowed"),
        (escape.to_owned(), "cannot leave this scope"),
        (
            valid.replace("allocator(other)", "allocator(pool)"),
            "already borrowed",
        ),
        (
            valid.replace("move item, scratch", "move item, dest"),
            "expected S, found D",
        ),
        (
            valid.replace("as dest<D>", "as dest<S>"),
            "identity already in scope",
        ),
        (
            valid.replace("Buffer.free(move item, scratch);", ""),
            "end of allocator scope requires Buffer.free",
        ),
        (
            valid.replace("pool.reset();", "let text: String<S> = String.empty();"),
            "declared allocator identity",
        ),
        (
            valid.replace("pool.reset();", "let alias = pool;"),
            "cannot copy an arena",
        ),
        (
            valid.replace("pool.reset();", "let alias = scratch;"),
            "unknown variable",
        ),
        (
            valid.replace("Free, Reset", "Free"),
            "Arena.reset requires Reset",
        ),
        (
            copy.replace("needs Alloc, Free {", "needs Alloc<A>, Free {"),
            "String.concat requires Alloc",
        ),
        (
            copy.replace("needs Alloc, Free {", "needs Alloc, Free<A> {"),
            "requires Free",
        ),
        (
            copy.replace("local, scratch", "local, saved"),
            "expected S, found A",
        ),
        (
            copy.replace("local.asStr()], saved", "local.asStr()], scratch"),
            "cannot leave this scope",
        ),
        (
            handler.replace("needs Alloc, Free, Stdout", "needs Free, Stdout"),
            "requires Alloc",
        ),
        (
            handler.replace(
                "needs Alloc, Free, Reset, Stdout",
                "needs Alloc, Free, Stdout",
            ),
            "requires Reset",
        ),
        (
            handler.replace(
                "let mut buffer:",
                "handle Reuse.clear() with Recycle(&mut pool); let mut buffer:",
            ),
            "already borrowed",
        ),
        (
            handler.replace("Arena.fixed(10)", "Arena.fixed(1048577)"),
            "up to 1 MiB",
        ),
        (
            handler.replace("Arena.fixed(10)", "Arena.fixed(argv.len())"),
            "literal byte count",
        ),
        (handler.replace("let mut pool", "let pool"), "mutable Arena"),
    ] {
        let error = compile(&bad)
            .err()
            .unwrap_or_else(|| panic!("accepted {bad}"));
        assert!(
            error.message.contains(reason),
            "{error:?} expected {reason} in {bad}"
        );
    }
}

#[test]
fn arena_read_failure_preserves_the_error_and_makes_the_pool_reusable() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(ErrorKind::ConnectionReset.into())
        }
    }
    let source = include_str!("../../tests/programs/arena-read.alu");
    for (program, expected) in [
        (source.to_owned(), 1),
        (source.replace("pool.reset();", ""), 3),
    ] {
        let p = compile(&program).unwrap();
        assert_eq!(
            p.command(
                &[b"test"],
                &mut Broken,
                &mut vec![],
                &mut vec![],
                &mut System
            ),
            Some(expected)
        );
    }
}

#[test]
fn arena_rejects_views_after_deferred_cleanup_even_inside_a_collection() {
    for value in ["local.asStr()", "&[local.asStr()]", "bytes(local.asStr())"] {
        let source = format!(
            r#"
            fn scan(pool: &mut Arena) -> Result<Unit, OutOfMemory> needs Alloc, Free, Reset {{
                let parts = with allocator(pool) as scratch<S> {{
                    let local = String.concat(&["danger"], scratch)?;
                    defer String.free(move local, scratch);
                    {value}
                }};
                pool.reset();
                Ok(())
            }}"#
        );
        let err = compile(&source).err().unwrap();
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    }
}

#[test]
fn failed_close_releases_storage_once_even_as_the_descriptor_changes_hands() {
    let p = compile(include_str!("../../tests/programs/failed-close.alu")).unwrap();
    for (fail_at, status, requests, releases) in
        [(None, 0, 2, 2), (Some(1), 3, 1, 0), (Some(2), 4, 2, 1)]
    {
        let mut allocator = Counting {
            fail_at,
            ..Default::default()
        };
        let code = p.command(
            &[b"test"],
            &mut io::empty(),
            &mut vec![],
            &mut vec![],
            &mut allocator,
        );
        assert_eq!(code, Some(status));
        assert_eq!(allocator.requests, vec![4; requests]);
        assert_eq!(allocator.released, vec![b"data".to_vec(); releases]);
    }
}

#[test]
fn acquisition_transfers_the_struct_only_on_success_and_cleans_up_on_write_failure() {
    struct Closed;
    impl crate::effects::HostOutput for Closed {
        fn line(&mut self, _: &[u8]) -> io::Result<()> {
            Err(ErrorKind::BrokenPipe.into())
        }
    }
    let p = compile(include_str!("../../tests/programs/acquire.alu")).unwrap();
    for (failure, write_fails, status, count) in [
        (None, false, 0, 2),
        (Some(1), false, 1, 1),
        (None, true, 2, 1),
        (Some(2), false, 3, 2),
    ] {
        let mut alloc = Counting {
            fail_at: failure,
            ..Default::default()
        };
        let mut out = vec![];
        let mut closed = Closed;
        let code = p.command(
            &[b"test"],
            &mut io::empty(),
            if write_fails { &mut closed } else { &mut out },
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(code, Some(status));
        assert_eq!(alloc.requests, vec![4; count]);
        assert_eq!(
            alloc.released,
            vec![b"data".to_vec(); count - usize::from(failure.is_some())]
        );
        assert_eq!(
            out,
            if status == 0 || status == 3 {
                &b"data\n"[..]
            } else {
                b""
            }
        );
    }
}

#[test]
fn pending_close_keeps_one_allocation_across_retries() {
    let source = include_str!("../../tests/programs/pending-close.alu");
    for (locked, argc, fail_at, status) in [
        (false, 2, None, 0),
        (false, 1, None, 0),
        (true, 1, None, 3),
        (false, 1, Some(1), 1),
    ] {
        let program =
            compile(&source.replace("alloc, false", &format!("alloc, {locked}"))).unwrap();
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let code = program.command(
            &[&b"test"[..], b"close"][..argc],
            &mut io::empty(),
            &mut vec![],
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(code, Some(status));
        assert_eq!(alloc.requests, [4]);
        assert_eq!(alloc.released.len(), usize::from(fail_at.is_none()));
    }
}

#[test]
fn deferred_owner_frees_updated_fields_after_scratch_on_each_exit() {
    let p = compile(include_str!("../../tests/programs/deferred-owner.alu")).unwrap();
    let complete = &["data", "temp", "label", "data!"][..];
    for (fail_at, write_failure, status, releases, output) in [
        (None, 0, 0, complete, "label\ndata!\n"),
        (Some(1), 0, 1, &[], ""),
        (Some(2), 0, 1, &["data"], ""),
        (Some(3), 0, 1, &["label", "data"], ""),
        (Some(4), 0, 1, &["temp", "label", "data"], ""),
        (None, 1, 2, complete, ""),
        (None, 2, 2, complete, "label\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = FailingLine(0, write_failure, vec![]);
        let code = p.command(
            &[b"test"],
            &mut io::empty(),
            &mut out,
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(code, Some(status));
        assert_eq!(alloc.requests, [4, 5, 4, 8][..fail_at.unwrap_or(4)]);
        assert_eq!(
            alloc.released,
            releases.iter().map(|s| s.as_bytes()).collect::<Vec<_>>()
        );
        assert_eq!(out.2, output.as_bytes());
    }
}

#[test]
fn effect_transfer_charges_the_saved_allocator_only_after_local_success() {
    let source = include_str!("../../tests/programs/effect-transfer.alu");
    for (size, fail_at, status) in [(4, None, 1), (5, Some(1), 1), (5, None, 0)] {
        let p = compile(&source.replace("fixed(5)", &format!("fixed({size})"))).unwrap();
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(alloc.requests, if size == 4 { vec![] } else { vec![5] });
        if status == 0 {
            assert_eq!(out, "café\n".as_bytes());
            assert_eq!(alloc.released, ["café".as_bytes()]);
        } else {
            assert!(out.is_empty() && alloc.released.is_empty());
        }
    }
}

#[test]
fn window_value_releases_only_the_scratch_buffer_before_returning_the_view() {
    let source = include_str!("../../tests/programs/window-consume.alu");
    let p = compile(source).unwrap();
    for fail_at in [None, Some(1)] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(0)
        );
        assert_eq!(out, b"aaa\n");
        assert_eq!(alloc.requests, [9]);
        if fail_at.is_some() {
            assert!(alloc.released.is_empty());
        } else {
            assert_eq!(alloc.released, [b"temporary"]);
        }
    }
}

#[test]
fn storage_swap_moves_the_final_release_with_each_allocation() {
    let p = compile(include_str!("../../tests/programs/storage-swap.alu")).unwrap();
    let pair = &["one", "second"][..];
    let all = &["café", "one", "second"][..];
    for (fail_at, write_failure, status, requests, releases, output) in [
        (None, 0, 0, 3, all, "second\none\ncafé\n"),
        (Some(1), 0, 1, 1, &[], ""),
        (Some(2), 0, 1, 2, &["one"], ""),
        (Some(3), 0, 1, 3, pair, "second\none\n"),
        (None, 1, 2, 2, pair, ""),
        (None, 2, 2, 2, pair, "second\n"),
        (None, 3, 2, 3, all, "second\none\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = FailingLine(0, write_failure, vec![]);
        let code = p.command(
            &[b"test"],
            &mut io::empty(),
            &mut out,
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(code, Some(status));
        assert_eq!(alloc.requests, [3, 6, 5][..requests]);
        assert_eq!(
            alloc.released,
            releases.iter().map(|s| s.as_bytes()).collect::<Vec<_>>()
        );
        assert_eq!(out.2, output.as_bytes());
    }
}

#[test]
fn callback_owner_releases_the_returned_storage_even_when_output_fails() {
    let source = include_str!("../../tests/programs/callback-owner.alu");
    for program in [
        source.to_owned(),
        source.replace("pass<T>(text:", "pass<T>(mut text:"),
    ] {
        let p = compile(&program).unwrap();
        for (fail_at, write_failure, status) in [(None, 0, 0), (Some(1), 0, 1), (None, 1, 2)] {
            let mut alloc = Counting {
                fail_at,
                ..Default::default()
            };
            let mut out = FailingLine(0, write_failure, vec![]);
            assert_eq!(
                p.command(
                    &[b"test"],
                    &mut io::empty(),
                    &mut out,
                    &mut vec![],
                    &mut alloc
                ),
                Some(status)
            );
            assert_eq!(alloc.requests, [5]);
            if fail_at.is_some() {
                assert!(alloc.released.is_empty());
                assert_eq!(out.0, 0);
            } else {
                assert_eq!(alloc.released, ["café".as_bytes()]);
                assert_eq!(out.0, 1);
            }
            assert_eq!(out.2, if status == 0 { "café\n" } else { "" }.as_bytes());
        }
    }
}

#[test]
fn nested_owner_releases_only_successful_allocations_after_successive_splits() {
    check_record_storage(include_str!("../../tests/programs/nested-owner.alu"));
}

#[path = "../../tests/support/let_else.rs"]
mod let_else;

#[test]
fn let_else_argument_propagates_to_attempt_but_return_exits_both_scopes() {
    check_attempts(&let_else::attempt(), 3);
}

#[test]
fn let_else_frees_only_successful_allocations() {
    let source = let_else::send();
    check_send_exits(&source);
    let leak = source.replace("defer Buffer.free(move data, alloc);", "");
    let err = compile(&leak).err().unwrap();
    assert_eq!(&leak[err.labels()[0].0.clone()], "Ok(data)", "{err:?}");
    assert!(err.labels()[0].1.contains("Buffer.free"));
}

#[test]
fn match_block_frees_on_fallthrough_return_break_and_propagation() {
    check_send_exits(include_str!("../../tests/programs/match-block.alu"));
}

fn check_send_exits(source: &str) {
    let program = compile(source).unwrap();
    check_send_releases(
        &program,
        &[
            (1, None, 0, 0, 2, 2, 2),
            (2, None, 0, 0, 1, 1, 1),
            (1, Some(1), 0, 2, 1, 0, 0),
            (1, Some(2), 0, 2, 2, 1, 1),
            (1, None, 1, 1, 1, 1, 0),
            (1, None, 2, 1, 2, 2, 1),
        ],
    );
}

#[test]
fn typed_initializer_only_acquires_and_releases_the_selected_owner() {
    let program = compile(include_str!("../../tests/programs/typed-initializer.alu")).unwrap();
    check_send_releases(
        &program,
        &[
            (1, Some(1), 1, 0, 0, 0, 0),
            (2, None, 0, 0, 1, 1, 1),
            (2, Some(1), 0, 2, 1, 0, 0),
            (2, None, 1, 1, 1, 1, 0),
        ],
    );
}

type SendCase = (usize, Option<usize>, usize, u8, usize, usize, usize);

fn check_send_releases(program: &crate::compiler::Program, cases: &[SendCase]) {
    let argv: &[&[u8]] = &[b"program", b"send"];
    for &(argc, fail_at, write_failure, code, requests, writes, lines) in cases {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut output = FailingLine(0, write_failure, vec![]);
        assert_eq!(
            program.command(
                &argv[..argc],
                &mut io::empty(),
                &mut output,
                &mut vec![],
                &mut alloc
            ),
            Some(code)
        );
        assert_eq!(alloc.requests, vec![4; requests]);
        assert_eq!(alloc.released, vec![b"sent"; writes]);
        assert_eq!(output.0, writes);
        assert_eq!(output.2, b"sent\n".repeat(lines));
    }
}

#[test]
fn private_field_moves_the_only_allocation_into_retry() {
    check_database_close("private-field");
}

#[test]
fn recovery_value_keeps_the_allocation_until_the_retry() {
    check_database_close("recovery-value");
}

#[test]
fn recovery_pair_carries_the_owner_across_the_return() {
    check_database_close("recovery-pair");
}

fn check_database_close(program: &str) {
    database_outcomes(program, &[2, 0]);
}

#[test]
fn finish_recovery_releases_once_on_every_work_and_cleanup_outcome() {
    database_outcomes("finish-recovery", &[0, 2, 3, 4]);
    check_database_close("finish-recovery-direct");
}

fn database_outcomes(program: &str, statuses: &[u8]) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/programs/{program}.alu"));
    let (_, declarations, visibility) = crate::explicit::sources::Sources::load(&path).unwrap();
    let program = crate::compiler::compile_saved(declarations, visibility, false, None).unwrap();
    for (argc, fail_at, status) in statuses
        .iter()
        .enumerate()
        .flat_map(|(i, &code)| [(i + 1, None, code), (i + 1, Some(1), 1)])
    {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let code = program.command(
            &vec![&b"test"[..]; argc],
            &mut io::empty(),
            &mut vec![],
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(code, Some(status));
        assert_eq!(alloc.requests, [4]);
        assert_eq!(alloc.released.len(), usize::from(fail_at.is_none()));
        if fail_at.is_none() {
            assert_eq!(alloc.released[0], b"data");
        }
    }
}

#[test]
fn finish_recovery_callback_preserves_the_private_ticket_allocation() {
    check_database_close("finish-recovery-callback");
}

#[test]
fn buffer_pair_releases_in_reverse_order_at_the_current_owner() {
    let program = compile(include_str!("../../tests/programs/buffer-pair.alu")).unwrap();
    let argv: &[&[u8]] = &[b"program", b"valid"];
    let left = &b"left"[..];
    let right = &b"right"[..];
    for (argc, fail_at, write_failure, code, released, bytes) in [
        (2, Some(1), 0, 1, vec![], ""),
        (2, Some(2), 0, 1, vec![left], ""),
        (1, None, 0, 2, vec![right, left], ""),
        (2, None, 1, 3, vec![left, right], ""),
        (2, None, 2, 3, vec![left, right], "left\n"),
        (2, None, 0, 0, vec![left, right], "left\nright\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut output = FailingLine(0, write_failure, vec![]);
        assert_eq!(
            program.command(
                &argv[..argc],
                &mut io::empty(),
                &mut output,
                &mut vec![],
                &mut alloc
            ),
            Some(code)
        );
        assert_eq!(alloc.requests, [4, 5][..fail_at.unwrap_or(2)]);
        assert_eq!(alloc.released, released);
        assert_eq!(output.2, bytes.as_bytes());
    }
}

#[test]
fn buffer_pair_finish_preserves_both_values_or_releases_the_partial_pair() {
    let program = compile(include_str!("../../tests/programs/buffer-pair-finish.alu")).unwrap();
    let args: &[&[u8]] = &[b"program", b"fail"];
    for (argc, fail_at, status) in [
        (1, None, 0),
        (1, Some(1), 1),
        (1, Some(2), 1),
        (2, None, 2),
        (2, Some(1), 3),
        (2, Some(2), 3),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &args[..argc],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(alloc.requests, [2, 4][..fail_at.unwrap_or(2)]);
        let released = [&b"sent"[..], &b"hi"[..]];
        let count = fail_at.map_or(2, |n| n - 1);
        assert_eq!(alloc.released, released[2 - count..]);
        assert_eq!(
            out,
            if fail_at.is_some() { "" } else { "hi\nsent\n" }.as_bytes()
        );
    }
}

#[test]
fn pair_pattern_last_borrow_ends_before_both_owners_move() {
    let program = compile(include_str!("../../tests/programs/pair-pattern.alu")).unwrap();
    for (fail_at, status, released, bytes) in [
        (Some(1), 1, vec![], ""),
        (Some(2), 1, vec![&b"sent"[..]], ""),
        (None, 0, vec![&b"hi"[..], &b""[..]], "hi\n\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(status)
        );
        assert_eq!(alloc.requests, [4, 2][..fail_at.unwrap_or(2)]);
        assert_eq!(alloc.released, released);
        assert_eq!(out, bytes.as_bytes());
    }
}

#[test]
fn named_release_frees_the_original_or_replacement_allocation_once() {
    let program = compile(include_str!("../../tests/programs/named-release.alu")).unwrap();
    let title = &b"hi"[..];
    let partial = &b"sent"[..];
    let finished = &b"sent!"[..];
    for (fail_at, write_failure, code, released, bytes) in [
        (Some(1), 0, 1, vec![], ""),
        (Some(2), 0, 1, vec![title], ""),
        (Some(3), 0, 1, vec![partial, title], ""),
        (None, 1, 2, vec![partial, finished, title], ""),
        (None, 2, 2, vec![partial, finished, title], "hi\n"),
        (None, 0, 0, vec![partial, finished, title], "hi\nsent!\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut output = FailingLine(0, write_failure, vec![]);
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut output,
                &mut vec![],
                &mut alloc
            ),
            Some(code)
        );
        assert_eq!(alloc.requests, [2, 4, 8][..fail_at.unwrap_or(3)]);
        assert_eq!(alloc.released, released);
        assert_eq!(output.2, bytes.as_bytes());
    }
}

#[test]
fn inline_retry_transfers_the_same_allocation_through_both_calls() {
    check_database_close("inline-retry");
}

#[test]
fn io_variant_matches_host_failures_after_releasing_the_buffer() {
    struct Fault(ErrorKind);
    impl crate::effects::HostOutput for Fault {
        fn line(&mut self, data: &[u8]) -> io::Result<()> {
            assert_eq!(data, b"done");
            Err(self.0.into())
        }
    }
    impl Read for Fault {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
    }
    let program = compile(include_str!("../../tests/programs/io-variant.alu")).unwrap();
    let mut allocator = Counting::default();
    for (failure, code) in [
        (ErrorKind::ConnectionReset, 19),
        (ErrorKind::Other, 11),
        (ErrorKind::TimedOut, 13),
    ] {
        assert_eq!(
            program.command(
                &[],
                &mut Fault(failure),
                &mut Vec::new(),
                &mut Vec::new(),
                &mut allocator
            ),
            Some(code)
        );
    }
    assert!(allocator.requests.is_empty());
    for (failure, code) in [
        (ErrorKind::BrokenPipe, 6),
        (ErrorKind::StorageFull, 7),
        (ErrorKind::PermissionDenied, 8),
    ] {
        let mut allocator = Counting::default();
        assert_eq!(
            program.command(
                &[],
                &mut io::empty(),
                &mut Fault(failure),
                &mut Vec::new(),
                &mut allocator
            ),
            Some(code)
        );
        assert_eq!(allocator.requests.len(), 1);
        assert_eq!(allocator.released, [b"done"]);
    }
}

#[test]
fn finish_recovery_preserves_both_allocations_and_their_release_order() {
    for (name, bytes) in [("buffer", &b"saved"[..]), ("string", "café".as_bytes())] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/programs/finish-recovery-{name}.alu"));
        let (_, declarations, visibility) = crate::explicit::sources::Sources::load(&path).unwrap();
        let program =
            crate::compiler::compile_saved(declarations, visibility, false, None).unwrap();
        for (argc, codes) in [(1, [0, 1, 2]), (2, [3, 1, 4])] {
            for (fail, code) in codes.into_iter().enumerate() {
                let mut alloc = Counting {
                    fail_at: (fail != 0).then_some(fail),
                    ..Default::default()
                };
                let mut output = Vec::new();
                let result = program.command(
                    &vec![&b"test"[..]; argc],
                    &mut io::empty(),
                    &mut output,
                    &mut vec![],
                    &mut alloc,
                );
                assert_eq!(result, Some(code), "{name} {argc} {fail}");
                let mut releases = vec![];
                if fail != 1 {
                    releases.push(b"data".to_vec());
                }
                if fail == 0 {
                    releases.push(bytes.to_vec());
                    if argc == 2 && name == "string" {
                        releases.reverse();
                    }
                }
                assert_eq!(alloc.requests, if fail == 1 { vec![4] } else { vec![4, 5] });
                assert_eq!(alloc.released, releases);
                assert_eq!(
                    output,
                    if fail == 0 {
                        [bytes, b"\n"].concat()
                    } else {
                        vec![]
                    }
                );
            }
        }
    }
}

#[test]
fn recovery_storage_moves_the_only_allocation_to_the_active_arm() {
    database_outcomes("recovery-storage", &[0, 2]);
}

#[test]
fn inline_finish_releases_owners_after_evaluating_both_arguments() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/inline-finish.alu");
    let (_, declarations, visibility) = crate::explicit::sources::Sources::load(&path).unwrap();
    let program = crate::compiler::compile_saved(declarations, visibility, false, None).unwrap();
    for (argc, fail_at, code, output, sizes, released) in [
        (1, Some(1), 1, "", &[4][..], &[][..]),
        (1, Some(2), 4, "next\n", &[4, 5], &["data"]),
        (1, None, 0, "next\nsaved\n", &[4, 5], &["data", "saved"]),
        (2, None, 4, "work\nnext\n", &[4], &["data"]),
        (3, None, 2, "work\nnext\n", &[4], &["data"]),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        let status = program.command(
            &vec![&b"test"[..]; argc],
            &mut io::empty(),
            &mut out,
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(status, Some(code));
        assert_eq!(out, output.as_bytes());
        assert_eq!(alloc.requests, sizes);
        assert_eq!(
            alloc.released,
            released.iter().map(|s| s.as_bytes()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn selected_storage_append_replaces_only_the_destination_on_success() {
    let program = compile(include_str!(
        "../../tests/programs/selected-storage-append.alu"
    ))
    .unwrap();
    let argv: &[&[u8]] = &[b"test", b"first"];
    for (argc, fail_at, requests, released, lines) in [
        (
            1,
            None,
            vec![4, 4, 8],
            vec!["east", "eastwest", "!"],
            "!\neastwest\n",
        ),
        (1, Some(1), vec![4, 4], vec!["east"], "\neast\n"),
        (1, Some(2), vec![4, 4, 4], vec!["west", "!"], "!\nwest\n"),
        (1, Some(3), vec![4, 4, 8], vec!["east", "!"], "!\neast\n"),
        (
            2,
            None,
            vec![4, 4, 8],
            vec!["west", "!", "westeast"],
            "westeast\n!\n",
        ),
        (2, Some(1), vec![4, 4, 4], vec!["!", "east"], "east\n!\n"),
        (2, Some(2), vec![4, 4], vec!["west"], "west\n\n"),
        (2, Some(3), vec![4, 4, 8], vec!["!", "west"], "west\n!\n"),
    ] {
        let mut alloc = Counting {
            fail_at,
            ..Default::default()
        };
        let mut out = vec![];
        assert_eq!(
            program.command(
                &argv[..argc],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut alloc
            ),
            Some(0)
        );
        assert_eq!(out, lines.as_bytes());
        assert_eq!(alloc.requests, requests);
        assert_eq!(
            alloc.released,
            released.into_iter().map(str::as_bytes).collect::<Vec<_>>()
        );
    }
}

#[path = "../../tests/support/cleanup.rs"]
mod cleanup;

#[test]
fn ownership_model_requires_one_move_per_owner_on_each_exit() {
    let mut accepted = 0;
    let mut rejected = 0;
    for case in cleanup::cases().into_iter().chain(cleanup::transfers()) {
        let source = &case.source;
        let result = compile(source);
        if !case.errors.is_empty() {
            let err = result.err().unwrap_or_else(|| panic!("accepted {source}"));
            assert!(
                case.errors
                    .iter()
                    .any(|message| err.message.contains(message)),
                "{source}\n{err:?}"
            );
            rejected += 1;
            continue;
        }
        let program = result.unwrap_or_else(|e| panic!("{source}\n{e:?}"));
        accepted += 1;
        for run in case.runs {
            let mut alloc = Counting {
                fail_at: (run.fail_alloc != 0).then_some(run.fail_alloc),
                ..Default::default()
            };
            let mut output = FailingLine(0, run.fail_write, vec![]);
            let status = program.command(
                &[b"test".as_slice(), b"fail"][..=usize::from(run.fail_close)],
                &mut io::empty(),
                &mut output,
                &mut vec![],
                &mut alloc,
            );
            assert_eq!(status, Some(run.status), "{source}");
            assert_eq!(output.0, run.writes, "{source}");
            assert_eq!(output.2, run.output.as_bytes(), "{source}");
            assert_eq!(alloc.requests, [1, 2][..run.requests], "{source}");
            assert_eq!(
                alloc
                    .released
                    .iter()
                    .map(|block| block[0])
                    .collect::<Vec<_>>(),
                run.releases.as_bytes(),
                "{source}"
            );
        }
    }
    println!("{rejected} rejected, {accepted} valid cleanup plans");
}

#[test]
fn ownership_model_rejects_lost_and_reused_owners_across_finish() {
    let source = include_str!("../../tests/programs/finish-split.alu");
    let reject = |edit: String, reason: &str| {
        let err = compile(&edit)
            .err()
            .unwrap_or_else(|| panic!("accepted {edit}"));
        assert!(err.message.contains(reason), "{edit}\n{err:?}");
    };
    for (before, after, reason) in [
        ("Ok(pack", "discard a.len(); Ok(pack", "moved buffer"),
        (
            "(move right,",
            "discard row.left.len(); (move right,",
            "moved struct",
        ),
        (
            "match move result",
            "let old = move work; match move result",
            "moved result",
        ),
        (
            "match move result",
            "let old = move result; match move result",
            "moved result",
        ),
        (
            "let (x, y)",
            "let (p, q) = move pair; let (x, y)",
            "moved struct",
        ),
    ] {
        reject(source.replace(before, after), reason);
    }
    for (name, status) in [("pair", 0), ("saved", 2)] {
        let call = format!("consume(move {name}, alloc, {status})");
        reject(
            source.replace(&call, &status.to_string()),
            "ownership differs across paths",
        );
        reject(
            source.replace(&call, &format!("{{ discard {call}; {call} }}")),
            "moved struct",
        );
    }
    for name in ["x", "y"] {
        let free = format!("defer Buffer.free(move {name}, alloc);");
        reject(source.replace(&free, ""), "without Buffer.free");
        reject(
            source.replace(&free, &format!("{free} {free}")),
            "reserved by defer",
        );
    }
    // A failed second argument exits before pack starts. The old
    // errdefer bindings have already moved into row.
    reject(
        source
            .replace("let ready = Stdout.line(b\"ready\")?;", "")
            .replace("move row, ready", "move row, Stdout.line(b\"ready\")?"),
        "moved buffer",
    );
    // Isolate the temporary in the argument list without any scheduled
    // releases. The failed write leaves neither field with a recipient.
    let stranded = format!(
        r#"{source}
fn forward<A>(row: Row<A>) -> Result<(Buffer<A>, Buffer<A>), WriteError> needs Stdout {{
    Ok(pack(move row, Stdout.line(b"ready")?))
}}"#
    );
    let err = compile(&stranded).err().expect("lost row");
    assert!(
        err.message
            .contains("without releasing or transferring field"),
        "{err:?}"
    );
    assert_eq!(&stranded[err.span], "?");
}

#[test]
fn ownership_model_arena_growth_keeps_the_other_pool_live_across_reset() {
    let source = include_str!("../../tests/programs/arena-swap.alu");
    for (capacity, outputs) in [
        (3, ["a\nb\nnew\nK\n", "b\na\nnew\nK\n"]),
        (4, ["a+\nb\nnew\nK\n", "b+\na\nnew\nK\n"]),
    ] {
        let program = compile(&source.replace("fixed(4)", &format!("fixed({capacity})"))).unwrap();
        for (swap, expected) in outputs.iter().enumerate() {
            let mut host = Counting::default();
            let mut out = vec![];
            let status = program.command(
                &[b"test".as_slice(), b"swap"][..=swap],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut host,
            );
            assert_eq!(status, Some(0));
            assert_eq!(out, expected.as_bytes());
            assert!(host.requests.is_empty() && host.released.is_empty());
        }
    }
}

#[test]
fn ownership_model_rejects_mixed_pools_and_escaping_callback_views() {
    let source = include_str!("../../tests/programs/arena-swap.alu");
    for (before, after, reason) in [
        ("move a, scratch", "move a, saved", "expected S, found K"),
        ("b\"+\", scratch", "b\"+\", saved", "expected S, found K"),
        (
            "&mut a, &mut b",
            "&mut marker, &mut b",
            "expected K, found S",
        ),
        ("let mut a:", "pool.reset(); let mut a:", "already borrowed"),
    ] {
        let bad = source.replace(before, after);
        let err = compile(&bad)
            .err()
            .unwrap_or_else(|| panic!("accepted {bad}"));
        assert!(err.message.contains(reason), "{err:?}");
    }
    for name in ["a", "b"] {
        let origin = format!("{name}.bytes()");
        for view in [
            format!("view({origin})"),
            format!("through({origin}, view)"),
        ] {
            let bad = source.replace("through(marker.bytes(), view)", &view);
            let err = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
            assert_eq!(
                &bad[err.span.clone()],
                format!("Buffer.free(move {name}, scratch)")
            );
            let start = bad.rfind(&origin).unwrap();
            assert!(
                err.labels()
                    .iter()
                    .any(|(span, label)| label == "borrow starts here"
                        && *span == (start..start + origin.len())),
                "{err:?}"
            );
        }
    }
}

#[path = "../../tests/support/exit_scopes.rs"]
mod exit_scopes;

#[test]
fn ownership_model_observes_releases_before_and_after_the_recovery_code() {
    for source in exit_scopes::programs() {
        check_exit_scopes(&source, &exit_scopes::RUNS);
    }
}

#[test]
fn fallible_cursor_releases_the_body_before_the_catch_and_the_owner_after() {
    check_exit_scopes(exit_scopes::CURSOR, &exit_scopes::CURSOR_RUNS);
}

fn check_exit_scopes(source: &str, runs: &[exit_scopes::Run]) {
    use crate::effects::HostOutput;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Trace {
        events: RefCell<Vec<u8>>,
        requests: std::cell::Cell<usize>,
    }

    impl HostOutput for &Trace {
        fn line(&mut self, data: &[u8]) -> io::Result<()> {
            self.events.borrow_mut().line(data)
        }
    }

    impl Allocator for &Trace {
        fn allocate(&mut self, size: usize) -> Result<Vec<u8>, Failure> {
            self.requests.set(self.requests.get() + 1);
            System.allocate(size)
        }

        fn free(&mut self, block: Vec<u8>) {
            self.events.borrow_mut().push(b'-');
            self.line(&block).unwrap();
            System.free(block);
        }
    }

    let program = compile(source).unwrap();
    for (n, (status, events, requests)) in runs.iter().copied().enumerate() {
        let trace = Trace::default();
        let result = program
            .command_outcome(
                &[b"x".as_slice(); 4][..=n],
                &mut io::empty(),
                &mut &trace,
                &mut vec![],
                &mut &trace,
            )
            .unwrap();
        assert_eq!(result.ok(), status, "{source}");
        assert_eq!(trace.requests.get(), requests);
        assert_eq!(trace.events.into_inner(), events.as_bytes(), "{source}");
    }
}

#[test]
fn ownership_model_protects_the_capture_and_both_live_cleanup_scopes() {
    let source = exit_scopes::SOURCE;
    for (bad, reason) in [
        (
            source.replace("notify(mark);", "discard flag[0]; notify(mark);"),
            "already mutably borrowed",
        ),
        (
            source
                .replace("let outcome =", "let saved = &flag[0..1]; let outcome =")
                .replace("Stdout.line(&flag[0..1])", "Stdout.line(saved)"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("defer Buffer.free(move inner, alloc);", ""),
            "without Buffer.free",
        ),
        (
            source.replace("defer Buffer.free(move outer, alloc);", ""),
            "without Buffer.free",
        ),
        (
            exit_scopes::programs()[1].replace("errdefer Buffer.free(move inner, alloc);", ""),
            "ownership differs across paths",
        ),
    ] {
        let err = compile(&bad)
            .err()
            .unwrap_or_else(|| panic!("accepted {bad}"));
        assert!(err.message.contains(reason), "{err:?}");
    }
    let handoff = source
        .replace("Stdout, Abort {", "Stdout, Abort, Stall {")
        .replace(
            "notify(mark);",
            "if argv.len() == 4 { stop(); } notify(mark);",
        )
        + "\nfn stop() -> Never needs Abort { abort() }";
    let err = compile(&handoff)
        .err()
        .expect("handoff stranded both buffers");
    assert!(err.message.contains("permanent handoff"), "{err:?}");
    assert_eq!(&handoff[err.span], "stop()");
}

#[test]
fn ownership_model_branch_releases_the_owner_on_each_reaching_path() {
    let program = compile(include_str!("../../tests/programs/branch-owner.alu")).unwrap();
    for (n, expected) in ["xx\nsaved\n", "short\n", "saved\n"]
        .into_iter()
        .enumerate()
    {
        let mut alloc = Counting::default();
        let mut output = vec![];
        let status = program.command(
            &[b"x".as_slice(); 3][..=n],
            &mut io::empty(),
            &mut output,
            &mut vec![],
            &mut alloc,
        );
        assert_eq!(status, Some(0));
        assert_eq!(output, expected.as_bytes());
        assert_eq!(alloc.requests, [5]);
        assert_eq!(alloc.released, [b"saved"]);
    }
}

#[test]
fn chained_cleanup_releases_the_same_blocks_after_every_outcome() {
    for source in cleanup::chained() {
        check_chained_cleanup(&source);
    }
}

fn check_chained_cleanup(source: &str) {
    let program = compile(source).unwrap();
    let left = b"left".as_slice();
    let right = b"right".as_slice();
    for argc in 1..=3 {
        for (fail_at, fail_write, code, writes, releases, bytes) in [
            (Some(1), 0, 1, 0, vec![], ""),
            (Some(2), 0, 1, 0, vec![left], ""),
            (None, 1, 2, 1, vec![right, left], ""),
            (None, 2, 2, 2, vec![right, left], "left\n"),
            (None, 0, 0, 2, vec![right, left], "left\nright\n"),
        ] {
            let mut alloc = Counting {
                fail_at,
                ..Counting::default()
            };
            let mut output = FailingLine(0, fail_write, vec![]);
            let status = program.command(
                &[b"x".as_slice(); 3][..argc],
                &mut io::empty(),
                &mut output,
                &mut vec![],
                &mut alloc,
            );
            assert_eq!(status, Some(code), "argc {argc}");
            assert_eq!(alloc.requests, [4, 5][..fail_at.unwrap_or(2)]);
            assert_eq!(alloc.released, releases);
            assert_eq!(output.0, writes);
            assert_eq!(output.2, bytes.as_bytes());
        }
    }
}

#[path = "../../tests/support/if_let.rs"]
mod if_let;

#[test]
fn if_let_and_match_release_both_buffers_on_every_guard_exit() {
    for source in if_let::attempts() {
        check_attempts(&source, 3);
    }
}

#[test]
fn typed_sequence_releases_the_index_before_reset_even_when_growth_fails() {
    let source = include_str!("../../tests/programs/ordered-slots.alu");
    for (capacity, expected) in [(56, 2), (57, 0)] {
        let program = compile(&source.replace("fixed(57)", &format!("fixed({capacity})"))).unwrap();
        let mut host = Counting::default();
        let status = program.command(
            &[b"ordered-slots"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut host,
        );
        assert_eq!(status, Some(expected), "{capacity}");
        assert!(host.requests.is_empty());
    }
}

#[test]
fn typed_sequence_preserves_records_and_releases_each_successful_allocation() {
    use super::{Fixed, RecordValue};

    struct Records {
        arena: Fixed,
        requests: Vec<usize>,
        fail_at: Option<usize>,
    }

    impl Allocator for Records {
        fn allocate(&mut self, _: usize) -> Result<Vec<u8>, Failure> {
            panic!("unexpected byte allocation")
        }

        fn free(&mut self, _: Vec<u8>) {
            panic!("unexpected byte release")
        }

        fn allocate_records<'a>(
            &mut self,
            count: usize,
            bytes: usize,
        ) -> Result<Vec<RecordValue<'a>>, Failure> {
            self.requests.push(bytes);
            if self.fail_at == Some(self.requests.len()) {
                return Err(Failure::OutOfMemory);
            }
            (&self.arena).allocate_records(count, bytes)
        }

        fn free_records(&mut self, block: Vec<RecordValue<'_>>) {
            (&self.arena).free_records(block);
        }
    }

    let source = include_str!("../../tests/programs/typed-sequence.alu");
    let retry = source.replace(
        "let third =",
        "discard appendGrowing(&mut hits, Match { line: 8, start: 0, end: 2 }, alloc); let third =",
    );
    let program = compile(source).unwrap();
    let retried = compile(&retry).unwrap();
    let stride = 3 * size_of::<usize>();
    let sizes = [stride, 2 * stride, 4 * stride, 8, 16];
    let run = |program: &crate::compiler::Program, fail_at, expected, requests: &[usize]| {
        let mut allocator = Records {
            arena: Fixed::new(sizes.iter().sum()),
            requests: vec![],
            fail_at,
        };
        let status = program.command(
            &[b"typed-sequence"],
            &mut io::empty(),
            &mut Vec::new(),
            &mut io::sink(),
            &mut allocator,
        );
        assert_eq!(status, Some(expected));
        assert_eq!(allocator.requests, requests);
        allocator.arena.reset();
    };
    run(&program, None, 0, &sizes);
    for failure in 1..=sizes.len() {
        run(&program, Some(failure), 2, &sizes[..failure]);
    }
    run(
        &retried,
        Some(3),
        0,
        &[stride, 2 * stride, 4 * stride, 4 * stride, 8, 16],
    );
}

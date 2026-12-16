use crate::compiler::compile;
use std::io;

fn capture() -> &'static str {
    crate::compiler::helpers(include_str!("../../examples/capture.alu"))
}

#[test]
fn grep_captures_raw_bytes_and_reserves_the_last_byte_for_lf() {
    let line = crate::compiler::helpers(include_str!("../../examples/line.alu"));
    assert!(capture().ends_with(&line[line.find("fn report(").unwrap()..]));
    let program = compile(capture()).unwrap();
    let run = program.reporter("visit");
    let mut stdout = Vec::new();
    for (input, expected) in [
        (&b"\0\xffark\r"[..], Ok(true)),
        (b"elm", Ok(false)),
        (&[b'a'; 8191], Ok(true)),
        (&[b'a'; 8192], Err(io::ErrorKind::StorageFull)),
        (&[b'b'; 8192], Ok(false)),
    ] {
        assert_eq!(run.report(b"a", input, &mut stdout), expected);
    }
    assert!(stdout.is_empty());
}

fn run(source: &str) -> bool {
    compile(source)
        .unwrap()
        .reporter("exercise")
        .report(b"ab", b"c", &mut Vec::new())
        .unwrap()
}

#[test]
fn successive_requests_append_and_a_failed_write_leaves_the_prefix_intact() {
    let (definition, _) = capture().split_once("fn visit").unwrap();
    let source = format!(
        "{definition}{}",
        "
        fn emit(a: Bytes, b: Bytes) -> Result<Unit, WriteError> needs Output {
            Output.line(a)?;
            Output.line(b)?;
            Output.line(a)?;
            Output.line(b)
        }
        fn exercise(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            let mut out = [99u8; 7];
            let mut n = 0;
            discard handle emit(a, b) with Capture(&mut out, &mut n);
            Ok(n == 5 && out[0] == 97u8 && out[1] == 98u8 && out[2] == 10u8
                && out[3] == 99u8 && out[4] == 10u8 && out[5] == 99u8)
        }"
    );
    assert!(run(&source));
}

const COUNT: &str = "
    effect Count { fn tick() -> Unit; fn current() -> usize; }
    handler Counter(n: &mut usize) implements Count {
        fn current() -> usize { n }
        fn tick() -> Unit { if n < 100 { n += 1; } }
    }
    fn tick() -> Unit needs Count { Count.tick(); }";

#[test]
fn methods_share_state_across_helpers_but_nested_installations_are_independent() {
    let source = format!(
        "{COUNT}{}",
        "
        fn twice() -> usize needs Count {
            tick();
            tick();
            Count.current()
        }
        fn nested() -> Bool needs Count {
            let mut inner = 10;
            tick();
            let fromInner = handle twice() with Counter(&mut inner);
            fromInner == 12 && inner == 12 && Count.current() == 1
        }
        fn exercise(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            let mut outer = 0;
            let ok = handle nested() with Counter(&mut outer);
            Ok(ok && outer == 1 && outer < (handle twice() with Counter(&mut outer)) && outer == 3)
        }"
    );
    assert!(run(&source));
}

#[test]
fn a_method_can_reborrow_its_capture_and_propagate_an_error_after_a_write() {
    let source = format!(
        "{COUNT}{}",
        "
        effect Emit { fn send() -> Result<Unit, WriteError>; }
        handler CountThenFail(calls: &mut usize) implements Emit {
            fn send() -> Result<Unit, WriteError> {
                handle tick() with Counter(&mut calls);
                Err(WriteError.BrokenPipe)
            }
        }
        fn exercise(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            let mut n = 0;
            discard handle Emit.send() with CountThenFail(&mut n);
            Ok(n == 1)
        }"
    );
    assert!(run(&source));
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
fn record_state_excludes_aliases_and_invalidates_field_bounds() {
    let setup = "
        struct Lamp { on: Bool, calls: usize }
        effect Indicator { fn set(on: Bool) -> Unit; }
        handler Output(lamp: &mut Lamp) implements Indicator {
            fn set(on: Bool) -> Unit {
                lamp.on = on;
                if lamp.calls < 2 { lamp.calls += 1; }
            }
        }";
    for (body, message) in [
        (
            "handle Indicator.set(lamp.on) with Output(&mut lamp);",
            "already borrowed",
        ),
        (
            "handle (handle Indicator.set(true) with Output(&mut lamp)) with Output(&mut lamp);",
            "already borrowed",
        ),
        (
            "let shared = &lamp; handle Indicator.set(true) with Output(&mut lamp); discard shared.on;",
            "conflicting borrow",
        ),
        (
            "let alias = &mut lamp; handle Indicator.set(lamp.on) with Output(&mut alias);",
            "already borrowed",
        ),
        (
            "let alias = &mut lamp; let bytes = b\"X\"; handle Indicator.set(true) with Output(&mut alias); discard bytes[lamp.calls];",
            "cannot prove the byte index",
        ),
    ] {
        reject(
            &format!(
                "{setup} fn test() -> Unit {{ let mut lamp = Lamp {{ on: false, calls: 0 }}; {body} }}"
            ),
            message,
        );
    }
    reject(
        &setup.replace(
            "on: Bool, calls: usize",
            "on: Bool, calls: usize, view: Bytes",
        ),
        "without views or owned resources",
    );
}

#[test]
fn capture_names_types_and_exclusivity_are_checked_even_for_unused_methods() {
    for (body, message) in [
        (
            "let n = 0; handle tick() with Counter(&mut n);",
            "immutable",
        ),
        ("handle tick() with Counter;", "expects 1 state"),
        (
            "let mut n = [0u8; 1]; handle tick() with Counter(&mut n);",
            "expected &mut usize",
        ),
        (
            "let mut n = 0; discard handle n with Counter(&mut n);",
            "already mutably borrowed",
        ),
        (
            "let mut n = 0; handle (handle tick() with Counter(&mut n)) with Counter(&mut n);",
            "already mutably borrowed",
        ),
        (
            "let mut n = 0; handle tick() with Pair(&mut n, &mut n);",
            "twice",
        ),
    ] {
        reject(
            &format!(
                "{COUNT} handler Pair(n: &mut usize, m: &mut usize) implements Count {{
            fn tick() -> Unit {{}} fn current() -> usize {{ n }}
        }} fn test() -> Unit {{ {body} }}"
            ),
            message,
        );
    }
    reject(
        &COUNT.replace(
            "Counter(n: &mut usize)",
            "Counter(n: &mut usize, n: &mut usize)",
        ),
        "duplicate handler capture",
    );
    reject(
        "effect E { fn f(x: usize) -> Unit; }
        handler H(n: &mut usize) implements E { fn f(n: usize) -> Unit {} }",
        "shadows handler capture",
    );
}

#[test]
fn counter_bounds_expire_at_the_end_of_a_handle_expression() {
    let source = format!(
        "{COUNT}{}",
        "
        fn read() -> u8 {
            let mut n = 0;
            let buf = [0u8; 1];
            handle tick() with Counter(&mut n);
            buf[n]
        }"
    );
    reject(&source, "cannot prove the byte index");
    compile(&source.replace("buf[n]", "if n < buf.len() { return buf[n]; } 0u8")).unwrap();
}

#[test]
fn arrays_cannot_escape_or_bypass_index_and_element_checks() {
    for (body, message) in [
        ("let other = buf;", "cannot copy"),
        ("buf[0] = 1;", "expected u8"),
        ("buf[0] = 256u8;", "byte in 0..=255"),
        ("buf[2] = 1u8;", "cannot prove the byte index"),
        ("discard buf[2];", "cannot prove the byte index"),
    ] {
        reject(
            &format!("fn f() -> Unit {{ let mut buf = [0u8; 2]; {body} }}"),
            message,
        );
    }
    reject(
        "effect E { fn put() -> Unit; }
        handler H(b: &mut [u8]) implements E { fn put() -> Unit { b[0] = 1u8; } }",
        "cannot prove the byte index",
    );
}

#[test]
fn a_forwarding_handler_updates_the_correct_slots_in_both_installers() {
    let source = format!(
        "{COUNT}{}",
        "
        handler Double(calls: &mut usize) implements Count {
            fn current() -> usize needs Count { Count.current() }
            fn tick() -> Unit needs Count {
                if calls < 50 { calls += 1; }
                Count.tick();
                Count.tick();
            }
        }
        fn decorate() -> Bool needs Count {
            let mut requests = 0;
            handle tick() with Double(&mut requests);
            requests == 1
        }
        fn exercise(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            let mut ticks = 0;
            let ok = handle decorate() with Counter(&mut ticks);
            Ok(ok && ticks == 2)
        }"
    );
    assert!(run(&source));
}

const SLICES: &str = include_str!("../../tests/programs/handler-slices.alu");

#[test]
fn handler_slices_require_disjoint_bytes_in_both_capture_orders() {
    compare_slices(
        SLICES.split("fn fill").next().unwrap(),
        [
            "handle mark() with Two(&mut a, &mut b)",
            "handle mark() with Two(&mut b, &mut a)",
        ],
    );
}

fn compare_slices(definitions: &str, calls: [&str; 2]) {
    let ranges = (0..=3)
        .flat_map(|start| (start..=3).map(move |end| start..end))
        .collect::<Vec<_>>();
    for a in &ranges {
        for b in &ranges {
            for call in calls {
                let src = format!(
                    "{definitions}
                    fn test() -> Unit {{
                        let mut root = [0u8; 5];
                        let data = &mut root[1..4];
                        let a = &mut data[{a:?}];
                        let b = &mut data[{b:?}];
                        {call};
                    }}"
                );
                if a.clone().any(|i| b.contains(&i)) {
                    reject(&src, "ranges are disjoint");
                } else {
                    compile(&src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
                }
            }
        }
    }
}

#[test]
fn handler_slices_keep_ancestors_and_the_active_call_exclusive() {
    for args in ["&mut a, &mut a", "&mut data, &mut a", "&mut a, &mut data"] {
        reject(&SLICES.replace("&mut a, &mut b", args), "twice");
    }
    for name in ["data", "a", "b"] {
        reject(
            &SLICES.replace("handle mark()", &format!("discard handle {name}.len()")),
            "already mutably borrowed",
        );
    }
    let overlap = include_str!("../../tests/programs/handler-slices-overlap.alu");
    reject(overlap, "ranges are disjoint");
    reject(
        &overlap.replace("handle mark()", "handle Mark.put()"),
        "ranges are disjoint",
    );
    let split = include_str!("../../tests/programs/split-result.alu")
        .split("fn useBoth")
        .next()
        .unwrap();
    let pair = SLICES.replace(
        "let a = &mut data[0..mid];\n        let b = &mut data[mid..data.len()];",
        "let (a, b) = splitAt(&mut data, mid);",
    );
    compile(&format!("{split}{pair}")).unwrap();
}

const SIBLING: &str = include_str!("../../tests/programs/handler-sibling.alu");

#[test]
fn handler_sibling_borrows_are_disjoint_in_either_evaluation_order() {
    compare_slices(
        SIBLING.split("fn paint").next().unwrap(),
        [
            "handle fill(a) with Left(&mut b)",
            "handle fill(b) with Left(&mut a)",
        ],
    );
}

#[test]
fn handler_sibling_preserves_parent_and_child_exclusivity_and_split_promises() {
    for value in ["left", "&mut data", "&mut left[0..mid]"] {
        reject(
            &SIBLING.replace("fill(right)", &format!("fill({value})")),
            "already mutably borrowed",
        );
    }
    let descendant = SIBLING.replace(
        "handle fill(right)",
        "let child = &mut left[0..mid]; handle fill(child)",
    );
    reject(&descendant, "already mutably borrowed");
    let nested = SIBLING.replace(
        "handle fill(right)",
        "handle (handle Mark.put() with Left(&mut right))",
    );
    compile(&nested).unwrap();
    reject(
        &nested.replace("data[mid..data.len()]", "data[0..data.len()]"),
        "ranges are disjoint",
    );
    let split = include_str!("../../tests/programs/split-result.alu")
        .split("fn useBoth")
        .next()
        .unwrap();
    let pair = SIBLING.replace(
        "let left = &mut data[0..mid];\n        let right = &mut data[mid..data.len()];",
        "let (left, right) = splitAt(&mut data, mid);",
    );
    compile(&format!("{split}{pair}")).unwrap();
}

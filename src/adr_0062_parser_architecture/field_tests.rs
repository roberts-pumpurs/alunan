use super::{parse, recover};
use crate::compiler::compile;

fn reject(source: &str, site: &str, reason: &str) {
    let error = compile(source).err().expect(source);
    let at = source.rfind(site).unwrap();
    assert_eq!(error.span, at..at + site.len(), "{error:?}");
    assert!(error.message.contains(reason), "{source}: {error:?}");
}

#[test]
fn fields_require_distinct_declared_names_and_local_values() {
    for (fields, site, reason) in [
        ("host: host, host", "host", "duplicate field"),
        ("host, host: path", "host", "duplicate field"),
        ("host, server", "server", "no field"),
        ("host, server: path", "server", "no field"),
        ("host,", "Request { host, }", "missing field `path`"),
        ("host, path", "path", "unknown variable `path`"),
    ] {
        let source = format!(
            "struct Request {{ host: Bytes, path: Bytes }}
             fn request(host: Bytes) -> Request from host {{ Request {{ {fields} }} }}"
        );
        reject(&source, site, reason);
    }
    reject(
        "struct Flag { None: Bool } fn flag() -> Flag { Flag { None, } }",
        "None",
        "None: None",
    );
}

#[test]
fn bare_fields_do_not_move_or_copy_owners() {
    let source = include_str!("../../tests/programs/chained-cleanup.alu").replace("ok: ok", "ok");
    let bare = source.replace("left: move left", "left");
    let error = compile(&bare).err().unwrap();
    let at = bare.find("left, right:").unwrap();
    assert_eq!(error.span, at..at + 4, "{error:?}");
    assert!(error.message.contains("left: move left"), "{error:?}");

    let reused = source.replace(
        "right: move right, ok",
        "right: move right, ok: left.bytes().len() == 0",
    );
    let error = compile(&reused).err().unwrap();
    assert!(error.message.contains("moved buffer"), "{error:?}");
    assert!(reused[error.span].starts_with("left"));
}

#[test]
fn selector_names_can_also_construct_records_with_shorthand() {
    compile(
        "struct only { x: usize, y: usize, z: usize }
         struct without { x: usize }
         type XY = only only { x, y };
         type Z = only without { x, y };
         fn compare(x: usize, y: usize, z: usize) -> Bool {
             let row = only { x, y, z };
             row.y > without { x, }.x
         }",
    )
    .unwrap();
}

#[test]
fn single_bare_field_needs_a_comma_but_a_block_can_return_a_name() {
    let source = include_str!("../../tests/programs/struct-view.alu");
    compile(&source.replace("text: text", "text,")).unwrap();
    for name in ["text", "only"] {
        let ambiguous = source.replace("text: text", name);
        let error = parse(&ambiguous).err().unwrap();
        assert_eq!(&ambiguous[error.span.clone()], name);
        assert!(
            error.message.contains(&format!("{{ {name}, }}")),
            "{error:?}"
        );
        assert!(
            error.message.contains(&format!("{{ {name}: {name} }}")),
            "{error:?}"
        );
    }
    let header = parse("fn f { x }").err().unwrap();
    assert_eq!(header.span, 5..6);
    parse(
        "enum Role { Client, Server }
           fn identity(x: Bool) -> Bool { x }
           fn select(s: S only { host, path }, t: S without { a, b }) -> Unit {}
           fn choose(x: A | B) -> Bool { match x { a: A => true, b: B => false } }",
    )
    .unwrap();
}

#[test]
fn final_commas_preserve_callback_restrictions_and_arity() {
    let src = "fn visit<E: NoRaise>(work: fn(Bool,) needs E forbids Suspend,) -> Unit needs E { work(true,); }
               fn record(x: Bool,) -> Unit forbids Suspend {}
               fn main() -> Unit { visit(record,); }";
    compile(src).unwrap();
    reject(
        &src.replace("Unit forbids Suspend {}", "Unit needs Suspend {}"),
        "record",
        "forbids",
    );
    reject(
        "fn f(x: Bool, y: Bool,) -> Bool { x && y } fn g(x: Bool) -> Bool { f(x,) }",
        "f(x,)",
        "argument",
    );
}

#[test]
fn empty_enum_and_match_lists_reach_their_semantic_checks() {
    reject("enum Empty {}", "enum Empty {}", "at least one variant");
    reject(
        "fn f() -> Int { match true {} }",
        "match true {}",
        "missing match arm for false",
    );
}

#[test]
fn stray_commas_report_the_token_and_recover() {
    for bad in [
        "fn g() -> Unit { f(,); }",
        "fn g() -> Unit { f(x,,); }",
        "fn f(x: Bool,,) -> Bool { x }",
        "fn f(cb: fn(Bool,,)) -> Unit {}",
        "fn f() -> Unit { let r = R { x,, }; }",
        "enum State { Started,, }",
        "fn f() -> Bool { match true { true => true,, } }",
        "fn f(x: R only { a,, }) -> Unit {}",
        "fn f(x: R) -> Unit { let { a,, } = move x; }",
    ] {
        let source = format!("{bad} fn after() -> Unit {{ let n = ; }}");
        let (_, errors) = recover(&source);
        assert_eq!(errors.len(), 2, "{bad}: {errors:?}");
        let at = bad.rfind(',').unwrap();
        assert_eq!(errors[0].span, at..at + 1, "{bad}: {errors:?}");
        assert_eq!(&source[errors[1].span.clone()], ";");
    }
    for bad in [
        "(x,)",
        "f(,x)",
        "R { x.y, }",
        "R { move x, }",
        "R { x, ..old }",
    ] {
        assert!(
            parse(&format!("fn f() -> Unit {{ {bad} }}")).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn commas_apply_to_calls_but_not_to_unrelated_lists() {
    parse(
        "fn f(x: Bool,) -> Bool {
               let a = call<Policy>(x, // last argument
               );
               let b = comptime evaluate(true,);
               if a { x } else if b { empty() } else { false }
           }",
    )
    .unwrap();
    for bad in [
        "fn f(x: List<Bool,>) -> Unit {}",
        "fn f() -> Unit needs Stdout, {}",
        "fn f() -> Unit { let (x, y,) = pair(); }",
        "fn f() -> Unit { discard handle work() with Log(&x,); }",
        "fn f() -> Unit { discard (x, y,); }",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

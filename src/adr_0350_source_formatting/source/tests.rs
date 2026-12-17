use super::*;

fn formatted(input: &str, expected: &str) {
    let path = Path::new("fixture.alu");
    let actual = format(path, input).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(format(path, &actual).unwrap(), actual);
}

#[test]
fn tight_input_distinguishes_generic_arguments_borrows_and_comparisons() {
    formatted(
        "fn f < A > (x: & mut Buffer < A > , y:& [ u8 ])->Result< Option<A> ,Error>{\nif x.len()<y.len()&&y[0]>0u8{ return Err(Error); }\nOk(take(& mut x, & y [0 .. 1 ] ) ? )\n}",
        "fn f<A>(x: &mut Buffer<A>, y: &[u8]) -> Result<Option<A>, Error> {\n    if x.len() < y.len() && y[0] > 0u8 { return Err(Error); }\n    Ok(take(&mut x, &y[0..1])?)\n}",
    );
    formatted(
        "type Slice < A > =Result<{n:usize|n>0&&n<42},A>;\nfn f()->Int{-2*3--4}",
        "type Slice<A> = Result<{ n: usize | n > 0 && n < 42 }, A>;\nfn f() -> Int { -2 * 3 - -4 }",
    );
}

#[test]
fn callback_lifetimes_and_multiline_signatures() {
    formatted(
        "fn scan<A>() -> Unit\nneeds Stdout,Alloc<A>,\nFree<A>,Stall {\nrun(\n1,\n2,\n);\n}",
        "fn scan<A>() -> Unit\n    needs Stdout, Alloc<A>,\n    Free<A>, Stall {\n    run(\n        1,\n        2,\n    );\n}",
    );
    formatted(
        "fn apply(\nf:fn < 'a > ( & 'a [u8] )->& 'a [u8],\ntext:Bytes,\n)\n->Bytes from text{f(text)}",
        "fn apply(\n    f: fn<'a>(&'a [u8]) -> &'a [u8],\n    text: Bytes,\n)\n    -> Bytes from text { f(text) }",
    );
}

#[test]
fn continuations_do_not_change_the_depth_of_the_next_statement() {
    formatted(
        "fn f()->Bool{\nlet ok=handle check()\nwith Handler;\nif !ok{return false;}\nwith grant(dir)as log<G>{\nok&&\nvalid()\n}\n}",
        "fn f() -> Bool {\n    let ok = handle check()\n        with Handler;\n    if !ok { return false; }\n    with grant(dir) as log<G> {\n        ok &&\n            valid()\n    }\n}",
    );
}

#[test]
fn preserves_escapes_literal_spellings_and_comments() {
    formatted(
        r#"fn f()->Unit{
discard b"\x0A  // }\""; //   λ {
discard b'\xFf';discard 0x00FFu32;
discard "café  //\n";discard 2.00e-01;
}"#,
        r#"fn f() -> Unit {
    discard b"\x0A  // }\""; //   λ {
    discard b'\xFf'; discard 0x00FFu32;
    discard "café  //\n"; discard 2.00e-01;
}"#,
    );
}

#[test]
fn keeps_expectations_on_their_own_lines_and_moves_in_place() {
    let input = "fn f()->Unit{  \r\n\t// lint-expect alunan/self_comparison because x  \r\n  discard x==x;\r\n\r\nconsume( move x );// lint-expect stays inline\n}\r\n";
    let expected = "fn f() -> Unit {\r\n    // lint-expect alunan/self_comparison because x  \r\n    discard x == x;\r\n\r\n    consume(move x); // lint-expect stays inline\n}\r\n";
    formatted(input, expected);
}

#[test]
fn syntax_does_not_depend_on_the_package_or_type_checker() {
    formatted(
        "pub mod child;mod api{\npub(in crate :: api)use crate :: child :: { x ,nested :: { y as z } };\npub struct T{pub(super)n:child :: Count}\nimpl T{pub(crate)fn n(&self)->Int{use foo :: *;missing :: value()}}\n}",
        "pub mod child; mod api {\n    pub(in crate::api) use crate::child::{x, nested::{y as z}};\n    pub struct T { pub(super) n: child::Count }\n    impl T { pub(crate) fn n(&self) -> Int { use foo::*; missing::value() } }\n}",
    );
    formatted(
        "use reviewed rust :: stats :: {n :: <2> as pair,flip :: < &mut [ u8 ] >};",
        "use reviewed rust::stats::{n::<2> as pair, flip::<&mut [u8]>};",
    );
    formatted(
        "import \"elsewhere.alu\";fn f()->Unit forbids Wait ,// keep\nSuspend{unknown();}",
        "import \"elsewhere.alu\"; fn f() -> Unit forbids Wait, // keep\n    Suspend { unknown(); }",
    );
}

#[test]
fn malformed_sources_report_the_original_path_line_and_column() {
    for (line, site) in [
        ("fn f() -> Unit { let n = ; }", "2:26"),
        ("fn f() -> Unit { b\"\\Q\" }", "2:18"),
        ("use foo::{a,,b};", "2:13"),
        ("pub(in bad) fn f() -> Unit {}", "2:8"),
        ("mod bad {", "2:1"),
        ("mod m { fn f() -> } Int {}", "2:19"),
        ("}", "2:1"),
        ("fn f() -> Int { a:: }", "2:21"),
    ] {
        let input = format!("use std::io::*; // λ\n{line}");
        let error = format(Path::new("bad.alu"), &input).unwrap_err();
        assert!(
            error.contains(&format!("bad.alu:{site}")),
            "{line}\n{error}"
        );
    }
}

#[test]
fn checked_in_programs_keep_every_token_and_line_on_a_second_pass() {
    for source in [
        include_str!("../../../examples/grep.alu"),
        include_str!("../../../examples/websocket/src/frames.alu"),
        include_str!("../../../tests/programs/if-let-option.alu"),
        include_str!("../../../tests/programs/borrow-pattern.alu"),
        include_str!("../../../tests/programs/fallible-cursor.alu"),
    ] {
        let path = Path::new("example.alu");
        let actual = format(path, source).unwrap();
        assert_eq!(format(path, &actual).unwrap(), actual);
        for (old, new) in source.lines().zip(actual.lines()) {
            assert_eq!(spellings(old), spellings(new), "{old}\n{new}");
        }
        assert_eq!(source.lines().count(), actual.lines().count());
    }
}

fn spellings(source: &str) -> Vec<&str> {
    lexer::tokens(source, &mut Vec::new())
        .into_iter()
        .map(|(a, _, b)| &source[a..b])
        .collect()
}

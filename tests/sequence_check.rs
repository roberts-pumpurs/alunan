use std::{fs, process::Command};

fn check(source: &str, error: Option<&str>) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sequence.alu");
    fs::write(&file, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .env("HOME", dir.path())
        .arg("check")
        .arg(file)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    match error {
        None => assert!(output.status.success(), "{stderr}\n{source}"),
        Some(reason) => {
            assert_eq!(output.status.code(), Some(2), "{stderr}\n{source}");
            assert!(
                stderr.contains(reason),
                "expected {reason}, got {stderr}\n{source}"
            );
        }
    }
}

const SOURCE: &str = r#"
use alloc::*;
struct Hit<T> implements Copy { line: usize, value: T }
fn add<X>(dst: &mut Sequence<Hit<usize>, X>, a: &mut Allocator<X>)
    -> Result<Unit, OutOfMemory> needs Alloc<X>, Free<X> {
    appendGrowing(dst, Hit { line: 1, value: 2 }, a)
}
fn collect<A>(a: &mut Allocator<A>) -> Result<usize, OutOfMemory> needs Alloc<A>, Free<A> {
    let mut hits: Sequence<Hit<usize>, A> = Sequence.empty();
    defer Sequence.free(move hits, a);
    add(&mut hits, a)?;
    let items = hits.items();
    if items.len() > 0 {
        let hit = items[0];
        appendGrowing(&mut hits, copy hit, a)?;
        return Ok(hit.value);
    }
    Ok(0)
}
fn main() -> Int { 0 }
"#;

#[test]
fn indexing_copies_the_specialized_record_before_growth() {
    check(SOURCE, None);
    check(
        &SOURCE.replace("items.len() > 0", "items.len() >= 0"),
        Some("cannot prove the record index"),
    );
    check(
        &SOURCE.replace("return Ok(hit.value);", "return Ok(items.len());"),
        Some("invalidate borrowed items"),
    );
    check(
        &SOURCE.replace("if items.len()", "add(&mut hits, a)?; if items.len()"),
        Some("invalidate borrowed items"),
    );
}

#[test]
fn sequence_element_type_and_allocator_are_independent() {
    check(
        &SOURCE
            .replace("Hit<usize>, X", "Hit<Bool>, X")
            .replace("value: 2", "value: true"),
        Some("expected Sequence<Hit<Bool>>, found Sequence<Hit<usize>>"),
    );
    check(
        &SOURCE.replace("copy hit", "b\"bytes\""),
        Some("expected Hit<usize>"),
    );
    check(
        &SOURCE.replace("Hit<usize>, A", "Hit<usize>, Unknown"),
        Some("declared allocator identity"),
    );
    let distinct = SOURCE.replace("collect<A>(", "collect<A, B>(other: &mut Allocator<B>, ");
    for arg in ["copy hit, a", "move hits, a"] {
        check(
            &distinct.replace(arg, &arg.replace(", a", ", other")),
            Some("allocator identity mismatch"),
        );
    }
    check(
        &SOURCE.replace("Alloc<X>, ", ""),
        Some("appendGrowing requires Alloc<X>"),
    );
    check(
        &SOURCE.replace(", Free<X>", ""),
        Some("appendGrowing requires Free<X>"),
    );
}

#[test]
fn growth_cannot_store_a_move_only_record_or_a_borrow() {
    check(
        &SOURCE.replace(" implements Copy", ""),
        Some("must implement Copy"),
    );
    let owner = r#"
use alloc::*;
struct Owner<A> { bytes: Buffer<A> }
fn main<A>(argv: &[Bytes], a: &mut Allocator<A>) -> Int needs Free<A> {
    let hits: Sequence<Owner<A>, A> = Sequence.empty();
    Sequence.free(move hits, a);
    0
}
"#;
    check(owner, Some("owned resources"));
    let borrowed = owner
        .replace(
            "Owner<A> { bytes: Buffer<A> }",
            "Owner implements Copy { bytes: Bytes }",
        )
        .replace("Owner<A>", "Owner");
    check(&borrowed, Some("borrowed views"));
}

#[test]
fn sequence_owners_reject_byte_and_string_operations() {
    for (operation, reason) in [
        ("hits.bytes()", "invalid Sequence method"),
        ("hits.asStr()", "invalid Sequence method"),
        (
            "appendWithinCapacity(&mut hits, b\"x\")",
            "use appendGrowing",
        ),
        (
            "Sequence.swap(&mut hits, &mut hits)",
            "invalid Sequence method",
        ),
        ("getByte(hits.items(), 0)", "expected Bytes"),
    ] {
        check(
            &SOURCE.replace("let items =", &format!("discard {operation}; let items =")),
            Some(reason),
        );
    }
}

#[test]
fn the_returned_owner_outlives_its_last_view() {
    let source = r#"
use alloc::*;
struct Match implements Copy { line: usize, start: usize, end: usize }
fn build<A>(a: &mut Allocator<A>) -> Result<Sequence<Match, A>, OutOfMemory> needs Alloc<A>, Free<A> {
    let mut hits: Sequence<Match, A> = Sequence.empty();
    errdefer Sequence.free(move hits, a);
    appendGrowing(&mut hits, Match { line: 1, start: 2, end: 3 }, a)?;
    Ok(move hits)
}
fn read<A>(a: &mut Allocator<A>) -> Result<usize, OutOfMemory> needs Alloc<A>, Free<A> {
    let hits = build(a)?;
    let items = hits.items();
    let n = items.len();
    Sequence.free(move hits, a);
    Ok(n)
}
fn main() -> Int { 0 }
"#;
    check(source, None);
    check(
        &source.replace("Ok(n)", "Ok(items.len())"),
        Some("invalidate borrowed items"),
    );
    check(
        &source.replace("errdefer Sequence.free(move hits, a);", ""),
        Some("without Sequence.free"),
    );
    check(
        &source.replace("Sequence.free", "Buffer.free"),
        Some("use Sequence.free"),
    );
}

//! Both helper spellings use the ordinary call and cleanup rules.
use crate::compiler::compile;

const SOURCE: &str = include_str!("../tests/programs/chained-cleanup.alu");

#[test]
fn chained_cleanup_requires_each_transfer_after_the_work_returns() {
    let release = "close(move right, alloc);";
    for (source, reason) in [
        (SOURCE.replacen(release, "", 1), "without Buffer.free"),
        (
            SOURCE.replacen(release, &format!("{release} {release}"), 1),
            "moved buffer",
        ),
        (
            SOURCE
                .replace(
                    "let outcome = work(&mut left, &mut right);",
                    "work(&mut left, &mut right)?;",
                )
                .replace("(move outcome)?;", ""),
            "without Buffer.free",
        ),
        (
            SOURCE.replace("Ok(finishPair(move pending, alloc, release))", "Ok(true)"),
            "without releasing or transferring field `left` in Pending",
        ),
        (
            SOURCE.replace("Ok(finishPair", "discard left.bytes(); Ok(finishPair"),
            "moved buffer",
        ),
        (
            SOURCE
                .replace(
                    "Unit needs Free<T> {",
                    "Result<Unit, WriteError> needs Free<T> {",
                )
                .replace(
                    "Buffer.free(move owner, alloc);",
                    "Buffer.free(move owner, alloc); Ok(())",
                ),
            "callback `release` does not match the parameter `close`",
        ),
    ] {
        let err = compile(&source).err().unwrap();
        assert!(err.message.contains(reason), "{err:?}");
    }
}

#[test]
fn chained_cleanup_excludes_escaping_effects_from_both_callbacks() {
    let scan = SOURCE.split_once("fn release").unwrap().0;
    for effect in ["Panic", "Raise<Broken>"] {
        let visit = scan
            .replace("fn scan", "fn visit")
            .replace("needs Stdout {", &format!("needs Stdout, {effect} {{"));
        for (name, body) in [
            (
                "visit",
                SOURCE.replace("alloc, scan, release", "alloc, visit, release"),
            ),
            (
                "release",
                SOURCE.replace("needs Free<T> {", &format!("needs Free<T>, {effect} {{")),
            ),
        ] {
            let source = format!("enum Broken {{ Bad }}\n{visit}{body}");
            let err = compile(&source).err().unwrap();
            assert_eq!(
                err.message,
                format!("callback `{name}` declares {effect}, which violates NoRaise")
            );
            assert_eq!(&source[err.span], name);
        }
    }
}

#[test]
fn chained_cleanup_cannot_release_while_the_callback_result_is_in_use() {
    let inspect = "fn inspect<A>(owner: Buffer<A>, alloc: &mut Allocator<A>,
        work: fn<'a>(&'a [u8]) -> &'a [u8]) -> Unit needs Free<A>, Stdout {
        let saved = work(owner.bytes());
        discard Stdout.line(saved);
        Buffer.free(move owner, alloc);
    }";
    compile(inspect).unwrap();
    let bad = inspect.replace("discard Stdout.line(saved);", "").replace(
        "move owner, alloc);",
        "move owner, alloc); discard Stdout.line(saved);",
    );
    let err = compile(&bad).err().unwrap();
    assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    assert_eq!(&bad[err.span.clone()], "Buffer.free(move owner, alloc)");
    for (label, expected) in [
        ("borrow starts here", "owner.bytes()"),
        ("this use still needs the bytes", "Stdout.line(saved)"),
    ] {
        let (site, _) = err.labels().iter().find(|(_, text)| text == label).unwrap();
        assert_eq!(&bad[site.clone()], expected);
    }
}

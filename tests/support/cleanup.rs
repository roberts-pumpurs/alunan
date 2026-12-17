// Count moves per binding. Scheduled cleanup runs at the exit. The
// explicit moves after the writes are reached only on success.
struct Plan {
    before: String,
    after: String,
    on_error: usize,
    on_success: usize,
    explicit: usize,
}

fn plans(name: &str) -> Vec<Plan> {
    let free = format!("Buffer.free(move {name}, alloc);");
    let pass = format!("release(move {name}, alloc);");
    let twice = format!("{pass} {pass}");
    let mut plans = Vec::new();
    for (before, on_error, on_success) in [
        (String::new(), 0, 0),
        (format!("defer {free}"), 1, 1),
        (format!("errdefer {free}"), 1, 0),
    ] {
        for (after, explicit) in [("", 0), (free.as_str(), 1), (&pass, 1), (&twice, 2)] {
            plans.push(Plan {
                before: before.clone(),
                after: after.to_owned(),
                on_error,
                on_success: on_success + explicit,
                explicit,
            });
        }
    }
    plans
}

pub struct Case {
    pub source: String,
    pub errors: Vec<&'static str>,
    pub runs: Vec<Run>,
}

pub fn cases() -> Vec<Case> {
    let mut cases = vec![];
    let second = plans("b");
    for a in plans("a") {
        for b in &second {
            let source = format!(
                r#"use alloc::*; use std::io::*; fn release<A>(data: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {{
    Buffer.free(move data, alloc);
}}
fn send<A>(alloc: &mut Allocator<A>) -> Result<Unit, OutOfMemory | WriteError> needs Alloc<A>, Free<A>, Stdout {{
    let mut a: Buffer<A> = Buffer.empty();
    let mut b: Buffer<A> = Buffer.empty();
    {}
    {}
    appendGrowing(&mut a, b"1", alloc)?;
    appendGrowing(&mut b, b"22", alloc)?;
    Stdout.line(a.bytes())?;
    Stdout.line(b.bytes())?;
    {}
    {}
    Ok(())
}}
fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int needs Alloc<A>, Free<A>, Stdout {{
    match send(alloc) {{
        Ok(_) => 0,
        Err(_: OutOfMemory) => 1,
        Err(_: WriteError) => 2,
    }}
}}"#,
                a.before, b.before, a.after, b.after
            );
            // Several paths can fail. Require a diagnostic for a violation
            // that actually occurs in this program.
            let mut errors = vec![];
            for owner in [&a, b] {
                if owner.on_error == 0 || owner.on_success == 0 {
                    errors.push("without Buffer.free");
                }
                if owner.on_success > 1 {
                    errors.push(if owner.on_success > owner.explicit {
                        "reserved by defer"
                    } else {
                        "moved buffer"
                    });
                }
            }
            // An explicit move of a precedes b. Otherwise a has the first
            // scheduled release, so it runs last.
            let success_order = if a.explicit == 0 { "21" } else { "12" };
            cases.push(Case {
                source,
                errors,
                runs: runs(success_order).into(),
            });
        }
    }
    cases
}

// A failed allocation creates no host block. Errors skip the explicit
// moves and run scheduled releases in reverse declaration order.
pub struct Run {
    pub fail_close: bool,
    pub fail_alloc: usize,
    pub fail_write: usize,
    pub requests: usize,
    pub writes: usize,
    pub status: u8,
    pub releases: &'static str,
    pub output: &'static str,
}

fn runs(success: &'static str) -> [Run; 5] {
    [
        (1, 0, 1, 0, 1, "", ""),
        (2, 0, 2, 0, 1, "1", ""),
        (0, 1, 2, 1, 2, "21", ""),
        (0, 2, 2, 2, 2, "21", "1\n"),
        (0, 0, 2, 2, 0, success, "1\n22\n"),
    ]
    .map(
        |(fail_alloc, fail_write, requests, writes, status, releases, output)| Run {
            fail_close: false,
            fail_alloc,
            fail_write,
            requests,
            writes,
            status,
            releases,
            output,
        },
    )
}

pub fn transfers() -> Vec<Case> {
    let source = include_str!("../programs/finish-split.alu");
    let mut cases = vec![];
    for reverse_pair in [false, true] {
        let pair = if reverse_pair {
            source.to_owned()
        } else {
            source.replace("(move right, move left)", "(move left, move right)")
        };
        for reverse_defer in [false, true] {
            let program = if reverse_defer {
                pair.replace(
                    "defer Buffer.free(move x, alloc);\n    defer Buffer.free(move y, alloc);",
                    "defer Buffer.free(move y, alloc);\n    defer Buffer.free(move x, alloc);",
                )
            } else {
                pair.clone()
            };
            // The first scheduled release runs last. On failure before
            // pack, the original bindings still own both allocations.
            let order = if reverse_pair == reverse_defer {
                "21"
            } else {
                "12"
            };
            let mut runs = vec![];
            for fail_close in [false, true] {
                let success = if fail_close { 2 } else { 0 };
                let failure = if fail_close { 3 } else { 1 };
                let (both, first, second) = if reverse_pair {
                    ("ready\n22\n1\n", "ready\n22\n", "ready\n1\n")
                } else {
                    ("ready\n1\n22\n", "ready\n1\n", "ready\n22\n")
                };
                for (fail_alloc, fail_write, requests, writes, status, releases, output) in [
                    (1, 0, 1, 0, failure, "", ""),
                    (2, 0, 2, 0, failure, "1", ""),
                    (0, 1, 2, 1, failure, "21", ""),
                    (0, 2, 2, 3, success, order, second),
                    (0, 3, 2, 3, success, order, first),
                    (0, 0, 2, 3, success, order, both),
                ] {
                    runs.push(Run {
                        fail_close,
                        fail_alloc,
                        fail_write,
                        requests,
                        writes,
                        status,
                        releases,
                        output,
                    });
                }
            }
            cases.push(Case {
                source: program,
                errors: vec![],
                runs,
            });
        }
    }
    cases
}

pub fn chained() -> [String; 2] {
    let source = include_str!("../programs/chained-cleanup.alu");
    let short = source
        .replace("ok: ok", "ok")
        .replace(
            "Buffer<A>) -> Result<Unit, WriteError> needs E)",
            "Buffer<A>,) -> Result<Unit, WriteError> needs E,)",
        )
        .replace(
            "work(&mut left, &mut right)",
            "work(&mut left, &mut right,)",
        );
    assert!(short.contains("right: move right, ok }"));
    [source.to_owned(), short]
}

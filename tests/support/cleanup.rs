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
    pub success_order: &'static str,
}

pub fn cases() -> Vec<Case> {
    let mut cases = vec![];
    let second = plans("b");
    for a in plans("a") {
        for b in &second {
            let source = format!(
                r#"fn release<A>(data: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {{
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
                success_order,
            });
        }
    }
    cases
}

// A failed allocation creates no host block. Errors skip the explicit
// moves and run scheduled releases in reverse declaration order.
pub struct Run {
    pub fail_alloc: usize,
    pub fail_write: usize,
    pub requests: usize,
    pub writes: usize,
    pub status: u8,
    pub releases: &'static str,
    pub output: &'static str,
}

pub fn runs(success: &'static str) -> [Run; 5] {
    [
        (1, 0, 1, 0, 1, "", ""),
        (2, 0, 2, 0, 1, "1", ""),
        (0, 1, 2, 1, 2, "21", ""),
        (0, 2, 2, 2, 2, "21", "1\n"),
        (0, 0, 2, 2, 0, success, "1\n22\n"),
    ]
    .map(
        |(fail_alloc, fail_write, requests, writes, status, releases, output)| Run {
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

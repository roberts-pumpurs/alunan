pub const OPEN: &str = include_str!("../programs/checked-open.alu");
pub const MISSING: &str = include_str!("../programs/checked-open-missing.alu");

pub fn changed() -> String {
    OPEN.replace(
        "struct Audit implements PathPolicy { const pattern: Bytes = b\"*/*.log\"",
        "struct Audit implements PathPolicy { const pattern: Bytes = b\"security/*.log\"",
    )
}

pub fn literal() -> String {
    OPEN.replace("let raw = argv[1];", "let raw = b\"api/hits.log\";")
        .replace(
            "    if !pathMatches<Logs>(raw) || !pathMatches<Audit>(raw) { return 1; }\n",
            "",
        )
}

pub struct Case {
    pub source: String,
    pub checks: usize,
    pub path: &'static str,
    pub fail: char,
    pub status: u8,
    pub trace: &'static str,
}

pub fn cases() -> Vec<Case> {
    let ok = |source: String, checks| Case {
        source,
        checks,
        path: "api/hits.log",
        fail: '-',
        status: 0,
        trace: "AaBb",
    };
    let choice = include_str!("../programs/path-choice.alu");
    vec![
        ok(choice.into(), 1),
        Case {
            path: "../hits.log",
            status: 2,
            trace: "",
            ..ok(choice.into(), 1)
        },
        Case {
            fail: 'B',
            status: 2,
            trace: "AaB",
            ..ok(choice.into(), 1)
        },
        ok(OPEN.into(), 1),
        ok(literal(), 0),
        ok(
            OPEN.replace("dir.openChecked(name)", "dir.openAppend(name)"),
            1,
        ),
        Case {
            fail: 'A',
            status: 2,
            trace: "A",
            ..ok(OPEN.into(), 1)
        },
        Case {
            fail: 'B',
            status: 3,
            trace: "AaB",
            ..ok(OPEN.into(), 1)
        },
        Case {
            fail: 'a',
            status: 4,
            trace: "Aa",
            ..ok(OPEN.into(), 1)
        },
        Case {
            fail: 'b',
            status: 4,
            ..ok(OPEN.into(), 1)
        },
        Case {
            path: "../hits.log",
            status: 1,
            trace: "",
            ..ok(OPEN.into(), 1)
        },
        Case {
            status: 1,
            trace: "",
            ..ok(changed(), 2)
        },
        Case {
            path: "security/hits.log",
            ..ok(changed(), 2)
        },
        Case {
            path: "../hits.log",
            status: 1,
            trace: "",
            ..ok(changed(), 1)
        },
        Case {
            trace: "AaAa",
            ..ok(MISSING.replace("visit(next, raw)", "visit(first, raw)"), 1)
        },
    ]
}

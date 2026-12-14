use salsa::{Database, DatabaseImpl, Setter};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

mod sessions;

fn main() -> std::io::Result<()> {
    sessions::run()
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Body {
    Contains,
    Prefix,
    ContainsWithDiagnostic,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Definition {
    body: Body,
    needs_diagnostics: bool,
    line: u32,
}

const ORIGINAL: Definition = Definition {
    body: Body::Contains,
    needs_diagnostics: false,
    line: 109,
};

#[salsa::input(singleton, persist)]
struct Matcher {
    #[returns(copy)]
    definition: Definition,
}

thread_local! {
    static RUNS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn record(query: &'static str) {
    RUNS.with_borrow_mut(|runs| runs.push(query));
}

#[salsa::tracked(returns(copy))]
fn signature(db: &dyn Database, matcher: Matcher) -> bool {
    record("signature");
    matcher.definition(db).needs_diagnostics
}

#[salsa::tracked(returns(copy))]
fn body(db: &dyn Database, matcher: Matcher) -> Body {
    record("body");
    matcher.definition(db).body
}

#[salsa::tracked(returns(copy), persist)]
fn check_matches(db: &dyn Database, matcher: Matcher) -> bool {
    record("matches");
    body(db, matcher) != Body::ContainsWithDiagnostic || signature(db, matcher)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Caller {
    Report,
    ValidPattern,
}

impl Caller {
    fn name(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::ValidPattern => "validPattern",
        }
    }
}

#[salsa::tracked(returns(copy), persist)]
fn check_caller(db: &dyn Database, matcher: Matcher, caller: Caller) -> bool {
    record(caller.name());
    // Neither report nor validPattern declares Diagnostics.
    !signature(db, matcher)
}

fn matches(body: Body, line: &[u8], pattern: &[u8]) -> bool {
    match body {
        Body::Contains => pattern.is_empty() || line.windows(pattern.len()).any(|w| w == pattern),
        Body::Prefix => line.starts_with(pattern),
        Body::ContainsWithDiagnostic => unreachable!("rejected before evaluation"),
    }
}

#[salsa::tracked(returns(copy), persist)]
fn constant(db: &dyn Database, matcher: Matcher) -> bool {
    record("constant");
    matches(body(db, matcher), b"bark", b"ark")
}

#[salsa::tracked(returns(copy), persist)]
fn valid_pattern(db: &dyn Database, matcher: Matcher) -> bool {
    record("predicate");
    let pattern: &[u8] = b"ark\n";
    !pattern.is_empty() && !matches(body(db, matcher), pattern, b"\n")
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Accepted { constant: bool, valid_pattern: bool },
    HiddenDiagnostic { line: u32 },
    MissingEffect(Vec<&'static str>),
}

fn build(db: &dyn Database, matcher: Matcher) -> Outcome {
    let checked = check_matches(db, matcher);
    let errors: Vec<_> = [Caller::Report, Caller::ValidPattern]
        .into_iter()
        .filter(|&caller| !check_caller(db, matcher, caller))
        .map(Caller::name)
        .collect();
    if !checked {
        return Outcome::HiddenDiagnostic {
            line: matcher.definition(db).line,
        };
    }
    if !errors.is_empty() {
        return Outcome::MissingEffect(errors);
    }
    Outcome::Accepted {
        constant: constant(db, matcher),
        valid_pattern: valid_pattern(db, matcher),
    }
}

#[cfg(test)]
fn compare(db: &DatabaseImpl, matcher: Matcher, expected: Outcome, runs: &[&str]) {
    RUNS.with_borrow_mut(Vec::clear);
    let result = build(db, matcher);
    let mut executed = RUNS.take();
    executed.sort_unstable();
    println!("{result:?} {executed:?}");
    let fresh = DatabaseImpl::new();
    assert_eq!(
        result,
        build(&fresh, Matcher::new(&fresh, matcher.definition(db)))
    );
    assert_eq!(result, expected);
    assert_eq!(executed, runs);
}

#[cfg(test)]
const ALL: &[&str] = &[
    "body",
    "constant",
    "matches",
    "predicate",
    "report",
    "signature",
    "validPattern",
];
#[cfg(test)]
const LOCATION_EDIT: &[&str] = &["body", "signature"];
#[cfg(test)]
const BASELINE: Outcome = Outcome::Accepted {
    constant: true,
    valid_pattern: false,
};

#[test]
fn unchanged_signature_stops_caller_checks_but_both_values_change() {
    let mut db = DatabaseImpl::new();
    let matcher = Matcher::new(&db, ORIGINAL);
    compare(&db, matcher, BASELINE, ALL);
    compare(&db, matcher, BASELINE, &[]);

    let moved = Definition {
        line: 110,
        ..ORIGINAL
    };
    matcher.set_definition(&mut db).to(moved);
    compare(&db, matcher, BASELINE, LOCATION_EDIT);

    matcher.set_definition(&mut db).to(Definition {
        body: Body::Prefix,
        ..moved
    });
    let prefix = Outcome::Accepted {
        constant: false,
        valid_pattern: true,
    };
    let rerun = &["body", "constant", "matches", "predicate", "signature"];
    compare(&db, matcher, prefix, rerun);
}

#[test]
fn rejected_edits_block_evaluation_and_use_current_locations() {
    let mut db = DatabaseImpl::new();
    let matcher = Matcher::new(&db, ORIGINAL);
    compare(&db, matcher, BASELINE, ALL);

    let hidden = Definition {
        body: Body::ContainsWithDiagnostic,
        ..ORIGINAL
    };
    matcher.set_definition(&mut db).to(hidden);
    let error = Outcome::HiddenDiagnostic { line: 109 };
    compare(&db, matcher, error, &["body", "matches", "signature"]);

    let moved = Definition {
        line: 110,
        ..hidden
    };
    matcher.set_definition(&mut db).to(moved);
    let error = Outcome::HiddenDiagnostic { line: 110 };
    compare(&db, matcher, error, LOCATION_EDIT);

    matcher.set_definition(&mut db).to(Definition {
        needs_diagnostics: true,
        ..moved
    });
    let errors = Outcome::MissingEffect(vec!["report", "validPattern"]);
    let rerun = &["body", "matches", "report", "signature", "validPattern"];
    compare(&db, matcher, errors, rerun);

    matcher.set_definition(&mut db).to(ORIGINAL);
    compare(&db, matcher, BASELINE, ALL);
}

//! Hand-built facts for small Alunan programs. Each point names one event.
use polonius_engine::{Algorithm, AllFacts, Atom, FactTypes, Output};

macro_rules! atom {
    ($name:ident) => {
        #[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        struct $name(usize);
        impl From<usize> for $name {
            fn from(n: usize) -> Self {
                Self(n)
            }
        }
        impl From<$name> for usize {
            fn from(id: $name) -> usize {
                id.0
            }
        }
        impl Atom for $name {
            fn index(self) -> usize {
                self.0
            }
        }
    };
}

atom!(Point);
atom!(Loan);
atom!(Origin);
atom!(Var);
atom!(Path);

#[derive(Clone, Copy, Debug)]
struct Ids;
impl FactTypes for Ids {
    type Point = Point;
    type Loan = Loan;
    type Origin = Origin;
    type Variable = Var;
    type Path = Path;
}

type Facts = AllFacts<Ids>;
const LINE: Var = Var(0);
const VIEW: Origin = Origin(0);
const LEFT: Loan = Loan(0);
const RIGHT: Loan = Loan(1);

fn check(facts: &Facts, conflict: Option<(Point, Loan)>, moved: Option<(Point, Path)>) {
    for algorithm in [Algorithm::Naive, Algorithm::DatafrogOpt, Algorithm::Hybrid] {
        let out = Output::compute(facts, algorithm, false);
        assert!(out.subset_errors.is_empty(), "{algorithm:?}");
        let errors = out
            .errors
            .into_iter()
            .flat_map(|(p, loans)| loans.into_iter().map(move |l| (p, l)));
        assert!(
            errors.eq(conflict),
            "{algorithm:?}: expected conflict {conflict:?}"
        );
        let moves = out
            .move_errors
            .into_iter()
            .flat_map(|(p, paths)| paths.into_iter().map(move |v| (p, v)));
        assert!(
            moves.eq(moved),
            "{algorithm:?}: expected move error {moved:?}"
        );
    }
}

fn borrow() -> Facts {
    Facts {
        cfg_edge: vec![(Point(0), Point(1)), (Point(1), Point(2))],
        loan_issued_at: vec![(VIEW, LEFT, Point(0))],
        var_defined_at: vec![(LINE, Point(0))],
        use_of_var_derefs_origin: vec![(LINE, VIEW)],
        var_used_at: vec![(LINE, Point(2))],
        ..Facts::default()
    }
}

#[test]
fn clear_before_or_after_last_use() {
    let mut facts = borrow();
    facts.loan_invalidated_at.push((Point(1), LEFT));
    check(&facts, Some((Point(1), LEFT)), None);
    facts.var_used_at = vec![(LINE, Point(1))];
    facts.loan_invalidated_at = vec![(Point(2), LEFT)];
    check(&facts, None, None);
    // A loop back to the read makes the old reference live at the clear.
    facts.cfg_edge.push((Point(2), Point(1)));
    check(&facts, Some((Point(2), LEFT)), None);
    // Recreate the reference before reading on the next iteration.
    *facts.cfg_edge.last_mut().unwrap() = (Point(2), Point(0));
    check(&facts, None, None);
}

#[test]
fn a_derived_slice_keeps_the_loan_live() {
    let mut facts = borrow();
    let slice = Var(1);
    let derived = Origin(1);
    facts.cfg_edge.push((Point(2), Point(3)));
    facts.var_used_at = vec![(LINE, Point(1)), (slice, Point(3))];
    facts.var_defined_at.push((slice, Point(1)));
    facts.use_of_var_derefs_origin.push((slice, derived));
    facts.subset_base.push((VIEW, derived, Point(1)));
    facts.loan_invalidated_at.push((Point(2), LEFT));
    check(&facts, Some((Point(2), LEFT)), None);
    // Negative control: omitting the dependency hides the conflict.
    facts.subset_base.clear();
    check(&facts, None, None);
}

#[test]
fn a_repeated_condition_and_an_independent_condition_have_the_same_edges() {
    let (choose, left, right, retest, clear, report) =
        (Point(0), Point(1), Point(2), Point(3), Point(4), Point(5));
    let mut facts = Facts {
        cfg_edge: vec![
            (choose, left),
            (choose, right),
            (left, retest),
            (right, retest),
            (retest, clear),
            (retest, report),
            (clear, report),
        ],
        var_defined_at: vec![(LINE, left), (LINE, right)],
        loan_issued_at: vec![(VIEW, LEFT, left), (VIEW, RIGHT, right)],
        use_of_var_derefs_origin: vec![(LINE, VIEW)],
        var_used_at: vec![(LINE, report)],
        loan_invalidated_at: vec![(clear, RIGHT)],
        ..Facts::default()
    };
    check(&facts, Some((clear, RIGHT)), None);

    // Keep the paths separate. This rewrite is valid only for the same choice.
    facts.cfg_edge = vec![
        (choose, left),
        (choose, right),
        (left, clear),
        (right, report),
        (clear, report),
    ];
    check(&facts, None, None);
    facts.loan_invalidated_at = vec![(clear, LEFT)];
    check(&facts, Some((clear, LEFT)), None);
}

#[test]
fn a_byte_write_and_reallocation_invalidate_different_views() {
    let write = Point(1);
    for (view, target, conflict) in [
        (0..4, 4..8, None),
        (0..4, 3..8, Some((write, LEFT))),
        (2..2, 0..8, None),
    ] {
        let mut facts = borrow();
        // The compiler must supply this decision, even for constant endpoints.
        if view.start.max(target.start) < view.end.min(target.end) {
            facts.loan_invalidated_at.push((write, LEFT));
        }
        check(&facts, conflict, None);
        // Reallocating the backing storage also invalidates the empty view.
        facts.loan_invalidated_at = vec![(write, LEFT)];
        check(&facts, Some((write, LEFT)), None);
    }
}

#[test]
fn use_after_move_differs_from_an_owner_left_on_an_error_exit() {
    let (acquire, call, free, fail, done) = (Point(0), Point(1), Point(2), Point(3), Point(4));
    let pending = Path(0);
    let mut facts = Facts {
        cfg_edge: vec![(acquire, call), (call, free), (call, fail), (free, done)],
        path_is_var: vec![(pending, Var(0))],
        path_assigned_at_base: vec![(pending, acquire)],
        path_accessed_at_base: vec![(pending, free)],
        path_moved_at_base: vec![(pending, free)],
        ..Facts::default()
    };
    // Alunan rejects the missing release on the fail edge.
    check(&facts, None, None);
    facts.path_accessed_at_base.push((pending, done));
    check(&facts, None, Some((done, pending)));
}

#[test]
#[ignore = "timing experiment, run in release mode"]
fn time_one_live_view() {
    use std::{hint::black_box, time::Instant};

    for edges in [16, 128, 1024] {
        let mut facts = borrow();
        facts.cfg_edge = (0..edges).map(|p| (Point(p), Point(p + 1))).collect();
        facts.var_used_at = vec![(LINE, Point(edges - 1))];
        for (access, conflict) in [(edges, false), (edges - 2, true)] {
            facts.loan_invalidated_at = vec![(Point(access), LEFT)];
            for algorithm in [Algorithm::DatafrogOpt, Algorithm::Hybrid] {
                let run = || Output::compute(black_box(&facts), algorithm, false);
                let warm = run();
                assert_eq!(warm.errors.contains_key(&Point(access)), conflict);
                let mut samples = [0; 31];
                for sample in &mut samples {
                    let start = Instant::now();
                    let out = run();
                    *sample = start.elapsed().as_nanos();
                    black_box(out);
                }
                samples.sort_unstable();
                println!(
                    "{edges} edges, conflict={conflict}, {algorithm:?}: {:.1} µs",
                    samples[15] as f64 / 1000.0
                );
            }
        }
    }
}

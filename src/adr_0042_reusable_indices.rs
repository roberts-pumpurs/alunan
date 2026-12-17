//! An index carries no runtime metadata. The graph records each condition
//! relative to the same scalar or byte length, including the requested offset.
use crate::data::{Binary, LocalId};

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Limit<T> {
    Call(usize, Vec<Limit<T>>),
    Literal(usize),
    Slot(T),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Conditions<T> {
    pub clauses: Vec<Vec<(Binary, Limit<T>)>>,
}

impl<T> Conditions<T> {
    pub fn single(&self) -> Option<&(Binary, Limit<T>)> {
        let [clause] = self.clauses.as_slice() else {
            return None;
        };
        let [test] = clause.as_slice() else {
            return None;
        };
        Some(test)
    }
}

impl<T> Limit<T> {
    pub fn for_each_slot(&mut self, f: &mut impl FnMut(&mut T)) {
        match self {
            Self::Slot(id) => f(id),
            Self::Literal(_) => (),
            Self::Call(_, args) => {
                for arg in args {
                    arg.for_each_slot(f);
                }
            }
        }
    }
}

impl Limit<usize> {
    fn substitute<T>(&self, argument: &impl Fn(usize) -> Limit<T>) -> Limit<T> {
        match self {
            Self::Literal(n) => Limit::Literal(*n),
            Self::Slot(i) => argument(*i),
            Self::Call(id, args) => {
                Limit::Call(*id, args.iter().map(|a| a.substitute(argument)).collect())
            }
        }
    }
}

impl Conditions<usize> {
    pub fn substitute<T>(&self, argument: impl Fn(usize) -> Limit<T>) -> Conditions<T> {
        Conditions {
            clauses: self
                .clauses
                .iter()
                .map(|clause| {
                    clause
                        .iter()
                        .map(|(op, limit)| (*op, limit.substitute(&argument)))
                        .collect()
                })
                .collect(),
        }
    }

    pub fn bind(&self, values: &[LocalId]) -> Conditions<LocalId> {
        self.substitute(|i| Limit::Slot(values[i]))
    }
}

pub fn reverse(op: Binary) -> Binary {
    match op {
        Binary::Eq | Binary::Ne => op,
        Binary::Lt => Binary::Gt,
        Binary::Le => Binary::Ge,
        Binary::Gt => Binary::Lt,
        Binary::Ge => Binary::Le,
        Binary::Add | Binary::Sub | Binary::Mul | Binary::Div | Binary::Rem => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    const PAIR: &str = include_str!("../tests/programs/reusable-indices.alu");
    const REFILL: &str = include_str!("../tests/programs/refill-index.alu");

    fn reject(source: &str, site: &str) {
        let error = compile(source).err().unwrap();
        assert!(error.message.contains("cannot prove"), "{error:?}");
        assert_eq!(&source[error.span], site);
    }

    #[test]
    fn reusable_indices_require_a_proof_for_each_slice() {
        let unrelated = PAIR.replace("{ b: Bytes | left.len() <= b.len() }", "Bytes");
        reject(&unrelated, "i");
        reject(&PAIR.replace("b\"ayz\"", "b\"a\""), "b\"a\"");
        reject(&PAIR.replace("Ok(raw)", "Ok(0)"), "Ok(0)");
        compile(&unrelated.replace(
            "let i = checkIndex",
            "if right.len() < left.len() { return Err(BoundsError); } let i = checkIndex",
        ))
        .unwrap();
        compile(&PAIR.replace(
            "CheckedIndex(raw, limit)",
            "{ j: usize | j == raw && j < limit }",
        ))
        .unwrap();
    }

    #[test]
    fn reusable_indices_require_evidence_about_the_new_count_after_a_refill() {
        reject(REFILL, "line[i]");
        let guard = |condition: &str| {
            REFILL.replace(
                "Ok(line[i])",
                &format!("if {condition} {{ return Ok(line[i]); }} Err(BoundsError)"),
            )
        };
        for positive in ["next == 8", "i < next", "next > 5", "next == n"] {
            compile(&guard(positive)).unwrap();
        }
        for insufficient in ["next == 3", "next == 5", "next <= n", "n == 8"] {
            reject(&guard(insufficient), "line[i]");
        }
        let borrowed = REFILL
            .replace("let next =", "let previous = &chunk[0..n]; let next =")
            .replace("Ok(line[i])", "Ok(previous[i])");
        let err = compile(&borrowed).err().unwrap();
        assert!(err.message.contains("borrow"), "{err:?}");
    }

    #[test]
    fn reusable_indices_keep_array_capacity_separate_from_view_length() {
        let source = "type Slot = { i: usize | i < 8192 };
            fn read(i: Slot) -> u8 { let a = [0u8; 8192]; a[i] }
            fn last() -> u8 { read(8191) }";
        compile(source).unwrap();
        reject(&source.replace("8191", "8192"), "8192");
        reject(&source.replace("0u8; 8192", "0u8; 8191"), "a[i]");
        let mut bad = PAIR.replace("let i = checkIndex", "let mut i = checkIndex");
        bad = bad.replace("Ok(byteAt", "i += 1; Ok(byteAt");
        reject(&bad, "i");
    }

    #[test]
    fn reusable_indices_check_every_alias_argument_and_comparison() {
        for (old, new, diagnostic) in [
            (
                "CheckedIndex(raw, limit)",
                "CheckedIndex(raw)",
                "2 value arguments",
            ),
            (
                "limit: usize) =",
                "raw: usize) =",
                "unique usize parameters",
            ),
            ("i == raw", "i == missing", "unknown alias parameter"),
            ("i == raw", "raw == limit", "binder"),
        ] {
            let bad = PAIR.replacen(old, new, 1);
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains(diagnostic), "{error:?}");
        }
    }
}

#[cfg(test)]
mod disjunction {
    use crate::compiler::compile;

    #[test]
    fn pure_bounds_require_one_alternative_and_every_separate_clause() {
        let minimum = include_str!("../tests/programs/minimum.alu");
        compile(minimum).unwrap();
        let zero = include_str!("../tests/programs/false-minimum.alu");
        compile(&zero.replace(" && (m == a || m == b)", "")).unwrap();
        for bad in [
            zero.to_owned(),
            minimum.replace("a <= b", "a >= b"),
            minimum.replace("{ a } else", "{ 0 } else"),
        ] {
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains("required count bound"), "{error:?}");
            assert!(matches!(&bad[error.span], "0" | "a" | "b"));
        }
    }

    #[test]
    fn pure_bounds_check_alternatives_after_alias_substitution() {
        let source = "type Choice(a: usize, b: usize) = { n: usize | (n == a || b == n) };
          fn index(i: Choice(0, 2)) -> u8 { b\"abc\"[i] }
          fn pick() -> u8 { index(2) }";
        compile(source).unwrap();
        for bad in [
            source.replace("index(2)", "index(1)"),
            source.replace("Choice(0, 2)", "Choice(3, 2)"),
        ] {
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains("cannot prove"), "{error:?}");
        }
    }
}

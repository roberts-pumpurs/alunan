//! An index carries no runtime metadata. The graph records each condition
//! relative to the same scalar or byte length, including the requested offset.
use crate::data::{Binary, LocalId};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Limit<T> {
    Literal(usize),
    Slot(T),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Conditions<T> {
    pub terms: Vec<(Binary, Limit<T>)>,
}

impl Conditions<usize> {
    pub fn substitute<T>(&self, argument: impl Fn(usize) -> Limit<T>) -> Conditions<T> {
        Conditions {
            terms: self
                .terms
                .iter()
                .map(|&(op, limit)| {
                    (
                        op,
                        match limit {
                            Limit::Literal(n) => Limit::Literal(n),
                            Limit::Slot(i) => argument(i),
                        },
                    )
                })
                .collect(),
        }
    }

    pub fn bind(&self, values: &[LocalId]) -> Conditions<LocalId> {
        self.substitute(|i| Limit::Slot(values[i]))
    }
}

pub fn symbol(op: Binary) -> &'static str {
    match op {
        Binary::Eq => "==",
        Binary::Ne => "!=",
        Binary::Lt => "<",
        Binary::Le => "<=",
        Binary::Gt => ">",
        Binary::Ge => ">=",
        Binary::Add | Binary::Sub => unreachable!(),
    }
}

pub fn reverse(op: Binary) -> Binary {
    match op {
        Binary::Eq | Binary::Ne => op,
        Binary::Lt => Binary::Gt,
        Binary::Le => Binary::Ge,
        Binary::Gt => Binary::Lt,
        Binary::Ge => Binary::Le,
        Binary::Add | Binary::Sub => unreachable!(),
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

use crate::data::{Binary, Op};

pub fn requirement(op: &Op) -> Option<&'static str> {
    match op {
        Op::CheckRead(..) => Some("cannot prove the read count fits the destination"),
        Op::Slice(..) => Some("cannot prove the slice range is ordered and within the array"),
        Op::Index(..) | Op::Store(..) => {
            Some("cannot prove the byte index is below the slice length")
        }
        Op::Binary(Binary::Add, ..) => Some("cannot prove the sum fits usize"),
        Op::Binary(Binary::Sub, ..) => Some("cannot prove the subtraction stays nonnegative"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn arithmetic_uses_the_target_word_limit() {
        compile("fn two() -> usize { 1 + 1 }").unwrap();
        let max = usize::MAX;
        compile(&format!("fn fits() -> usize {{ {} + 1 }}", max - 1)).unwrap();
        assert!(compile(&format!("fn overflows() -> usize {{ {max} + 1 }}")).is_err());
    }
}

use super::*;
use crate::syntax::RangeEnd;
use crate::{adr_0069_compilation_targets as targets, aliases::Aliases};
use std::collections::BTreeMap;

pub(super) struct Domain {
    ty: Ty,
    min: i128,
    max: i128,
}

struct Interval<'a> {
    high: i128,
    span: &'a Span,
    end: Option<&'a RangeEnd>,
}

impl Domain {
    pub(super) fn of(ty: Ty) -> Option<Self> {
        let (min, max) = if let Some(sign) = ty.sign_bit() {
            (-(sign as i128), sign as i128 - 1)
        } else {
            (0, (1i128 << ty.unsigned_bits()?) - 1)
        };
        Some(Self { ty, min, max })
    }

    fn endpoint(&self, expr: &Expr, aliases: &Aliases) -> Result<i128> {
        let (ty, input) = literal(expr, Some(self.ty)).map_err(|mut error| {
            if matches!(self.ty, Ty::Int | Ty::Usize) {
                error.message = format!(
                    "literal does not fit {} on {}, expected {}..={}",
                    self.ty.name(aliases),
                    targets::current().name,
                    self.min,
                    self.max
                );
            }
            error
        })?;
        if ty != self.ty {
            return Err(Error::new(
                expr.span.clone(),
                format!(
                    "expected {} pattern, found {}",
                    self.ty.name(aliases),
                    ty.name(aliases)
                ),
            ));
        }
        let Input::Scalar(n) = input else {
            unreachable!()
        };
        Ok(ty.signed_value(n).map_or(n as i128, i128::from))
    }

    fn test(&self, low: i128, high: i128) -> Test {
        // Convert mathematical values back to the target's bit patterns.
        let bits = |n: i128| (n & (self.max - self.min)) as usize;
        if low == high {
            Test::Compare(Binary::Eq, bits(low))
        } else if low == self.min {
            Test::Compare(Binary::Le, bits(high))
        } else if high == self.max {
            Test::Compare(Binary::Ge, bits(low))
        } else {
            Test::Range(bits(low), bits(high))
        }
    }

    pub(super) fn coverage(
        &self,
        arms: &[Arm],
        aliases: &Aliases,
        span: &Span,
        notes: &mut Vec<(Span, i128)>,
    ) -> Result<Vec<Test>> {
        let mut intervals = BTreeMap::<i128, Interval>::new();
        let mut tests = Vec::with_capacity(arms.len());
        let mut wildcard = None;
        for arm in arms {
            if let Some(first) = wildcard {
                return Err(Error::new(arm.span.clone(), "unreachable arm after `_`")
                    .related(first, "wildcard covers every remaining value"));
            }
            if matches!(
                (&arm.pattern, arm.variant.as_deref()),
                (Pattern::Empty, Some("_"))
            ) {
                wildcard = Some(arm.span.clone());
                tests.push(Test::Wildcard);
                continue;
            }
            let Pattern::Integer(pattern) = &arm.pattern else {
                return Err(Error::new(
                    arm.span.clone(),
                    "expected an integer literal, range or `_`, use an `if` comparison for a name in scope",
                ));
            };
            let (start, end) = pattern.as_ref();
            let low = self.endpoint(start, aliases)?;
            let high = if let Some(range) = end {
                let n = self.endpoint(&range.end, aliases)?;
                if n < low || n == low && !range.inclusive {
                    return Err(Error::new(
                        arm.span.clone(),
                        if n < low {
                            "reversed integer range"
                        } else {
                            "empty integer range"
                        },
                    ));
                }
                n - i128::from(!range.inclusive)
            } else {
                low
            };
            // Disjoint intervals end in the same order as they start.
            let overlaps = intervals
                .range(..=high)
                .rev()
                .take_while(|(_, prior)| prior.high >= low)
                .map(|(&start, prior)| (start.max(low), prior.high.min(high), prior.span))
                .collect::<Vec<_>>();
            if !overlaps.is_empty() {
                let covered: i128 = overlaps.iter().map(|(a, b, _)| b - a + 1).sum();
                let reason = if covered == high - low + 1 {
                    "unreachable"
                } else {
                    "overlapping"
                };
                let repeated = overlaps
                    .iter()
                    .rev()
                    .map(|&(a, b, _)| interval(a, b))
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut error = Error::new(
                    arm.span.clone(),
                    format!("{reason} integer pattern, repeats {repeated}"),
                );
                for (_, _, site) in overlaps {
                    error = error.related(site.clone(), "already matched here");
                }
                return Err(error);
            }
            intervals.insert(
                low,
                Interval {
                    high,
                    span: &arm.span,
                    end: end.as_ref(),
                },
            );
            tests.push(self.test(low, high));
        }

        let mut next = self.min;
        let mut previous: Option<&RangeEnd> = None;
        let mut complete = true;
        for (low, range) in intervals {
            if next < low {
                complete = false;
                if wildcard.is_none() {
                    let site = previous.map_or(range.span, |r| &r.end.span);
                    return Err(self.missing(next, low - 1, site, aliases));
                }
                if next + 1 == low
                    && range.end.is_some()
                    && let Some(left) = previous
                    && !left.inclusive
                {
                    notes.push((left.end.span.clone(), next));
                }
            }
            next = range.high + 1;
            previous = range.end;
        }
        if next <= self.max {
            if wildcard.is_none() {
                let site = previous.map_or(span, |r| &r.end.span);
                return Err(self.missing(next, self.max, site, aliases));
            }
        } else if complete && let Some(site) = wildcard {
            return Err(Error::new(
                site,
                "unreachable `_`, integer patterns cover every value",
            ));
        }
        Ok(tests)
    }

    fn missing(&self, low: i128, high: i128, span: &Span, aliases: &Aliases) -> Error {
        Error::new(
            span.clone(),
            format!(
                "missing {} value {low}, gap {} on {}",
                self.ty.name(aliases),
                interval(low, high),
                targets::current().name
            ),
        )
    }
}

fn interval(low: i128, high: i128) -> String {
    if low == high {
        low.to_string()
    } else {
        format!("{low}..={high}")
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn coverage_points_to_both_patterns_and_to_the_first_missing_endpoint() {
        let overlap = "fn f(c: u8) -> Bool { match c { 9u8..20u8 => true, 0u8..=10u8 => false, _ => false } }";
        let error = compile(overlap).err().unwrap();
        assert_eq!(&overlap[error.span.clone()], "0u8..=10u8");
        assert_eq!(&overlap[error.labels()[0].0.clone()], "9u8..20u8");
        let covered =
            "fn f(n: usize) -> usize { match n { 0..4 => 0, 4..8 => 1, 2..6 => 2, _ => 3 } }";
        let error = compile(covered).err().unwrap();
        assert!(error.message.contains("unreachable"), "{error:?}");
        assert_eq!(error.labels().len(), 2);
        let gap = "fn f(c: u8) -> Bool { match c { 128u8..=255u8 => true, 0u8..127u8 => false } }";
        let error = compile(gap).err().unwrap();
        assert_eq!(&gap[error.span], "127u8");
        assert!(error.message.contains("missing u8 value 127"));
    }

    #[test]
    fn only_outer_patterns_accept_integer_literals_and_closed_or_half_open_ranges() {
        for pattern in [
            "..4",
            "4..",
            "4...7",
            "4.. =7",
            "1 + 2",
            "comptime n()",
            "n()",
            "(1, 2)",
        ] {
            let code =
                format!("fn f(n: usize) -> usize {{ match n {{ {pattern} => 0, _ => 1 }} }}");
            assert!(crate::syntax::parse(&code).is_err(), "{code}");
        }
        for code in [
            "fn f(n: usize) -> usize { match &n { _ => 1 } }",
            "fn f(n: usize) -> usize { match checkedAdd(n,1) { Ok(0) => 1, Err(_) => 0 } }",
            "fn f(data: Bytes) -> Bytes from data { &data[0..=0] }",
            "enum Flag { On, Off } fn f(flag: Flag) -> usize { match flag { 0 => 1, _ => 0 } }",
            "fn f() -> usize { match 0 { 0u32 => 1, _ => 0 } }",
            "fn f() -> usize { match -1 { -1i64 => 1, _ => 0 } }",
        ] {
            assert!(compile(code).is_err(), "{code}");
        }
        compile("fn f(n: usize) -> usize { match checkedAdd(n,1) { Ok(x) => match x { 4..=4 => 1, _ => 0 }, Err(_) => 0 } }").unwrap();
    }

    #[test]
    fn only_continuing_paths_and_current_values_prove_operations() {
        for body in [
            "match n { 0..32 => shiftLeft(1u32, n), _ => 0u32 }",
            "discard match n { 0..32 => (), _ => { return 0u32; } }; shiftLeft(1u32, n)",
            "match n { 32..=18446744073709551615 => 0u32, 0..32 => shiftLeft(1u32, n) }",
        ] {
            compile(&format!("fn mask(n: usize) -> u32 {{ {body} }}")).unwrap();
        }
        for body in [
            "match n { 0..=32 => shiftLeft(1u32, n), _ => 0u32 }",
            "discard match n { 0..32 => (), _ => () }; shiftLeft(1u32, n)",
            "let mut k = n; match k { 0..32 => { k = 32; shiftLeft(1u32, k) }, _ => 0u32 }",
        ] {
            let error = compile(&format!("fn mask(n: usize) -> u32 {{ {body} }}"))
                .err()
                .unwrap();
            assert!(
                error.message.contains("cannot prove the shift"),
                "{error:?}"
            );
        }
        let split = "fn f(n: usize) -> usize { match n { 8..16 => 0, _ => { if n >= 8 { return n - 16; } 7 - n } } }";
        compile(split).unwrap();
        for body in ["n - 16", "7 - n"] {
            let error = compile(&split.replace("if n >= 8 { return n - 16; } 7 - n", body))
                .err()
                .unwrap();
            assert!(error.message.contains("subtraction"), "{error:?}");
        }
    }
}

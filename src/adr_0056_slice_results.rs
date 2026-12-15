use crate::{
    adr_0042_reusable_indices::Conditions,
    aliases::{Aliases, limits::Parameter},
    data::Ty,
    diagnostic::{Error, Result},
    syntax::TypeName,
};

// Each field promises only its declared length facts. Both fields share
// one lifetime. The signature deliberately omits their offsets.
#[derive(Clone)]
pub struct Contract(pub [Option<Parameter>; 2]);

impl Contract {
    pub fn bounds(&self) -> [Option<&Conditions<usize>>; 2] {
        self.0
            .each_ref()
            .map(|part| part.as_ref().map(|p| &p.bound))
    }
}

pub fn resolve(
    aliases: &Aliases,
    ty: &TypeName,
    params: &[(String, Ty)],
) -> Result<Option<Contract>> {
    if ty.name != "(,)" || !ty.args[0].name.starts_with("&mut [") {
        return Ok(None);
    }
    let field = |i: usize, name: &str| {
        let t = &ty.args[i];
        if t.name != "&mut [u8]" {
            return Err(Error::new(t.span.clone(), "expected a mutable byte slice"));
        }
        aliases.parameter_bound(t, name, params)
    };
    Ok(Some(Contract([field(0, "first")?, field(1, "second")?])))
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    const SPLIT: &str = include_str!("../tests/programs/split-result.alu");
    const PROMISE: &str = "{ left: &mut [u8] | left.len() == mid }";

    fn reject(source: &str, reason: &str) {
        let error = compile(source)
            .err()
            .unwrap_or_else(|| panic!("accepted {source}"));
        assert!(error.message.contains(reason), "{source}: {error:?}");
    }

    fn output(source: &str) -> Vec<u8> {
        let program = compile(source).unwrap();
        let mut bytes = vec![];
        assert_eq!(
            program.command(
                &[b"test"],
                &mut io::empty(),
                &mut bytes,
                &mut vec![],
                &mut System
            ),
            Some(0)
        );
        bytes
    }

    #[test]
    fn slice_results_require_length_evidence_but_do_not_promise_the_order() {
        let plain = SPLIT.replace(PROMISE, "&mut [u8]");
        reject(&plain, "cannot prove the byte index");
        let guarded = plain.replace("left[1] = b'!';", "if left.len() > 1 { left[1] = b'!'; }");
        assert_eq!(output(&guarded), b"ab\ncdef\nRdef\n<LBRdef>\n");
        assert_eq!(
            output(&SPLIT.replace(") {\n    let n", ") from buffer {\n    let n")),
            output(&guarded)
        );
        let rotate = |src: &str| {
            src.replace(
                "buffer[0..mid], &mut buffer[mid..n]",
                "buffer[n-mid..n], &mut buffer[0..n-mid]",
            )
        };
        for source in [rotate(SPLIT), rotate(&guarded)] {
            assert_eq!(output(&source), b"ef\nabcd\nRbcd\n<RBcdL!>\n");
        }
        reject(
            &SPLIT.replace("left.len() == mid", "left.len() < mid"),
            "count bound",
        );
        reject(&SPLIT.replace("1..7], 2", "1..7], 7"), "count bound");
    }

    #[test]
    fn slice_results_keep_the_entire_argument_until_the_last_derived_use() {
        for statement in [
            "bytes[1] = 0u8;",
            "bytes[6] = 0u8;",
            "discard bytes[2];",
            "let stolen = &mut bytes[1..7]; discard stolen.len();",
        ] {
            let code = SPLIT.replace(
                "discard Stdout.line(suffix);",
                &format!("{statement} discard Stdout.line(suffix);"),
            );
            reject(&code, "invalidate borrowed bytes");
        }
        reject(
            &SPLIT.replace("useBoth(left, right)", "useBoth(left, left)"),
            "already borrowed",
        );
        let wrong = SPLIT
            .replace(
                "let n = buffer.len();",
                "let n = buffer.len(); let mut other = [0u8; 1];",
            )
            .replace("&mut buffer[mid..n]", "&mut other[0..1]");
        reject(&wrong, "escape");
        let second = SPLIT.replace("let n = buffer.len();", "let n = buffer.len(); if mid > 0 { return (&mut buffer[0..mid], &mut buffer[0..mid]); }");
        reject(&second, "ranges are disjoint");
    }

    #[test]
    fn slice_results_check_disjointness_on_every_pair_of_three_byte_ranges() {
        let ranges = (0..=3)
            .flat_map(|start| (start..=3).map(move |end| start..end))
            .collect::<Vec<_>>();
        for a in &ranges {
            for b in &ranges {
                let source = format!(
                    "fn pair(buf: &mut [u8]) -> (&mut [u8], &mut [u8]) {{
                    if buf.len() < 3 {{ return (&mut buf[0..0], &mut buf[0..0]); }}
                    (&mut buf[{a:?}], &mut buf[{b:?}])
                }}"
                );
                if a.clone().any(|i| b.contains(&i)) {
                    reject(&source, "ranges are disjoint");
                } else {
                    compile(&source).unwrap();
                }
            }
        }
    }

    #[test]
    fn slice_results_reject_ambiguous_sources_and_duplicate_names() {
        for (old, new, reason) in [
            ("let (left, right)", "let (left, left)", "duplicate binding"),
            ("let (left, right)", "let pair", "bind both slices"),
            ("fn splitAt(", "fn splitAt(other: &mut [u8], ", "from"),
            (
                "mid }, &mut [u8])",
                "mid }, &mut [u8]) from mid",
                "borrowed input",
            ),
            (
                "mid }, &mut [u8])",
                "mid }, &mut [Int])",
                "mutable byte slice",
            ),
            ("&mut buffer[mid..n]", "&mut buffer", "return a range"),
        ] {
            reject(&SPLIT.replace(old, new), reason);
        }
    }
}

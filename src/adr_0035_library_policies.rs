pub mod capabilities;
pub mod constants;

use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Record {
    pub id: usize,
    pub width: usize,
    pub borrowed: bool,
    pub brands: [Option<usize>; 2],
    pub files: [Option<crate::adr_0031_grant_identity::FileScope>; 2],
}

impl Record {
    pub fn has_files(self) -> bool {
        self.files != [None, None]
    }

    pub fn has_storage(self) -> bool {
        self.brands != [None, None]
    }

    pub fn two_brands(self) -> bool {
        matches!(self.brands, [Some(_), Some(_)])
    }

    pub fn single_brand(self) -> Option<usize> {
        match self.brands {
            [Some(i), None] | [None, Some(i)] => Some(i),
            _ => None,
        }
    }

    pub fn selected_brands(self, source: [Option<usize>; 2]) -> [Option<usize>; 2] {
        std::array::from_fn(|i| self.brands[i].and(source[i]))
    }

    pub fn accepted_by(self, expected: Self) -> bool {
        self.id == expected.id
            && expected
                .files
                .into_iter()
                .zip(self.files)
                .all(|pair| match pair {
                    (Some(want), Some(got)) => want.accepts_policy(got),
                    (None, None) => true,
                    _ => false,
                })
    }
}

pub enum Requirement {
    Bound(crate::aliases::limits::Parameter),
    Predicate(usize),
}

pub struct Field {
    pub name: String,
    pub scope: Span,
    pub ty: Ty,
    pub requirement: Option<Requirement>,
}

pub struct Declaration {
    pub name: String,
    pub positional: bool,
    pub root: usize,
    pub fields: Vec<std::rc::Rc<Field>>,
    pub copy: bool,
    pub span: Span,
}

impl Declaration {
    pub fn record(&self, id: usize, arguments: [Option<usize>; 2]) -> Record {
        let mut brands = [None; 2];
        let mut files = [None; 2];
        for field in &self.fields {
            for scope in field.ty.file_scopes() {
                files[scope.record_slot()] = Some(scope);
            }
            if let Some(slot) = crate::identity::parameter(field.ty) {
                brands[slot] = arguments[slot];
            }
        }
        Record {
            id,
            width: self.fields.len(),
            brands,
            files,
            borrowed: self.fields.iter().any(|f| f.ty.borrowed_view()),
        }
    }

    // Passing a whole receiver or a remainder preserves its hidden fields.
    // Only an explicit field name grants access to the field itself.
    pub fn position(&self, field: &std::rc::Rc<Field>) -> Option<usize> {
        self.fields
            .iter()
            .position(|f| std::rc::Rc::ptr_eq(f, field))
    }

    // A lifetime source records a dependency. It cannot load the field.
    pub fn source_index(&self, name: &str, site: &Span) -> Result<usize> {
        self.fields
            .iter()
            .position(|f| f.name == name)
            .ok_or_else(|| {
                Error::new(site.clone(), format!("{} has no field `{name}`", self.name))
                    .related(self.span.clone(), format!("{} declared here", self.name))
            })
    }

    pub fn index(&self, name: &str, site: &Span) -> Result<usize> {
        let index = self.source_index(name, site)?;
        if !self.fields[index].scope.contains(&site.start) {
            return Err(Error::new(
                site.clone(),
                format!(
                    "field `{name}` is private to the file defining {}",
                    self.name
                ),
            )
            .related(
                self.span.clone(),
                "use a method or a public field declared here",
            ));
        }
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn nominal_structs_keep_identity_across_aliases_moves_and_effects() {
        let src = include_str!("../tests/programs/line-number.alu");
        compile(src).unwrap();
        for (code, reason) in [
            (
                src.replace(" implements Copy", ""),
                "does not implement Copy",
            ),
            (src.replace("copy n", "n"), "use move to transfer a struct"),
            (
                src.replace("saved.value == 7", "n.value == 7"),
                "use of a moved struct",
            ),
            (
                src.replace(
                    "saved.value == 7",
                    "-> Bool { let other = copy n; other.value == 7 }",
                ),
                "use of a moved struct",
            ),
            (
                src.replace("Line { value:", "Line { count:"),
                "LineNumber has no field `count`",
            ),
            (
                src.replace("saved.value", "saved.other"),
                "LineNumber has no field `other`",
            ),
            (
                src.replace("Line { value: 7", "Line { value: true"),
                "expected usize, found Bool",
            ),
            (
                src.replace("implements Emit<LineNumber>", "implements Emit<Offset>"),
                "does not match Emit<Offset>",
            ),
            (
                src.replace("fn emit(number: Line)", "fn emit(number: Offset)"),
                "does not match Emit<LineNumber>",
            ),
            (
                src.replace(
                    "LineNumber implements Copy { value: usize",
                    "LineNumber implements Copy { value: Buffer<A>",
                ),
                "unsupported type",
            ),
            (
                src.replace("value: saved.value + 2", "value: saved.value - 8"),
                "subtraction stays nonnegative",
            ),
        ] {
            let err = compile(&code)
                .err()
                .unwrap_or_else(|| panic!("accepted {code}"));
            assert!(
                err.message.contains(reason),
                "{err:?} expected {reason}\n{code}"
            );
        }
    }

    #[test]
    fn nominal_structs_keep_the_source_loan_after_moving_or_copying_a_view() {
        let src = include_str!("../tests/programs/struct-view.alu");
        compile(src).unwrap();
        let stale = src.replace(
            "print(move second)?;\n        input[0] = b'b';",
            "input[0] = b'b'; print(move second)?;",
        );
        let err = compile(&stale).err().unwrap();
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
        let escape = "struct Header { line: Bytes } fn bad() -> Header { let a = [0u8; 1]; Header { line: &a[0..1] } }";
        assert!(compile(escape).err().unwrap().message.contains("escape"));
    }

    #[test]
    fn library_policies_check_field_identity_guards_and_unused_declarations() {
        let ids = include_str!("../tests/programs/positive-id.alu");
        let word = include_str!("../tests/programs/refined-word.alu");
        let helper = "type Above(low: usize) = { i: usize | i > low }; struct Id { n: Above(lower(0)) } fn lower(x: usize) -> usize";
        for (code, reason) in [
            (ids.replace("index(move id)", "index(move order)"), "expected UserId, found OrderId"),
            (ids.replace("if n == 0 { return 1; }", ""), "required count bound"),
            (word.replace("word: raw", "word: b\"\""), "valid rejects this byte literal"),
            (word.replace("Header { line: raw", "Header { line: b\"\""), "required count bound"),
            ("struct Pattern { word: { b: Bytes | valid(b) } } fn valid(x: Bytes) -> Bool needs Stdout { true }".into(), "effect-free predicate"),
            (format!("{helper} needs Stdout {{ x }}"), "effect-free usize"),
            (format!("{helper} {{ let z = Id {{ n: 1 }}; z.n }}"), "cyclic helper"),
        ] {
            let err = compile(&code).err().unwrap_or_else(|| panic!("accepted {code}"));
            assert!(err.message.contains(reason), "{err:?} expected {reason}\n{code}");
        }
    }
}

#[cfg(test)]
mod record_fields {
    use crate::compiler::compile;

    #[test]
    fn distinct_projections_retain_only_their_own_loan_and_bound() {
        let source = r#"
            struct Pair implements Copy { left: Bytes, right: Bytes }
            fn check(flag: Bool) -> Unit {
                let mut a = [b'a'; 2];
                let mut b = [b'b'; 2];
                let original = Pair { left: &a[0..2], right: &b[0..2] };
                let pair = TRANSFER;
                WRITE[0] = b'z';
                discard pair.READ.len();
            }
        "#;
        for transfer in [
            "move original",
            "copy original",
            "if flag { move original } else { Pair { left: &a[0..2], right: &b[0..2] } }",
        ] {
            for write in ["a", "b"] {
                for read in ["left", "right"] {
                    let edited = source
                        .replace("TRANSFER", transfer)
                        .replace("WRITE", write)
                        .replace("READ", read);
                    let result = compile(&edited);
                    if (write == "a") == (read == "left") {
                        let error = result.err().unwrap();
                        assert!(
                            error.message.contains("invalidate borrowed bytes"),
                            "{error:?}"
                        );
                    } else {
                        result.unwrap();
                    }
                }
            }
        }
        let guard = include_str!("../tests/programs/record-wrong-guard.alu");
        for first in ["first", "second"] {
            for second in ["first", "second"] {
                let edit = guard
                    .replace("row.first.len", &format!("row.{first}.len"))
                    .replace("row.second[", &format!("row.{second}["));
                assert_eq!(compile(&edit).is_ok(), first == second, "{edit}");
            }
        }
    }

    #[test]
    fn plain_fields_retain_literal_and_guard_evidence_through_moves_and_joins() {
        let source = include_str!("../tests/programs/record-proofs.alu");
        for text in ["raw", "b\"word\"", "b\"\"", "unchecked"] {
            for alternate in ["raw", "b\"word\"", "b\"\"", "unchecked"] {
                let edit = source
                    .replace("raw: Bytes, pick", "raw: Bytes, unchecked: Bytes, pick")
                    .replace(", true);", ", b\"\", true);")
                    .replace(", false);", ", b\"\", false);")
                    .replace("text: b\"word\"", &format!("text: {alternate}"))
                    .replace("text: raw,", &format!("text: {text},"));
                let valid = |t: &str| matches!(t, "raw" | "b\"word\"");
                let result = compile(&edit);
                if valid(text) && valid(alternate) {
                    result.unwrap();
                } else {
                    let error = result.err().unwrap();
                    assert!(error.message.contains("present"), "{error:?}");
                }
            }
        }
    }
}

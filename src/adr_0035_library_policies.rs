use crate::{
    data::{Scalar, Span, Ty, View},
    diagnostic::{Error, Result},
};

/// A nominal wrapper carries its declaration identity during checking.
/// Both execution paths store only the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: usize,
    pub field: Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Scalar(Scalar),
    View(View),
}

impl Field {
    pub fn ty(self) -> Ty {
        match self {
            Self::Scalar(s) => s.ty(),
            Self::View(v) => v.ty(),
        }
    }
}

pub enum Requirement {
    Bound(crate::aliases::limits::Parameter),
    Predicate(usize),
}

pub struct Declaration {
    pub requirement: Option<Requirement>,
    pub name: String,
    pub field: String,
    pub copy: bool,
    pub span: Span,
}

impl Declaration {
    pub fn resolve(&self, id: usize, ty: Ty) -> Result<Record> {
        let field = match ty {
            Ty::Bool => Field::Scalar(Scalar::Bool),
            Ty::U8 => Field::Scalar(Scalar::U8),
            Ty::Usize => Field::Scalar(Scalar::Usize),
            Ty::Int => Field::Scalar(Scalar::Int),
            Ty::Unit => Field::Scalar(Scalar::Unit),
            Ty::Bytes => Field::View(View::Bytes),
            Ty::Text => Field::View(View::Text),
            _ => {
                return Err(Error::new(
                    self.span.clone(),
                    "a struct field currently requires a scalar, Bytes or &str",
                ));
            }
        };
        Ok(Record { id, field })
    }

    pub fn check_field(&self, field: &str, site: &Span) -> Result<()> {
        if self.field != field {
            return Err(Error::new(
                site.clone(),
                format!("{} has no field `{field}`", self.name),
            )
            .related(
                self.span.clone(),
                format!("declared field `{}`", self.field),
            ));
        }
        Ok(())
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

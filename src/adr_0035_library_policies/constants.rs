use super::*;
use crate::{aliases::Aliases, syntax::Constant};
use std::{collections::BTreeMap, sync::Arc};

pub struct Declaration {
    pub name: String,
    pub contract: Option<String>,
    pub members: Vec<Constant>,
    pub span: Span,
}

#[derive(Default)]
pub struct Constants {
    // Look up by the same nominal record ID used by parameterized effects.
    // Two policies with the same bytes can still require different handlers.
    values: BTreeMap<usize, Values>,
}

struct Values {
    name: String,
    span: Span,
    fields: BTreeMap<String, Arc<[u8]>>,
}

impl Constants {
    pub fn get(&self, record: Record, field: &str, span: &Span) -> Result<Option<Arc<[u8]>>> {
        let Some(values) = self.values.get(&record.id) else {
            return Ok(None);
        };
        let value = values.fields.get(field).ok_or_else(|| {
            Error::new(
                span.clone(),
                format!("{} has no constant `{field}`", values.name),
            )
            .related(values.span.clone(), "constants declared here")
        })?;
        Ok(Some(value.clone()))
    }
}

pub fn resolve(aliases: &Aliases, declarations: Vec<Declaration>) -> Result<Constants> {
    let mut contracts = BTreeMap::new();
    let mut constants = Constants::default();
    for decl in &declarations {
        let mut fields = BTreeMap::new();
        for member in &decl.members {
            if aliases.ty(&member.ty)? != Ty::Bytes {
                return Err(Error::new(
                    member.ty.span.clone(),
                    "associated constants currently require Bytes",
                ));
            }
            if member.name == "ptr" {
                return Err(Error::new(
                    member.span.clone(),
                    "ptr is reserved for byte references",
                ));
            }
            if let Some(first) = fields.insert(member.name.clone(), member.span.clone()) {
                return Err(Error::new(
                    member.span.clone(),
                    format!("duplicate constant `{}`", member.name),
                )
                .related(first, "first declaration"));
            }
        }
        if decl.contract.is_none() {
            contracts.insert(decl.name.clone(), fields);
        }
    }
    for decl in declarations {
        let Some(contract) = decl.contract else {
            continue;
        };
        let expected = contracts.get(&contract).ok_or_else(|| {
            Error::new(
                decl.span.clone(),
                format!("unknown constant trait `{contract}`"),
            )
        })?;
        let mut fields = BTreeMap::new();
        for member in decl.members {
            if !expected.contains_key(&member.name) {
                return Err(Error::new(
                    member.span,
                    format!("{contract} has no constant `{}`", member.name),
                ));
            }
            fields.insert(
                member.name,
                member
                    .value
                    .expect("struct constants have initializers")
                    .into(),
            );
        }
        for (name, site) in expected {
            if !fields.contains_key(name) {
                return Err(
                    Error::new(decl.span, format!("{} must define `{name}`", decl.name))
                        .related(site.clone(), format!("required by {contract}")),
                );
            }
        }
        let record = aliases.record(&decl.name).unwrap();
        constants.values.insert(
            record.id,
            Values {
                name: decl.name,
                span: decl.span,
                fields,
            },
        );
    }
    Ok(constants)
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn policy_constants_check_members_and_nominal_effects_even_in_unused_code() {
        let src = include_str!("../../tests/programs/policy-constants.alu");
        for (bad, expected) in [
            (
                include_str!("../../tests/programs/policy-wrong.alu").to_owned(),
                "requires Publish<Logs>",
            ),
            (
                src.replace("const label: Bytes = b\"audit\";", ""),
                "Audit must define `label`",
            ),
            (
                src.replace(
                    "const label: Bytes = b\"audit\";",
                    "const source: Bytes = b\"\";",
                ),
                "no constant `source`",
            ),
            (
                src.replace("prefix: Bytes;", "prefix: Bytes; const prefix: Bytes;"),
                "duplicate constant",
            ),
            (
                src.replace(
                    "label: Bytes = b\"metrics\"",
                    "prefix: Bytes = b\"metrics\"",
                ),
                "duplicate constant",
            ),
            (
                src.replace("prefix: Bytes;", "prefix: Bool;"),
                "require Bytes",
            ),
            (
                src.replace("implements TopicPolicy", "implements Other"),
                "unknown constant trait",
            ),
            (src.replace("App.prefix", "App.pre"), "no constant `pre`"),
            (
                src.replace("if auditTopic(raw)", "if appTopic(raw)"),
                "cannot prove auditTopic",
            ),
        ] {
            let error = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(
                error.message.contains(expected),
                "{error:?} expected {expected}"
            );
        }
    }

    #[test]
    fn policy_constants_prove_literal_refinements_and_lengths_without_an_instance() {
        let src = r#"
            type Alias = Local;
            struct Local implements Prefix { const value: Bytes = b"\x00\xff" }
            trait Prefix { const value: &[u8] }
            type Valid = { x: Bytes | present(x) };
            fn present(x: Bytes) -> Bool { x.len() > 0 }
            fn require(x: Valid) -> Unit {}
            fn main(argv: &[Bytes]) -> Int {
                require(Alias.value);
                if Local.value.len() == 2 && Alias.value[1] == 255u8 { 0 } else { 1 }
            }
        "#;
        let p = compile(src).unwrap();
        assert_eq!(
            p.command(
                &[b"x"],
                &mut std::io::empty(),
                &mut vec![],
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(0)
        );
        let c = crate::adr_0039_native_backend::emit(&p, src).unwrap();
        assert!(!c.contains("// Local") && !c.contains("// present at line"));
        let err = compile(&src.replace("\\x00\\xff", "")).err().unwrap();
        assert!(err.message.contains("rejects this byte literal"), "{err:?}");
    }
}

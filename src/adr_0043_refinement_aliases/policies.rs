use super::*;
use crate::{
    adr_0035_library_policies::{Record, constants::Parameter},
    data::{Signature, Span},
    effects::Definitions,
};

#[derive(Default)]
pub struct Policies {
    rules: BTreeMap<String, (usize, Parameter, Span)>,
    pub instances: BTreeMap<(usize, usize), usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Predicate {
    Plain(usize),
    Policy(usize, Option<Record>),
}

impl Predicate {
    pub fn index(self, aliases: &Aliases) -> usize {
        match self {
            Self::Policy(base, Some(r)) => aliases.policies.instances[&(base, r.id)],
            Self::Policy(base, None) | Self::Plain(base) => base,
        }
    }

    pub fn specialize(&mut self, record: Record) {
        if let Self::Policy(_, argument @ None) = self {
            *argument = Some(record);
        }
    }
}

impl Signature {
    pub fn specialize_checks(&mut self, record: Record) {
        for (_, ty) in &mut self.params {
            if let Ty::Capability(_, policy @ None) = ty {
                *policy = Some(record.id);
            }
        }
        for (_, predicate) in &mut self.predicates {
            predicate.specialize(record);
        }
        if let Some(predicate) = &mut self.result_predicate {
            predicate.specialize(record);
        }
    }

    pub fn checks(&self) -> impl Iterator<Item = Predicate> + '_ {
        self.predicates
            .iter()
            .map(|(_, p)| *p)
            .chain(self.result_predicate)
    }
}

impl Policies {
    pub fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.rules
            .values()
            .map(|(i, _, _)| *i)
            .chain(self.instances.values().copied())
    }

    pub fn validate(&self, signatures: &[Signature]) -> Result<()> {
        for (index, parameter, span) in self.rules.values() {
            let f = &signatures[*index];
            if f.policy
                .as_ref()
                .is_none_or(|p| p.contract != parameter.contract)
            {
                return Err(Error::new(
                    span.clone(),
                    format!(
                        "{} must take a policy implementing {}",
                        f.name, parameter.contract
                    ),
                )
                .related(f.span.clone(), "predicate declared here"));
            }
            validate_shape(f)?;
        }
        Ok(())
    }
}

impl Aliases {
    pub fn declare_policy(
        &mut self,
        name: String,
        parameter: String,
        contract: String,
        mut ty: TypeName,
        span: Span,
    ) -> Result<()> {
        if matches!(
            name.as_str(),
            "Unit" | "Bool" | "u8" | "usize" | "Int" | "Result" | "Bytes"
        ) {
            return Err(Error::new(span, format!("cannot redefine {name}")));
        }
        let Some(Bound::Predicate {
            binder,
            function,
            policy: Some((arg, site)),
            argument,
        }) = ty.bound.take()
        else {
            return Err(Error::new(
                ty.span,
                "expected a predicate applied to the policy parameter",
            ));
        };
        if arg != parameter {
            return Err(Error::new(
                site,
                format!("apply the predicate to `{parameter}`"),
            ));
        }
        if binder != argument {
            return Err(Error::new(
                ty.span,
                "predicate must refer to the refinement binder",
            ));
        }
        if self.ty(&ty)? != Ty::Bytes {
            return Err(Error::new(ty.span, "expected a Bytes refinement"));
        }
        self.visibility.check(&function, &ty.span)?;
        let index = *self
            .functions
            .get(&function)
            .ok_or_else(|| Error::new(ty.span, format!("unknown predicate {function}")))?;
        self.policies.rules.insert(
            name,
            (
                index,
                Parameter {
                    name: parameter,
                    contract,
                    record: None,
                },
                span,
            ),
        );
        Ok(())
    }
}

impl Definitions {
    pub fn predicate(
        &self,
        ty: &TypeName,
        caller: Option<&Parameter>,
    ) -> Result<Option<Predicate>> {
        let Some((base, parameter, span)) = self.aliases.policies.rules.get(&ty.name) else {
            return Ok(self.aliases.predicate(ty).map(Predicate::Plain));
        };
        if let [arg] = ty.args.as_slice()
            && arg.args.is_empty()
            && arg.bound.is_none()
            && ty.bound.is_none()
        {
            let record = self
                .constants
                .instantiate(
                    &self.aliases,
                    parameter,
                    caller,
                    &(arg.name.clone(), arg.span.clone()),
                )
                .map_err(|e| e.related(span.clone(), "policy alias declared here"))?;
            return Ok(Some(Predicate::Policy(*base, record)));
        }
        Err(Error::new(
            ty.span.clone(),
            format!(
                "{} requires one policy implementing {}",
                ty.name, parameter.contract
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../../tests/programs/policy-refinement.alu");

    #[test]
    fn policy_refinement_requires_the_exact_guard_and_argument() {
        let wrong = include_str!("../../tests/programs/policy-refinement-wrong.alu");
        let err = compile(wrong).err().unwrap();
        assert!(
            err.message.contains("cannot prove matches<Logs>"),
            "{err:?}"
        );
        for (old, new, expected) in [
            (
                "topicMatches<S>(topic)",
                "topicMatches<App>(topic)",
                "cannot prove topicMatches",
            ),
            (
                "topicMatches<S>(p)",
                "topicMatches<Audit>(p)",
                "apply the predicate to `S`",
            ),
            (
                "topicMatches<S>(p)",
                "topicMatches<S>(x)",
                "predicate must refer to the refinement binder",
            ),
            (
                "topicMatches<S>(p)",
                "topicMatches(p)",
                "expected a predicate applied",
            ),
            ("Topic<T>", "Topic", "requires one policy"),
            ("Topic<T>", "Topic<Missing>", "unknown policy type"),
            (
                "Topic<T>",
                "Topic<App>",
                "cannot prove topicMatches<Metrics>",
            ),
            (
                "send<App>(b\"app/hits\")",
                "send<App>(b\"audit/hits\")",
                "topicMatches<Metrics> rejects this byte literal",
            ),
            (
                "fn both",
                "fn unchecked<P: TopicPolicy>(x: Bytes) -> Topic<P> { x } fn both",
                "for this return value",
            ),
            (
                "fn both",
                "fn unchecked<P: TopicPolicy>() -> Unit needs Publish<P> { send<P>(b\"app/\"); } fn both",
                "use an explicit guard",
            ),
            (
                "fn both",
                "type Bad = { p: Bytes | topicMatches(p) }; fn both",
                "supply the policy parameter",
            ),
        ] {
            let err = compile(&SOURCE.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(
                err.message.contains(expected),
                "{err:?} expected {expected}"
            );
        }
    }

    #[test]
    fn policy_refinement_checks_type_only_uses_and_preserves_return_facts() {
        let src = r#"
            trait Rule { const min: Bytes }
            struct Pair implements Rule { const min: Bytes = b"xx" }
            struct Empty implements Rule { const min: Bytes = b"" }
            type Valid<R: Rule> = { b: Bytes | enough<R>(b) };
            fn enough<P: Rule>(x: Bytes) -> Bool { x.len() >= P.min.len() }
            fn forward<S: Rule>(x: Valid<S>) -> Valid<S> { x }
            fn require(x: Valid<Pair>) -> Unit {}
            fn main(argv: &[Bytes]) -> Int {
                let x: Valid<Empty> = b"";
                require(forward<Pair>(b"12"));
                0
            }
        "#;
        let p = compile(src).unwrap();
        let c = crate::adr_0039_native_backend::emit(&p, src).unwrap();
        assert!(!c.contains("// enough"));
        for bad in [
            src.replace("b\"12\"", "b\"1\""),
            src.replace("Valid<Empty>", "Valid<Pair>"),
        ] {
            let err = compile(&bad).err().unwrap();
            assert!(
                err.message
                    .contains("enough<Pair> rejects this byte literal"),
                "{err:?}"
            );
        }
    }
}

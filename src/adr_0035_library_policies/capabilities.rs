//! An issuer supplies an operation, never a guest-constructed policy tag.
use super::{Error, Result, Ty, constants::Parameter};
use crate::{
    aliases::{Aliases, policies::Predicate},
    data::{Errors, ResultShape},
    effects::Definitions,
    syntax::TypeName,
};

pub type Request<'a> = dyn Fn(&[u8], &[u8]) -> std::io::Result<()> + 'a;

#[derive(Default)]
pub struct Capabilities(Vec<Family>);

struct Family {
    aliases: Vec<String>,
    effect: String,
    parameter: Parameter,
}

impl Capabilities {
    pub fn register(&mut self, effect: String, parameter: Parameter) {
        self.0.push(Family {
            aliases: vec![],
            effect,
            parameter,
        });
    }

    pub fn declare(
        &mut self,
        name: String,
        parameter: String,
        contract: String,
        ty: TypeName,
    ) -> Result<()> {
        if let [effect] = ty.args.as_slice()
            && ty.bound.is_none()
            && effect.bound.is_none()
            && matches!(effect.args.as_slice(), [arg] if arg.name == parameter && arg.args.is_empty() && arg.bound.is_none())
            && let Some(family) = self
                .0
                .iter_mut()
                .find(|f| f.effect == effect.name && f.parameter.contract == contract)
        {
            family.aliases.push(name);
            return Ok(());
        }
        Err(Error::new(
            ty.span,
            format!("expected a capability for an effect taking {parameter}: {contract}"),
        ))
    }

    pub fn name(&self, index: usize) -> &str {
        let f = &self.0[index];
        f.aliases.first().unwrap_or(&f.effect)
    }

    pub fn lookup(&self, name: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|f| f.aliases.iter().any(|a| a == name))
    }
}

impl Definitions {
    pub fn capability(&self, ty: &TypeName, caller: Option<&Parameter>) -> Result<Option<Ty>> {
        let capabilities = &self.aliases.capabilities;
        let (id, application) = if ty.name == "&Capability" {
            let [effect] = ty.args.as_slice() else {
                return Err(Error::new(
                    ty.span.clone(),
                    "expected &Capability<Effect<S>>",
                ));
            };
            let id = capabilities
                .0
                .iter()
                .position(|f| f.effect == effect.name)
                .ok_or_else(|| {
                    Error::new(
                        effect.span.clone(),
                        "expected an effect with a policy parameter",
                    )
                })?;
            (id, effect)
        } else if let Some(id) = ty
            .name
            .strip_prefix('&')
            .and_then(|n| capabilities.lookup(n))
        {
            (id, ty)
        } else {
            return Ok(None);
        };
        let family = &capabilities.0[id];
        if let [arg] = application.args.as_slice()
            && application.bound.is_none()
            && arg.args.is_empty()
            && arg.bound.is_none()
            && ty.bound.is_none()
        {
            let record = self.constants.instantiate(
                &self.aliases,
                &family.parameter,
                caller,
                &(arg.name.clone(), arg.span.clone()),
            )?;
            return Ok(Some(Ty::Capability(id, record.map(|r| r.id))));
        }
        Err(Error::new(
            ty.span.clone(),
            format!(
                "{} requires one policy implementing {}",
                ty.name, family.parameter.contract
            ),
        ))
    }

    // One immutable capability, a refined key, a payload, and one fieldless
    // error on refusal. Only the effect named by the issuer can use this ABI.
    pub fn request_error(&self, service: usize) -> Option<Errors> {
        let [op] = self.services[service].operations.as_slice() else {
            return None;
        };
        let [
            (_, Ty::Capability(id, Some(policy))),
            (_, Ty::Bytes),
            (_, Ty::Bytes),
        ] = op.params.as_slice()
        else {
            return None;
        };
        let Ty::Result(ResultShape::UNIT, error) = op.result else {
            return None;
        };
        let [(1, Predicate::Policy(_, Some(record)))] = op.predicates.as_slice() else {
            return None;
        };
        let family = &self.aliases.capabilities.0[*id];
        (record.id == *policy
            && self.families.instance(&family.effect, Ty::Record(*record)) == Some(service)
            && self.aliases.leaf(error)
            && self
                .aliases
                .enums()
                .any(|(e, _, variants)| e == error && variants.len() == 1)
            && op.result_bound.is_none())
        .then_some(error)
    }
}

pub fn name(aliases: &Aliases, index: usize, policy: Option<usize>) -> String {
    let family = &aliases.capabilities.0[index];
    let policy = policy.map_or_else(
        || family.parameter.name.clone(),
        |id| aliases.records.name(id),
    );
    match family.aliases.first() {
        Some(name) => format!("&{name}<{policy}>"),
        None => format!("&Capability<{}<{policy}>>", family.effect),
    }
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile, effects::Grants};
    use std::{cell::RefCell, io};

    const SOURCE: &str = include_str!("../../tests/programs/host-capability.alu");

    #[test]
    fn host_capability_routes_each_request_to_the_supplied_destination() {
        let other = SOURCE
            .replace("Publisher", "Queue")
            .replace("Publish", "Enqueue")
            .replace("send(", "put(")
            .replace("TopicPolicy", "KeyPolicy");
        let alias = SOURCE
            .replace(
                "type App = Metrics;",
                "type App = Metrics; type Sink<T: TopicPolicy> = Capability<Publish<T>>;",
            )
            .replace("second: &Publisher<Metrics>", "second: &Sink<Metrics>");
        let direct = SOURCE
            .replace(
                "type Publisher<S: TopicPolicy> = Capability<Publish<S>>;",
                "",
            )
            .replace("&Publisher<S>", "&Capability<Publish<S>>")
            .replace("&Publisher<App>", "&Capability<Publish<App>>")
            .replace("&Publisher<Metrics>", "&Capability<Publish<Metrics>>");
        for src in [SOURCE, &other, &alias, &direct] {
            let program = compile(src).unwrap();
            for (key, fail, expected, count) in [
                ("app/hits", 0, 0, 2),
                ("app/", 0, 0, 2),
                ("app", 0, 1, 0),
                ("", 0, 1, 0),
                ("audit/hits", 0, 1, 0),
                ("app/hits", 1, 2, 1),
                ("app/hits", 2, 2, 2),
            ] {
                let calls = RefCell::new(Vec::new());
                let send = |id, key: &[u8], data: &[u8]| {
                    calls.borrow_mut().push((id, key.to_vec(), data.to_vec()));
                    if id == fail {
                        Err(io::ErrorKind::BrokenPipe.into())
                    } else {
                        Ok(())
                    }
                };
                let result = program.command_with_grants(
                    &[b"program", key.as_bytes(), b"x\0\xff"],
                    &mut io::empty(),
                    &mut io::sink(),
                    &mut io::sink(),
                    &mut System,
                    Grants {
                        requests: &[&|k, d| send(1, k, d), &|k, d| send(2, k, d)],
                        ..Default::default()
                    },
                );
                assert_eq!(result.unwrap().unwrap(), expected);
                assert_eq!(
                    calls.into_inner(),
                    [
                        (1, key.as_bytes().to_vec(), b"x\0\xff".to_vec()),
                        (2, b"app/count".to_vec(), b"one".to_vec())
                    ][..count]
                );
            }
        }
    }

    #[test]
    fn host_capability_requires_a_matching_effect_and_proven_key() {
        for (from, to, reason) in [
            ("needs Publish<Metrics>", "", "requires Publish<Metrics>"),
            (
                "needs Publish<S>",
                "",
                "requires a matching handler or needs declaration",
            ),
            (
                "Capability<Publish<S>>",
                "Capability<Missing<S>>",
                "expected a capability for an effect",
            ),
            (
                "topic: Topic<S>",
                "topic: Bytes",
                "main requires a handler for Publish<Metrics>",
            ),
            (
                "sendHit(a,",
                "sendHit<Audit>(a,",
                "expected &Publisher<Audit>, found &Publisher<Metrics>",
            ),
            (
                "sendHit(a, topic, data)?;",
                "let forged = Publisher { number: 7 };",
                "only the host can issue Publisher",
            ),
            (
                "sendHit(a, topic, data)?;",
                "let held = move a;",
                "cannot move a borrowed capability",
            ),
            (
                "sendHit(a, topic, data)?;",
                "let held = copy a;",
                "pass the borrowed capability directly",
            ),
            (
                "if !topicMatches<S>(raw) { return Err(TopicError.Invalid); }",
                "",
                "cannot prove topicMatches",
            ),
        ] {
            let code = SOURCE.replace(from, to);
            let error = compile(&code)
                .err()
                .unwrap_or_else(|| panic!("accepted {code}"));
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }
}

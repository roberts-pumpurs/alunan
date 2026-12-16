//! Expand named effect sets before provider selection and callback specialization.
//! An alias introduces no operation and cannot supply a handler or a capability.
pub mod append;
use crate::{
    data::Span,
    diagnostic::{Error, Result},
    effects::Definitions,
    syntax::{Header, Need, TypeName},
};
use std::collections::{BTreeMap, BTreeSet};

struct Declaration {
    parameters: Vec<String>,
    members: Vec<TypeName>,
    span: Span,
}

#[derive(Default)]
pub struct Sets(BTreeMap<String, Declaration>);

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Argument {
    None,
    Parameter(usize),
    Named(String),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Member {
    name: String,
    argument: Argument,
    grant: Argument,
}

struct Set {
    arity: usize,
    members: Vec<Member>,
    span: Span,
}

#[derive(Default)]
pub struct Resolved(BTreeMap<String, Set>);

fn named(name: String, span: Span) -> TypeName {
    TypeName {
        name,
        span,
        args: vec![],
        bound: None,
    }
}

fn argument(t: &TypeName, parameters: &[String]) -> Result<Argument> {
    if !t.args.is_empty() || t.bound.is_some() {
        return Err(Error::new(
            t.span.clone(),
            "expected a named effect argument",
        ));
    }
    Ok(match parameters.iter().position(|name| name == &t.name) {
        Some(i) => Argument::Parameter(i),
        None => Argument::Named(t.name.clone()),
    })
}

impl Set {
    fn apply(&self, t: &TypeName, parameters: &[String]) -> Result<Vec<Member>> {
        if t.bound.is_some() || self.arity != t.args.len() {
            let count = match self.arity {
                0 => "no arguments".to_owned(),
                1 => "one argument".to_owned(),
                n => format!("{n} arguments"),
            };
            return Err(
                Error::new(t.span.clone(), format!("{} requires {count}", t.name))
                    .related(self.span.clone(), "effect alias declared here"),
            );
        }
        let args = t
            .args
            .iter()
            .map(|arg| argument(arg, parameters))
            .collect::<Result<Vec<_>>>()?;
        let mut members = self.members.clone();
        for member in &mut members {
            for slot in [&mut member.argument, &mut member.grant] {
                if let Argument::Parameter(i) = *slot {
                    *slot = args[i].clone();
                }
            }
        }
        Ok(members)
    }
}

impl Member {
    fn validate(&self, defs: &Definitions, span: &Span) -> Result<()> {
        let error = |message| Error::new(span.clone(), message);
        let name = &self.name;
        if let Argument::Named(identity) = &self.grant {
            return Err(error(format!(
                "declare grant identity `{identity}` on the effect alias"
            )));
        }
        if self.grant != Argument::None && self.grant == self.argument {
            return Err(error("use separate policy and grant parameters".to_owned()));
        }
        if name == "Alloc" || name == "Free" {
            if let Argument::Named(identity) = &self.argument {
                return Err(error(format!(
                    "declare allocator identity `{identity}` on the effect alias"
                )));
            }
        } else if name == "Raise"
            || append::Operation::parse(name).is_some()
            || defs.families.contains(name)
        {
            match &self.argument {
                Argument::None => return Err(error(format!("{name} requires one argument"))),
                Argument::Parameter(_) => {}
                Argument::Named(value) => {
                    let ty = named(value.clone(), span.clone());
                    if name == "Raise" {
                        crate::adr_0049_typed_raise::effect(&defs.aliases, &ty)?;
                    } else {
                        let mut applied = named(name.clone(), span.clone());
                        applied.args.push(ty);
                        if append::Operation::parse(name).is_some() {
                            append::policy(defs, &applied, &[])?;
                        } else {
                            crate::adr_0006_traits_and_effects::Families::argument(
                                defs, &applied, None,
                            )?;
                        }
                    }
                }
            }
        } else if defs.effect(name).is_none() {
            return Err(error(format!("unsupported effect `{name}`")));
        } else if self.argument != Argument::None {
            return Err(error(format!("{name} takes no arguments")));
        }
        Ok(())
    }

    fn at(self, span: &Span) -> TypeName {
        let mut ty = named(self.name, span.clone());
        for arg in [self.argument, self.grant] {
            if let Argument::Named(name) = arg {
                ty.args.push(named(name, span.clone()));
            }
        }
        ty
    }
}

impl Sets {
    pub fn declare(
        &mut self,
        name: String,
        parameters: Vec<String>,
        members: Vec<TypeName>,
        span: Span,
    ) {
        self.0.insert(
            name,
            Declaration {
                parameters,
                members,
                span,
            },
        );
    }

    pub fn resolve(self, defs: &Definitions) -> Result<Resolved> {
        // Visit dependencies once. Keep the written order of the first
        // occurrence of each member, including in diamond-shaped aliases.
        let mut result = Resolved::default();
        for start in self.0.keys() {
            let mut active = BTreeSet::new();
            let mut stack = vec![(start, false)];
            while let Some((name, ready)) = stack.pop() {
                if result.0.contains_key(name) {
                    continue;
                }
                let decl = &self.0[name];
                if !ready {
                    active.insert(name);
                    stack.push((name, true));
                    for member in decl.members.iter().rev() {
                        if active.contains(&member.name) {
                            return Err(Error::new(
                                member.span.clone(),
                                format!("cyclic effect alias through {}", member.name),
                            )
                            .related(self.0[&member.name].span.clone(), "alias declared here"));
                        }
                        if self.0.contains_key(&member.name) {
                            stack.push((&member.name, false));
                        }
                    }
                    continue;
                }
                active.remove(name);
                let parameters = &decl.parameters;
                for (i, param) in parameters.iter().enumerate() {
                    if parameters[..i].contains(param) {
                        return Err(Error::new(
                            decl.span.clone(),
                            format!("duplicate effect alias parameter `{param}`"),
                        ));
                    }
                }
                let mut seen = BTreeSet::new();
                let mut members = vec![];
                for t in &decl.members {
                    let expanded = if let Some(set) = result.0.get(&t.name) {
                        set.apply(t, parameters)?
                    } else {
                        vec![Member {
                            name: t.name.clone(),
                            grant: match t.args.as_slice() {
                                [_, grant] if append::Operation::parse(&t.name).is_some() => {
                                    argument(grant, parameters)?
                                }
                                _ => Argument::None,
                            },
                            argument: match (t.bound.is_none(), t.args.as_slice()) {
                                (true, [arg, _]) if append::Operation::parse(&t.name).is_some() => {
                                    argument(arg, parameters)?
                                }
                                (true, []) => Argument::None,
                                (true, [arg]) => argument(arg, parameters)?,
                                _ => {
                                    return Err(Error::new(
                                        t.span.clone(),
                                        format!("{} accepts at most one named argument", t.name),
                                    ));
                                }
                            },
                        }]
                    };
                    for member in expanded {
                        if seen.insert(member.clone()) {
                            member.validate(defs, &t.span)?;
                            members.push(member);
                        }
                    }
                }
                for (i, param) in parameters.iter().enumerate() {
                    if !members.iter().any(|m| {
                        m.argument == Argument::Parameter(i) || m.grant == Argument::Parameter(i)
                    }) {
                        return Err(Error::new(
                            decl.span.clone(),
                            format!("unused effect alias parameter `{param}`"),
                        ));
                    }
                }
                result.0.insert(
                    name.clone(),
                    Set {
                        arity: parameters.len(),
                        members,
                        span: decl.span.clone(),
                    },
                );
            }
        }
        Ok(result)
    }
}

impl Resolved {
    pub fn expand(&self, header: &mut Header) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        for generic in &header.generics {
            if let Some(set) = self.0.get(&generic.name) {
                return Err(Error::new(
                    header.span.clone(),
                    format!("parameter `{}` shadows an effect alias", generic.name),
                )
                .related(set.span.clone(), "alias declared here"));
            }
        }
        for need in std::mem::take(&mut header.needs) {
            let t = &need.ty;
            if let Some(set) = self.0.get(&t.name) {
                header
                    .needs
                    .extend(set.apply(t, &[])?.into_iter().map(|member| Need {
                        ty: member.at(&t.span),
                        alias: Some(set.span.clone()),
                    }));
            } else {
                header.needs.push(need);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{compiler::compile, effects::Effect};
    const SOURCE: &str = include_str!("../tests/programs/effect-sets.alu");

    #[test]
    fn effect_sets_resolve_forward_references_and_share_one_provider_per_type() {
        let src = format!(
            "type Line = Bytes;\n{}",
            SOURCE.replace(
                "needs PrintWith<A>",
                "needs PrintWith<A>, Output<Line>, Growth<A>, Stdout"
            )
        );
        let p = compile(&src).unwrap();
        let sig = p.signatures.iter().find(|f| f.name == "report").unwrap();
        assert_eq!(
            sig.needs,
            [
                Effect::Alloc(Some(0)),
                Effect::Free(Some(0)),
                Effect::User(0),
                Effect::Stdout
            ]
        );
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"test"],
                &mut std::io::empty(),
                &mut out,
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(0)
        );
        assert_eq!(out, b"found\n");
    }

    #[test]
    fn effect_sets_reject_cycles_unknown_members_and_hidden_permissions() {
        for (src, reason) in [
            (
                include_str!("../tests/programs/effect-cycle.alu"),
                "cyclic effect alias",
            ),
            (
                include_str!("../tests/programs/effect-wrong.alu"),
                "requires Alloc<P>",
            ),
            ("effects SelfRef = SelfRef;", "cyclic effect alias"),
            ("effects IO = Unknown;", "unsupported effect"),
            ("effects IO = Stdout<Bytes>;", "takes no arguments"),
            ("effects IO<A> = Stdout;", "unused effect alias parameter"),
            ("effects IO = Alloc<X>;", "declare allocator identity"),
            (
                "effects IO<X> = Alloc<X>; effects Narrow = IO;",
                "requires one argument",
            ),
            (
                "effects IO = Stdout; effects Other = IO<usize>;",
                "requires no arguments",
            ),
            (
                "effects IO = Stdin; fn IO() -> Unit {}",
                "duplicate declaration",
            ),
            (
                "effects E = Stdin; fn f<E>(call: fn() needs E) -> Unit needs E {}",
                "shadows an effect alias",
            ),
            ("effects IO = Raise<Bool>;", "expected an error type"),
            (
                "effects IO = Stdout; fn f() -> Unit needs IO, Stdout, Stdout {}",
                "duplicate effect",
            ),
            (
                "effects Fail = Panic; fn fail() -> Unit needs Fail { panic(PanicInfo(2)); } fn run() -> Unit { fail(); }",
                "can panic",
            ),
        ] {
            let error = compile(src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason} in {src}"
            );
        }
    }

    #[test]
    fn effect_sets_check_control_exits_on_operations_and_methods() {
        let src = r#"
            effects Fails<E> = Raise<E>;
            effects Missing = Fails<BoundsError>;
            effect Validate { fn check() -> Unit needs Missing; }
            handler Refuse implements Validate {
                fn check() -> Unit needs Missing { Raise.raise(BoundsError); }
            }
            struct Row { count: usize }
            impl Row {
                fn check(&self) -> Unit needs Missing {
                    handle Validate.check()? with Refuse;
                }
            }
            fn main(argv: &[Bytes]) -> Int {
                let row = Row { count: 0 };
                match handle row.check() with Catch<BoundsError> {
                    Ok(_) => 1,
                    Err(_) => 0,
                }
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
    }

    #[test]
    fn effect_transfer_substitutes_each_parameter_before_merging_permissions() {
        let src = include_str!("../tests/programs/effect-transfer.alu");
        let expected = [
            Effect::Alloc(Some(1)),
            Effect::Free(Some(1)),
            Effect::Free(Some(0)),
        ];
        for alias in ["Save<Y, X>", "Transfer<X, Y>", "Save<Y, Y>, Free<X>"] {
            let p = compile(&src.replace("Save<Y, X>", alias)).unwrap();
            let save = p.signatures.iter().find(|f| f.name == "save").unwrap();
            assert_eq!(save.needs, expected, "{alias}");
        }
        let wrong = include_str!("../tests/programs/effect-transfer-wrong.alu");
        let err = compile(wrong).err().unwrap();
        assert_eq!(err.message, "String.concat requires Alloc<Y>");
        assert_eq!(&wrong[err.span], "String.concat(&[text.asStr()], saved)");
    }

    #[test]
    fn effect_transfer_checks_unused_parameters_arity_and_cycles() {
        for (src, reason) in [
            (
                "effects Bad<A, A> = Free<A>;",
                "duplicate effect alias parameter `A`",
            ),
            (
                "effects Bad<A, B> = Free<A>;",
                "unused effect alias parameter `B`",
            ),
            (
                "effects Bad<A, B> = Free<A, B>;",
                "Free accepts at most one",
            ),
            (
                "effects Both<A, B> = Free<A>, Free<B>; effects Bad<S> = Both<S>;",
                "Both requires 2 arguments",
            ),
            (
                "effects Both<A, B> = Free<A>, Free<B>; fn f() -> Unit needs Both<X, Y, Z> {}",
                "Both requires 2 arguments",
            ),
            (
                "effects Both<A, B> = Free<A>, Free<B>; effects Bad<S> = Both<S, T<S>>;",
                "expected a named effect argument",
            ),
            (
                "effects Both<A, B> = Free<A>, Free<B>; effects Bad<S, T> = Both<S, S>;",
                "unused effect alias parameter",
            ),
            (
                "effects One<A, B> = Two<B, A>; effects Two<X, Y> = One<X, Y>;",
                "cyclic effect alias",
            ),
        ] {
            let err = compile(src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(err.message.contains(reason), "{err:?} for {src}");
        }
    }

    #[test]
    fn effect_transfer_combines_type_and_allocator_arguments_through_a_callback() {
        let src = SOURCE.replace("effects PrintWith<S> = Growth<S>, LogWriter;",
            "effects PrintWith<S, T> = Both<T, S>, Terminal; effects Both<Line, Heap> = Output<Line>, Growth<Heap>;")
            .replace("needs PrintWith<A>", "needs PrintWith<A, Bytes>");
        let p = compile(&src).unwrap();
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"test"],
                &mut std::io::empty(),
                &mut out,
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(0)
        );
        assert_eq!(out, b"found\n");
    }
}

#[cfg(test)]
mod owned;

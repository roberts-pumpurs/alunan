use crate::{
    aliases::Aliases,
    data::{Binary, Errors, ResultShape, Span, Ty},
    diagnostic::{Error, Result},
    recover::IoVariant,
    stream::Failure,
    syntax::{Arm, Pattern},
    unions::Scalars,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Case {
    Ok(Option<bool>),
    OkMember(Scalars),
    Err(Errors),
    Variant(Errors, usize),
    Io(IoVariant),
    Wrapped(crate::recover::Constructor),
}

impl Case {
    // When the Result owns storage, these arms expose it in field zero.
    pub fn binds_owner(self) -> bool {
        matches!(self, Self::Ok(_))
            || matches!(self, Self::Wrapped(c) if matches!(c.payload.first, crate::recover::Field::Owner(_)))
    }

    pub fn record_owner(
        self,
        shape: ResultShape,
    ) -> Option<crate::adr_0035_library_policies::Record> {
        match shape {
            ResultShape::Recovery(r, _) if matches!(self, Self::Err(_)) => Some(r),
            ResultShape::Record(r) if self.binds_owner() => Some(r),
            _ => None,
        }
    }

    pub fn matches(
        self,
        result: std::result::Result<usize, Failure>,
        tag: Option<crate::data::Scalar>,
    ) -> bool {
        match (self, result) {
            (Self::OkMember(group), Ok(_)) => tag.is_some_and(|s| group.contains(s)),
            (Self::Ok(value), Ok(n)) => value.is_none_or(|b| b == (n != 0)),
            (Self::Io(variant), Err(error)) => variant.matches(error),
            (Self::Variant(member, index), Err(Failure::Variant(actual, i))) => {
                member == actual && index == i
            }
            (Self::Wrapped(c), Err(Failure::Variant(actual, i))) => {
                c.member == actual && c.index == i
            }
            (Self::Err(member), Err(error)) => member.contains(match error {
                Failure::Read(_)
                | Failure::ReadCancelled
                | Failure::ReadBinding
                | Failure::LineTooLong => Errors::READ,
                Failure::Write(_)
                | Failure::WriteCancelled
                | Failure::WriteClosed
                | Failure::WriteBinding => Errors::WRITE,
                Failure::OutOfMemory => Errors::MEMORY,
                Failure::Full => Errors::FULL,
                Failure::Overflow => Errors::OVERFLOW,
                Failure::Panic(_) => Errors::PANIC,
                Failure::Utf8 { .. } => Errors::UTF8,
                Failure::Variant(actual, _) => actual,
                Failure::BoundsError => Errors::BOUNDS,
            }),
            _ => false,
        }
    }

    pub fn name(self, aliases: &Aliases, direct: bool) -> String {
        let pattern = match self {
            Self::Ok(Some(b)) => return format!("Ok({b})"),
            Self::OkMember(group) => return format!("Ok(_: {})", group.shape().ty().name(aliases)),
            Self::Ok(None) => return "Ok(_)".into(),
            Self::Io(io) => {
                let (family, variant) = io.name();
                format!("{family}.{variant}")
            }
            Self::Err(e) => format!("error: {}", e.name(aliases)),
            Self::Wrapped(c) => {
                let pattern = if c.payload.second.is_some() {
                    "_, _"
                } else {
                    "_"
                };
                format!("{}({pattern})", c.name(aliases))
            }
            Self::Variant(e, index) => {
                let (_, name, variants) =
                    aliases.enums().find(|(member, _, _)| *member == e).unwrap();
                format!("{name}.{}", variants[index])
            }
        };
        if direct {
            pattern
        } else {
            format!("Err({pattern})")
        }
    }
}

#[derive(Clone, Copy)]
pub enum Test {
    Compare(Binary, usize),
    Range(usize, usize),
    Wildcard,
    Member(Scalars),
    Some(Ty),
    None,
    Bool(bool),
    Result(Case, Option<ResultShape>),
}

fn members(aliases: &Aliases, set: Scalars, name: &str, span: &Span) -> Result<Scalars> {
    let ty = aliases.ty(&crate::syntax::TypeName {
        name: name.to_owned(),
        args: vec![],
        bound: None,
        span: span.clone(),
    })?;
    ResultShape::from_value(ty)
        .and_then(Scalars::from_shape)
        .filter(|&group| set.includes(group))
        .ok_or_else(|| {
            Error::new(
                span.clone(),
                format!(
                    "invalid union member {name} for {}",
                    Ty::Union(set).name(aliases)
                ),
            )
        })
}

fn some_binding(arm: &Arm) -> bool {
    arm.variant.as_deref() == Some("Some") && matches!(arm.pattern, Pattern::Binding(_, None))
}

pub fn coverage(ty: Ty, arms: &[Arm], aliases: &Aliases, span: &Span) -> Result<Vec<Test>> {
    if let Ty::Union(set) = ty {
        let mut remaining = set.members().collect::<Vec<_>>();
        let mut cases = vec![];
        for arm in arms {
            let (None, Pattern::Binding(_, Some(name))) = (&arm.variant, &arm.pattern) else {
                return Err(Error::new(
                    arm.span.clone(),
                    "expected a union pattern such as value: Int",
                ));
            };
            let group = members(aliases, set, name, &arm.span)?;
            let before = remaining.len();
            remaining.retain(|&s| !group.contains(s));
            if before == remaining.len() {
                return Err(Error::new(
                    arm.span.clone(),
                    format!("unreachable or invalid union member {name}"),
                ));
            }
            cases.push(Test::Member(group));
        }
        if let Some(missing) = remaining.first() {
            return Err(Error::new(
                span.clone(),
                format!(
                    "missing match arm for union member {}",
                    missing.ty().name(aliases)
                ),
            ));
        }
        return Ok(cases);
    }
    if let Ty::Optional(view) = ty {
        let mut seen = [false; 2];
        let mut cases = vec![];
        for arm in arms {
            let (index, case) = if some_binding(arm) {
                (0, Test::Some(view.ty()))
            } else if arm.variant.as_deref() == Some("None")
                && matches!(arm.pattern, Pattern::Empty)
            {
                (1, Test::None)
            } else {
                return Err(Error::new(arm.span.clone(), "expected Some(value) or None"));
            };
            if seen[index] {
                return Err(Error::new(
                    arm.span.clone(),
                    "unreachable duplicate Option arm",
                ));
            }
            seen[index] = true;
            cases.push(case);
        }
        for (i, name) in ["Some", "None"].iter().enumerate() {
            if !seen[i] {
                return Err(Error::new(
                    span.clone(),
                    format!("missing match arm for {name}"),
                ));
            }
        }
        return Ok(cases);
    }
    if let Ty::Enum(id) = ty {
        let (name, variants) = aliases.enum_decl(id);
        let mut seen = vec![false; variants.len()];
        let mut tests = Vec::new();
        for arm in arms {
            let (None, Pattern::Variant(family, variant, fields)) = (&arm.variant, &arm.pattern)
            else {
                return Err(Error::new(
                    arm.span.clone(),
                    format!("expected a {name} variant"),
                ));
            };
            if aliases.value_enum(family) != Some(id) || !fields.is_empty() {
                return Err(Error::new(
                    arm.span.clone(),
                    format!("expected a fieldless {name} variant"),
                ));
            }
            let (_, index) = aliases.variant(family, variant, &arm.span)?;
            if seen[index] {
                return Err(Error::new(
                    arm.span.clone(),
                    format!("unreachable duplicate {name}.{variant} arm"),
                ));
            }
            seen[index] = true;
            tests.push(Test::Compare(Binary::Eq, index));
        }
        if let Some(index) = seen.iter().position(|v| !v) {
            return Err(Error::new(
                span.clone(),
                format!("missing match arm for {name}.{}", variants[index]),
            ));
        }
        return Ok(tests);
    }
    if ty == Ty::Bool {
        let mut seen = [false; 2];
        let mut tests = Vec::new();
        for arm in arms {
            let (None, Pattern::Bool(value)) = (&arm.variant, &arm.pattern) else {
                return Err(Error::new(
                    arm.span.clone(),
                    "expected true or false for a Bool match",
                ));
            };
            if seen[*value as usize] {
                return Err(Error::new(
                    arm.span.clone(),
                    format!("unreachable duplicate {value} arm"),
                ));
            }
            seen[*value as usize] = true;
            tests.push(Test::Bool(*value));
        }
        for value in [false, true] {
            if !seen[value as usize] {
                return Err(Error::new(
                    span.clone(),
                    format!("missing match arm for {value}"),
                ));
            }
        }
        return Ok(tests);
    }
    let (success, errors) = match ty {
        Ty::Result(shape, errors) => (Some(shape), errors),
        Ty::Error(errors) | Ty::BorrowedError(errors) => (None, errors),
        _ => {
            return Err(Error::new(
                span.clone(),
                "match expects an integer, Bool, enum, Result, Option, union or error",
            ));
        }
    };
    result_cases(success, errors, arms, aliases, Some(span))
}

pub fn if_pattern(ty: Ty, arm: &Arm, aliases: &Aliases, input: &Span) -> Result<Test> {
    match ty {
        Ty::Optional(item) if some_binding(arm) => Ok(Test::Some(item.ty())),
        Ty::Optional(_) => Err(Error::new(
            arm.span.clone(),
            "expected Some(value) for Option",
        )),
        Ty::Result(shape, errors) => Ok(result_cases(
            Some(shape),
            errors,
            std::slice::from_ref(arm),
            aliases,
            None,
        )?[0]),
        _ => Err(Error::new(
            input.clone(),
            "if let expects a shared Result or Option",
        )),
    }
}

fn result_cases(
    success: Option<ResultShape>,
    errors: Errors,
    arms: &[Arm],
    aliases: &Aliases,
    exhaustive: Option<&Span>,
) -> Result<Vec<Test>> {
    let mut remaining = match success {
        Some(s) if s.ty() == Ty::Bool => vec![Case::Ok(Some(true)), Case::Ok(Some(false))],
        Some(ResultShape::Union(set)) => set
            .members()
            .map(|s| Case::OkMember(Scalars::one(s)))
            .collect(),
        Some(_) => vec![Case::Ok(None)],
        None => vec![],
    };
    for (_, member) in Errors::MEMBERS {
        if !errors.contains(member) {
            continue;
        }
        // ReadError.Failed covers remaining read failures. Writers still
        // need an arm for errors with no named constructor.
        if member != Errors::READ {
            remaining.push(Case::Err(member));
        }
        remaining.extend(
            IoVariant::ALL
                .into_iter()
                .filter(|v| v.member() == member)
                .map(Case::Io),
        );
    }
    for (member, _, variants) in aliases.enums() {
        if errors.contains(member) {
            remaining.extend((0..variants.len()).map(
                |index| match aliases.payload(member, index) {
                    Some(payload) => Case::Wrapped(crate::recover::Constructor {
                        member,
                        index,
                        payload,
                    }),
                    None => Case::Variant(member, index),
                },
            ));
        }
    }
    let invalid = if success.is_none() {
        "unreachable or invalid error pattern"
    } else {
        "unreachable or invalid Result pattern"
    };
    let mut cases = vec![];
    for arm in arms {
        let case = match (success, arm.variant.as_deref(), &arm.pattern) {
            (Some(ResultShape::Union(set)), Some("Ok"), Pattern::Binding(_, Some(name))) => {
                Case::OkMember(members(aliases, set, name, &arm.span)?)
            }
            (Some(ResultShape::Record(r)), Some("Ok"), Pattern::Pair(_))
                if aliases.records.get(r).positional =>
            {
                Case::Ok(None)
            }
            (Some(_), Some("Ok"), Pattern::Pair(_)) => {
                return Err(Error::new(
                    arm.span.clone(),
                    "Ok((left, right)) requires a pair in the success type",
                ));
            }
            (Some(_), Some("Ok"), Pattern::Bool(b)) => Case::Ok(Some(*b)),
            (Some(_), Some("Ok"), Pattern::Binding(_, None)) => Case::Ok(None),
            (Some(ResultShape::Recovery(..)), Some("Err"), _) if errors.owns() => {
                error_pattern(arm, aliases, errors)?
            }
            (Some(ResultShape::Recovery(..)), Some("Err"), Pattern::Pair(_)) => Case::Err(errors),
            (Some(ResultShape::Recovery(..)), Some("Err"), Pattern::Binding((name, _), None))
                if name != "_" =>
            {
                Case::Err(errors)
            }
            (Some(ResultShape::Recovery(..)), Some("Err"), _) => {
                return Err(Error::new(
                    arm.span.clone(),
                    "match Err((owner, error)) to preserve the cleanup owner",
                ));
            }
            (Some(_), Some("Err"), _) | (None, None, _) => error_pattern(arm, aliases, errors)?,
            _ => {
                return Err(Error::new(
                    arm.span.clone(),
                    if success.is_none() {
                        "match the error directly with a variant or a typed binding"
                    } else {
                        "expected Ok(value) or Err(error: Type)"
                    },
                ));
            }
        };
        if let Case::Err(group) = case
            && !errors.contains(group)
        {
            return Err(Error::new(
                arm.span.clone(),
                format!(
                    "{invalid}, {} is outside the error union",
                    group.except(errors).name(aliases)
                ),
            ));
        }
        let before = remaining.len();
        remaining.retain(|c| match (case, *c) {
            (Case::Ok(None), Case::Ok(_) | Case::OkMember(_)) => false,
            (Case::OkMember(group), Case::OkMember(member)) => !group.includes(member),
            (Case::Err(group), Case::Err(e) | Case::Variant(e, _)) => !group.contains(e),
            (Case::Err(group), Case::Io(io)) => !group.contains(io.member()),
            (Case::Err(group), Case::Wrapped(c)) => !group.contains(c.member),
            _ => *c != case,
        });
        if remaining.len() == before {
            return Err(Error::new(arm.span.clone(), invalid));
        }
        cases.push(Test::Result(case, success));
    }
    if let Some(span) = exhaustive
        && let Some(missing) = remaining.first()
    {
        return Err(Error::new(
            span.clone(),
            if !errors.owns()
                && matches!(success, Some(ResultShape::Recovery(..)))
                && !matches!(missing, Case::Ok(_))
            {
                "missing match arm for Err((owner, error))".to_owned()
            } else {
                format!(
                    "missing match arm for {}",
                    missing.name(aliases, success.is_none())
                )
            },
        ));
    }
    Ok(cases)
}

fn error_pattern(arm: &Arm, aliases: &Aliases, errors: Errors) -> Result<Case> {
    if let Pattern::Variant(family, variant, names) = &arm.pattern
        && let Some(io) = IoVariant::named(family, variant)
    {
        if !names.is_empty() {
            return Err(Error::new(
                arm.span.clone(),
                format!("{family}.{variant} does not take a payload"),
            ));
        }
        return Ok(Case::Io(io));
    }
    Ok(match &arm.pattern {
        Pattern::Variant(family, variant, names) if !names.is_empty() => {
            let c = crate::recover::Constructor::resolve(
                aliases,
                family,
                variant,
                &arm.span,
                Some(errors),
            )?;
            if names.len() != c.payload.arity() {
                return Err(Error::new(
                    arm.span.clone(),
                    format!(
                        "{family}.{variant} expects {} payload bindings",
                        c.payload.arity()
                    ),
                ));
            }
            Case::Wrapped(c)
        }
        Pattern::Variant(family, variant, _) => {
            let (member, index) = aliases.variant(family, variant, &arm.span)?;
            if let Some(payload) = aliases.payload(member, index) {
                let pattern = if payload.second.is_some() {
                    "_, _"
                } else {
                    "_"
                };
                return Err(Error::new(
                    arm.span.clone(),
                    format!("bind the payload with {family}.{variant}({pattern}) or use names"),
                ));
            }
            Case::Variant(member, index)
        }
        Pattern::Binding(_, None) => Case::Err(errors),
        Pattern::Binding(_, Some(name)) => Case::Err(
            aliases
                .errors(name)
                .ok_or_else(|| Error::new(arm.span.clone(), "unknown error member"))?,
        ),
        _ => {
            return Err(Error::new(
                arm.span.clone(),
                "expected an error variant or a typed binding",
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{compiler::compile, stream::Failure};
    use std::io;

    #[test]
    fn enum_error_patterns_cover_a_variant_or_a_whole_member() {
        let src = include_str!("../tests/programs/enum-error.alu");
        compile(&src.replace("Err(PatternError.Empty) => 1", "Err(_: PatternError) => 1")).unwrap();
        for (src, reason) in [
            (
                src.replace("Err(PatternError.Newline) =>", "Err(_: PatternError) =>"),
                "unreachable",
            ),
            (
                src.replace("Empty, Newline", "Empty, Empty"),
                "duplicate variant PatternError.Empty",
            ),
            (
                src.replace("Err(ConfigError.Empty) =>", "Err(ConfigError.Newline) =>"),
                "unknown variant ConfigError.Newline",
            ),
            (
                src.replace("Empty, Newline", "Empty, Newline, Other"),
                "missing match arm for Err(PatternError.Other)",
            ),
            (
                src.replace(
                    "return Err(PatternError.Empty)",
                    "return Err(ConfigError.Empty)",
                ),
                "invalid error for PatternError",
            ),
            ("enum Empty {}".to_owned(), "at least one variant"),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn enum_error_set_diagnoses_capacity_instead_of_reusing_a_tag() {
        let mut src = String::new();
        for i in 0..(u64::BITS as usize - crate::data::Errors::MEMBERS.len()) {
            src.push_str(&format!("enum E{i} {{ X }} "));
        }
        compile(&src).unwrap();
        src.push_str("enum Extra { Y }");
        assert!(
            compile(&src)
                .err()
                .unwrap()
                .message
                .contains("too many enum types")
        );
    }

    const SOURCE: &str = include_str!("../tests/programs/match.alu");

    #[test]
    fn result_arms_select_once_and_preserve_the_error_payload() {
        let p = compile(SOURCE).unwrap();
        for (x, want) in [
            (&b""[..], Ok(true)),
            (b"x", Err(Failure::Write(io::ErrorKind::BrokenPipe))),
            (b"xx", Ok(false)),
            (b"xxx", Ok(true)),
        ] {
            assert_eq!(p.stream(x, &mut io::empty(), &mut vec![]), Some(want));
        }
    }

    #[test]
    fn result_arms_must_cover_the_input_and_move_it_once() {
        let incomplete = include_str!("../tests/programs/incomplete.alu");
        for (s, reason) in [
            (incomplete.to_owned(), "WriteError"),
            (SOURCE.replace("Ok(true) =>", "Ok(false) =>"), "unreachable"),
            (SOURCE.replace("Ok(false) => Ok(true),", ""), "Ok(false)"),
            (SOURCE.replace("move result", "result"), "use move"),
            (
                SOURCE.replace(
                    "match move",
                    "if x.len() == 1 { discard move result; } match move",
                ),
                "moved result",
            ),
            (SOURCE.replace("=> Ok(false)", "=> false"), "same type"),
        ] {
            let err = compile(&s).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn boolean_matches_check_coverage_arm_types_and_selected_loans() {
        let missing = include_str!("../tests/programs/incomplete-bool.alu");
        let valid = include_str!("../tests/programs/boolean-match.alu");
        compile(valid).unwrap();
        compile(&missing.replace("true => false", "true => false, false => true")).unwrap();
        for (src, reason) in [
            (missing.to_string(), "missing match arm for false"),
            (
                missing.replace("true => false", "true => false, true => true"),
                "duplicate true",
            ),
            (
                missing.replace("true => false", "true => false, false => 2"),
                "same type",
            ),
            (
                missing.replace("true => false", "Ok(true) => false"),
                "expected true or false",
            ),
            (
                valid.replace("right[0] =", "left[0] ="),
                "invalidate borrowed bytes",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(error.message.contains(reason), "{error:?}");
        }
    }
}

#[cfg(test)]
mod match_ownership {
    use crate::compiler::compile;
    #[test]
    fn enum_error_patterns_cover_a_variant_or_a_whole_member() {
        let src = include_str!("../tests/programs/enum-error.alu");
        compile(&src.replace("Err(PatternError.Empty) => 1", "Err(_: PatternError) => 1")).unwrap();
        for (src, reason) in [
            (
                src.replace("Err(PatternError.Newline) =>", "Err(_: PatternError) =>"),
                "unreachable",
            ),
            (
                src.replace("Empty, Newline", "Empty, Empty"),
                "duplicate variant PatternError.Empty",
            ),
            (
                src.replace("Err(ConfigError.Empty) =>", "Err(ConfigError.Newline) =>"),
                "unknown variant ConfigError.Newline",
            ),
            (
                src.replace("Empty, Newline", "Empty, Newline, Other"),
                "missing match arm for Err(PatternError.Other)",
            ),
            (
                src.replace(
                    "return Err(PatternError.Empty)",
                    "return Err(ConfigError.Empty)",
                ),
                "invalid error for PatternError",
            ),
            ("enum Empty {}".to_owned(), "at least one variant"),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn enum_error_set_diagnoses_capacity_instead_of_reusing_a_tag() {
        let mut src = String::new();
        for i in 0..(u64::BITS as usize - crate::data::Errors::MEMBERS.len()) {
            src.push_str(&format!("enum E{i} {{ X }} "));
        }
        compile(&src).unwrap();
        src.push_str("enum Extra { Y }");
        assert!(
            compile(&src)
                .err()
                .unwrap()
                .message
                .contains("too many enum types")
        );
    }

    const SOURCE: &str = include_str!("../tests/programs/borrow-result.alu");

    #[test]
    fn only_a_consuming_pattern_may_transfer_the_buffer() {
        let src = include_str!("../tests/programs/borrow-result-stale.alu")
            .replace("discard Stdout.line(view);", "");
        compile(&src).unwrap();
        compile(&src.replace("Ok(data) => data.bytes()", "Ok(_) => b\"\"")).unwrap();
        for (s, reason) in [
            (src.replace("let mut result", "let result"), "let mut"),
            (src.replace("match &mut", "match &"), "mutable buffer"),
            (
                src.replace("data.clear()", "Buffer.free(move data, alloc)"),
                "free a borrowed buffer",
            ),
            (
                src.replace("data.clear()", "discarded(move data, alloc)")
                    + "fn discarded<A>(data: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> { Buffer.free(move data, alloc); }",
                "transfer a borrowed buffer",
            ),
            (
                src.replace("data.clear()", "-> Unit { discard move result; () }"),
                "already borrowed",
            ),
            (
                src.replace("match &mut", "let other = move result; match &mut"),
                "moved result",
            ),
            (
                SOURCE.replace(
                    "match move result",
                    "let owner = move result; discard Stdout.line(before); match move owner",
                ),
                "invalidate borrowed bytes",
            ),
            (
                include_str!("../tests/programs/match.alu")
                    .replace("match move result", "match &result"),
                "borrowed error",
            ),
        ] {
            let error = compile(&s).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn scalar_payload_can_be_read_before_the_owner_moves() {
        let src = "fn read(a: usize) -> usize {
            let result = checkedAdd(a, 1);
            let n = match &result { Ok(value) => value, Err(_: Overflow) => 0 };
            match move result { Ok(_) => n, Err(_: Overflow) => 0 }
        }";
        compile(src).unwrap();
        let err = compile(&src.replace("match &result", "match move result"))
            .err()
            .unwrap();
        assert!(err.message.contains("moved result"), "{err:?}");
    }
}

#[cfg(test)]
mod borrowed_pairs {
    use crate::compiler::compile;

    #[test]
    fn only_a_live_overlapping_exclusive_borrow_conflicts() {
        for left in ["&", "&mut "] {
            for right in ["&", "&mut "] {
                for first in ["a, _", "_, a"] {
                    for second in ["b, _", "_, b"] {
                        for live in [true, false] {
                            let inspect =
                                "discard match &a { Ok(_) => true, Err(_: Overflow) => false };";
                            let borrow = format!("let ({second}) = {right}pair;");
                            let body = if live {
                                format!("{borrow} {inspect}")
                            } else {
                                format!("{inspect} {borrow}")
                            };
                            let src = format!(
                                "fn check() -> Unit {{
                                let mut pair = (checkedAdd(1,2), checkedAdd(3,4));
                                let ({first}) = {left}pair;
                                {body}
                                discard match &b {{ Ok(_) => true, Err(_: Overflow) => false }};
                                discard move pair;
                            }}"
                            );
                            let result = compile(&src);
                            let overlap = first.starts_with('_') == second.starts_with('_');
                            if live && overlap && (left != "&" || right != "&") {
                                let error = result.err().unwrap();
                                assert!(
                                    error.message.contains("conflicting borrow"),
                                    "{src} {error:?}"
                                );
                            } else {
                                result.unwrap_or_else(|error| panic!("{src} {error:?}"));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn inspection_is_valid_only_on_paths_that_keep_the_pair() {
        let src = "fn check(flag: Bool) -> Unit {
            let pair = (checkedAdd(0, 1), checkedAdd(1, 2));
            let (first, last) = &pair;
            if flag { discard move pair; }
            if !flag {
                discard match &first { Ok(_) => true, Err(_: Overflow) => false };
                discard match &last { Ok(_) => true, Err(_: Overflow) => false };
            }
        }";
        compile(src).unwrap();
        let err = compile(&src.replace("if !flag", "if flag")).err().unwrap();
        assert!(err.message.contains("conflicting borrow"), "{err:?}");
    }
}

#[cfg(test)]
mod causes {
    use crate::compiler::compile;

    #[test]
    fn match_cause_only_an_owned_arm_can_forward_the_error() {
        let source = r#"
            enum Issue { Empty, Bad(usize) }
            type Problem = Issue | Utf8Error;
            fn filter(r: Result<Unit, Problem>) -> Result<Unit, Issue> {
                match move r {
                    Ok(_) => Ok(()),
                    Err(problem) => match move problem {
                        _: Utf8Error => Ok(()),
                        e: Issue => Err(move e),
                    },
                }
            }
        "#;
        compile(source).unwrap();
        for (replacement, reason) in [
            ("match &problem", "borrowed error"),
            ("match problem", "inspect the error"),
        ] {
            let code = source.replace("match move problem", replacement);
            let error = compile(&code).err().unwrap();
            assert!(error.message.contains(reason), "{error:?}");
        }
    }
}

#[cfg(test)]
mod nested_ownership {
    use crate::compiler::compile;

    #[test]
    fn ok_member_preserves_borrows_on_groups_and_nested_results() {
        let group = "type Flag = Bool | u8;
            fn read(result: Result<Flag | Float, Overflow>) -> Bool {
                match &result {
                    Ok(value: Flag) => match &value { b: Bool => b, n: u8 => n == 1u8 },
                    Ok(_) => false, Err(_) => false,
                }
            }";
        let nested = "fn read(result: Result<Result<Bool, ReadError>, Overflow>) -> Bool {
            match &result {
                Ok(value) => match &value { Ok(b) => b, Err(_) => false },
                Err(_) => false,
            }
        }";
        compile(&group.replace("match &value", "match copy value")).unwrap();
        for src in [group, nested] {
            compile(src).unwrap();
            let moved = src.replace("match &value", "match move value");
            compile(&moved.replace("match &result", "match move result")).unwrap();
            for mode in ["&result", "&mut result"] {
                let code = moved.replace(
                    "match &result",
                    &format!(
                        "let mut slot = move result; match {}",
                        mode.replace("result", "slot")
                    ),
                );
                let error = compile(&code).err().unwrap();
                assert!(error.message.contains("already borrowed"), "{error:?}");
            }
        }
    }
}

use crate::{
    aliases::Aliases,
    data::{Errors, ResultShape, Signature, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::TypeName,
};

// Both exits carry the same public error value. Only nested catches
// that distinguish the two effects need to inspect this discriminator.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum InfoExit {
    Panic,
    Raise,
}

impl Effect {
    pub fn raised(self) -> Option<Errors> {
        match self {
            Self::Panic => Some(Errors::PANIC),
            Self::Raise(member) => Some(member),
            _ => None,
        }
    }

    pub fn catch_name(self, aliases: &Aliases) -> String {
        match self {
            Self::Panic => "CatchPanic".into(),
            Self::Raise(member) => format!("Catch<{}>", member.name(aliases)),
            _ => unreachable!("only control effects have catches"),
        }
    }
}

impl Signature {
    pub fn escaping(&self) -> impl Iterator<Item = Effect> + '_ {
        self.needs.iter().copied().filter(|e| e.raised().is_some())
    }

    pub fn same_exits(&self, other: &Self) -> bool {
        self.escaping().all(|effect| other.needs.contains(&effect))
            && other.escaping().all(|effect| self.needs.contains(&effect))
    }

    pub fn can_raise(&self) -> bool {
        self.escaping().next().is_some()
    }

    // Only functions with an escaping effect return an additional tag.
    // The effect set at a call stays distinct from a returned Result.
    pub fn outcome(&self) -> Result<Ty> {
        let Some(success) =
            ResultShape::from_value(self.result).filter(|_| !self.result.owns_resource())
        else {
            return Err(Error::new(
                self.span.clone(),
                "Panic and Raise require a supported return type without resource owners",
            ));
        };
        let errors = self
            .escaping()
            .filter_map(Effect::raised)
            .reduce(Errors::union)
            .unwrap();
        Ok(Ty::Result(success, errors))
    }
}

pub fn effect(aliases: &Aliases, ty: &TypeName) -> Result<Effect> {
    let member = Errors::parse(ty, aliases)?;
    if !member.single() {
        return Err(Error::new(
            ty.span.clone(),
            "expected one error type, a union cannot select a catch",
        ));
    }
    Ok(Effect::Raise(member))
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    fn rejects(src: &str, reason: &str) {
        let error = compile(src).err().unwrap();
        assert!(
            error.message.contains(reason),
            "{error:?} expected {reason}"
        );
    }

    #[test]
    fn trait_exit_catches_require_read_only_handlers_and_arguments() {
        let src = include_str!("../tests/programs/trait-exit-handler.alu");
        rejects(
            &src.replace("handler Positive", "handler Positive(total: &mut usize)")
                .replace("handle (handle", "let mut total = 0; handle (handle")
                .replace("with Positive", "with Positive(&mut total)"),
            "catch requires a read-only validator",
        );
        rejects(
            &src.replace(
                "fn minimum() -> usize { 2 }",
                "fn minimum() -> usize needs Stdout { 2 }",
            )
            .replace(
                "-> Result<Bool, PanicInfo> {",
                "-> Result<Bool, PanicInfo> needs Stdout {",
            )
            .replace("-> Int {", "-> Int needs Stdout {"),
            "catch requires a read-only validator",
        );
        rejects(
            &src.replace(
                "handle (handle r.check(n) with CatchPanic) with Positive",
                "handle r.check(n) with CatchPanic",
            )
            .replace(
                "-> Result<Bool, PanicInfo> {",
                "-> Result<Bool, PanicInfo> needs Limit {",
            )
            .replace(
                "match visit(&rule, argv.len())",
                "match (handle visit(&rule, argv.len()) with Positive)",
            ),
            "install a known handler",
        );
        rejects(
            &src.replace("fn visit", "fn arg() -> usize needs Panic { 1 } fn visit")
                .replace("r.check(n)", "r.check(arg()?)"),
            "arg requires Panic",
        );
        rejects(
            include_str!("../tests/programs/trait-exit-bare.alu"),
            "add `?`",
        );
    }

    #[test]
    fn typed_raise_checks_the_source_forwarder_and_entry_point() {
        let src = include_str!("../tests/programs/raise.alu");
        rejects(
            &src.replace("Unit needs Raise<PatternError> {", "Unit {"),
            "Raise.raise requires Raise<PatternError>",
        );
        rejects(
            &src.replace(
                "Raise<PatternError>, Raise<ConfigError>",
                "Raise<ConfigError>",
            ),
            "checkLength requires Raise<PatternError>",
        );
        rejects(
            &src.replace("checkPattern(n)?", "checkPattern(n)"),
            "add `?`",
        );
        rejects(
            &src.replace("-> Int {", "-> Int needs Raise<ConfigError> {"),
            "use Catch<ConfigError>",
        );
        rejects(
            &src.replace("Catch<ConfigError>", "Catch<ConfigError | PatternError>"),
            "union cannot select",
        );
        rejects(
            &src.replace(
                "Raise.raise(ConfigError.Empty)",
                "Raise.raise(ConfigError.Typo)",
            ),
            "unknown variant ConfigError.Typo",
        );
        let alias = format!(
            "type Alias = PatternError; {}",
            src.replace("Catch<PatternError>", "Catch<Alias>")
        );
        compile(&alias).unwrap();
    }

    #[test]
    fn typed_raise_cannot_abandon_an_owner_or_masquerade_as_a_returned_error() {
        let owned = include_str!("../tests/programs/raise-owned.alu");
        rejects(
            &owned.replace("errdefer Buffer.free(move buffer, alloc);", ""),
            "without Buffer.free",
        );
        rejects(
            "enum Bad { Malformed }
            fn consume<A>(b: Buffer<A>) -> Unit needs Raise<Bad> { Raise.raise(Bad.Malformed) }",
            "without Buffer.free",
        );
        let mixed = include_str!("../tests/programs/raise-mixed.alu");
        for suffix in ["?", "??"] {
            rejects(
                &mixed.replace(
                    "handle validate(argv.len()) with Catch<PatternError>",
                    &format!("validate(argv.len()){suffix}"),
                ),
                "catch it with Catch<PatternError>",
            );
        }
    }

    #[test]
    fn panic_and_raise_do_not_share_a_handler() {
        let src = "fn f() -> Unit needs Raise<PanicInfo> { Raise.raise(PanicInfo(1)) }
            fn g() -> Unit { discard handle f() with CatchPanic; }";
        rejects(src, "requires Catch<PanicInfo>");
        compile(&src.replace("CatchPanic", "Catch<PanicInfo>")).unwrap();
        let both = include_str!("../tests/programs/info-exits.alu");
        compile(both).unwrap();
        rejects(
            &both.replace("with Catch<PanicInfo>", "with CatchPanic"),
            "requires Catch<PanicInfo>",
        );
        rejects(
            &both.replace("with CatchPanic", "with Catch<PanicInfo>"),
            "requires CatchPanic",
        );
    }
}

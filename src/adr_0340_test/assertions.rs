use crate::{
    adr_0058_tooling_defaults::Checked,
    adr_0067_modules::declaration_name,
    data::{Op, Ty},
    diagnostic::Error,
};

pub(super) struct Assertion {
    pub(super) name: String,
    function: usize,
}

pub(super) fn collect(unit: &Checked) -> Result<Vec<Assertion>, String> {
    let program = &unit.program;
    if let Some(main) = program.command {
        return Err(Error::new(
            program.signatures[main].span.clone(),
            "a test suite cannot declare main",
        )
        .render_files(&unit.sources));
    }

    // Inline modules also get separate source ranges, even in the same file.
    let root_end = unit
        .sources
        .files()
        .nth(1)
        .map_or(usize::MAX, |(_, _, start)| start);
    let mut assertions = Vec::new();
    for (function, sig) in program.signatures.iter().enumerate() {
        let name = declaration_name(&sig.name);
        let test = name
            .strip_prefix("test")
            .and_then(|suffix| suffix.as_bytes().first())
            .is_some_and(u8::is_ascii_uppercase);
        if sig.span.start >= root_end || name.contains('.') || !test {
            continue;
        }
        if !sig.params.is_empty()
            || !sig.callbacks.is_empty()
            || !sig.captures.is_empty()
            || sig.policy.is_some()
            || !sig.needs.is_empty()
            || sig.result != Ty::Bool
        {
            return Err(Error::new(
                sig.span.clone(),
                format!("expected fn {name}() -> Bool without effects"),
            )
            .render_files(&unit.sources));
        }
        if !program.aliases.visibility.rust.calls.is_empty()
            && crate::host::reachable(program, function)
                .into_iter()
                .any(|id| {
                    program.bodies[id].blocks.values().any(|block| {
                        block
                            .instructions
                            .iter()
                            .any(|i| matches!(i.op, Op::Rust(..)))
                    })
                })
        {
            return Err(
                Error::new(sig.span.clone(), "interpreted tests cannot call Rust")
                    .render_files(&unit.sources),
            );
        }
        assertions.push(Assertion {
            name: name.to_owned(),
            function,
        });
    }
    Ok(assertions)
}

impl Assertion {
    pub(super) fn evaluate(&self, unit: &Checked) -> Result<(), String> {
        unit.program
            .evaluate_assertion(self.function)
            .map_err(|error| error.render_files(&unit.sources))
    }
}

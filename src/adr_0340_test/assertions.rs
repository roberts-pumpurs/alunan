use crate::{
    adr_0058_tooling_defaults::Checked,
    adr_0067_modules::declaration_name,
    data::{Exit, Ty},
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
        assertions.push(Assertion {
            name: name.to_owned(),
            function,
        });
    }
    Ok(assertions)
}

impl Assertion {
    pub(super) fn evaluate(&self, unit: &Checked) -> Result<(), String> {
        let program = &unit.program;
        let message = match program.evaluate_comptime(self.function, &[]) {
            Ok(0) => "assertion failed",
            Ok(_) => return Ok(()),
            Err(reason) => reason,
        };
        let body = &program.bodies[self.function];
        let returns: Vec<_> = body
            .blocks
            .values()
            .filter(|block| matches!(block.exit, Exit::Return(Some(_))))
            .map(|block| body.sites[block.site].clone())
            .collect();
        let error = if let [site] = returns.as_slice() {
            Error::new(site.clone(), message)
        } else {
            // The interpreter returns a value without identifying the exit taken.
            let header = program.signatures[self.function].span.clone();
            let mut error = Error::new(header, message);
            for site in returns {
                error = error.related(site, "possible return");
            }
            error
        };
        Err(error.render_files(&unit.sources))
    }
}

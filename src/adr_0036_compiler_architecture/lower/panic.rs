use super::*;

impl Builder<'_> {
    // A catch or marker covers just the named call. Arguments are still
    // evaluated in the caller and must account for their own effects.
    pub(super) fn panic_call<'a>(&self, expr: &'a Expr) -> Option<(usize, &'a [Expr])> {
        let Kind::Call(name, args) = &expr.kind else {
            return None;
        };
        if self.callback(name).is_some() {
            return None;
        }
        let function = self
            .signatures
            .iter()
            .position(|s| s.name == *name && s.needs.contains(&Effect::Panic))?;
        Some((function, args))
    }

    pub(super) fn normal_return(&mut self, mut value: LocalId, site: &Span) -> Result<()> {
        if self.function.needs.contains(&Effect::Panic) {
            // A returned Err from ? can have a different success layout.
            if self.ty(value) != self.function.result {
                value = self.emit(self.function.result, Op::Copy(value), site);
            }
            let outcome = crate::adr_0048_panic_recovery::outcome(self.function)?;
            value = self.emit(outcome, Op::Ok(value), site);
        }
        self.exit(Exit::Return(Some(value)), site);
        Ok(())
    }

    pub(super) fn escape_panic(&mut self, error: LocalId, site: &Span) {
        // An attempt handles returned errors only. A panic leaves every
        // active scope in this frame, including the attempt.
        self.cleanup(0, true);
        self.exit(Exit::Return(Some(error)), site);
    }
}

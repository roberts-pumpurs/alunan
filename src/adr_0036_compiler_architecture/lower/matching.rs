use super::*;
use crate::{
    patterns::{self, Case, Test},
    syntax::{Arm, Pattern},
};

impl Builder<'_> {
    pub(super) fn match_expression(
        &mut self,
        input: &Expr,
        arms: &[Arm],
        expected: Option<Ty>,
        span: &Span,
    ) -> Result<LocalId> {
        let value = self.expr(input)?;
        let cases = patterns::coverage(self.ty(value), arms, &self.defs.aliases, span)?;
        let join = self.new_block(span);
        let mut result = None;
        for (i, (case, arm)) in cases.into_iter().zip(arms).enumerate() {
            let next = if i + 1 < arms.len() {
                let next = self.new_block(&arm.span);
                let current = self.new_block(&arm.span);
                let (test, yes, no) = match case {
                    Test::Bool(true) => (value, current, next),
                    Test::Bool(false) => (value, next, current),
                    Test::Result(case, _) => (
                        self.emit(Ty::Bool, Op::IsCase(value, case), &arm.span),
                        current,
                        next,
                    ),
                };
                self.exit(Exit::Branch { test, yes, no }, &arm.span);
                self.current = current;
                next
            } else {
                join
            };
            if let Pattern::Binding(name, _) = &arm.pattern
                && name == "_"
                && let Test::Result(case, Success::Buffer(_)) = case
            {
                match case {
                    Case::Ok(_) => {
                        return Err(Error::new(
                            arm.span.clone(),
                            "cannot discard a buffer owner in Ok(_), bind and release it",
                        ));
                    }
                    Case::Err(e) => {
                        self.emit(Ty::Error(e), Op::Copy(value), &arm.span);
                    }
                }
            }
            if let Pattern::Binding(name, _) = &arm.pattern
                && name != "_"
            {
                super::super::resolve::binding(self.defs, name, &arm.span)?;
                if self.names.contains_key(name) {
                    return Err(Error::new(
                        arm.span.clone(),
                        "pattern shadows an existing binding",
                    ));
                }
                let id = match case {
                    Test::Result(Case::Ok(_), success) => {
                        self.emit(success.ty(), Op::Payload(value), &arm.span)
                    }
                    Test::Bool(_) => unreachable!("Boolean literal has no payload"),
                    Test::Result(Case::Err(e), _) => {
                        self.emit(Ty::Error(e), Op::Copy(value), &arm.span)
                    }
                };
                self.names.insert(name.clone(), (id, false));
            }
            let arm_value = self.expr_with_type(&arm.value, expected)?;
            if let Pattern::Binding(name, _) = &arm.pattern
                && name != "_"
            {
                self.names.remove(name);
            }
            let dest = *result.get_or_insert_with(|| self.local(self.ty(arm_value)));
            if self.ty(dest) != self.ty(arm_value) {
                return Err(Error::new(
                    arm.value.span.clone(),
                    "match arms must produce the same type",
                ));
            }
            self.bind_result(dest, arm_value, &arm.value.span);
            self.exit(Exit::Jump(join), &arm.span);
            self.current = next;
        }
        self.current = join;
        Ok(result.expect("coverage requires at least one arm"))
    }
}

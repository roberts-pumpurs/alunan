use super::*;
use crate::{
    patterns::{self, Case},
    syntax::{Arm, Pattern},
};

impl Builder<'_> {
    pub(super) fn match_result(
        &mut self,
        input: &Expr,
        arms: &[Arm],
        expected: Option<Ty>,
        span: &Span,
    ) -> Result<LocalId> {
        let value = self.expr(input)?;
        let cases = patterns::coverage(self.ty(value), arms, &self.defs.aliases, span)?;
        let Ty::Result(success, _) = self.ty(value) else {
            unreachable!()
        };
        let join = self.new_block(span);
        let mut result = None;
        for (i, (case, arm)) in cases.into_iter().zip(arms).enumerate() {
            let next = if i + 1 < arms.len() {
                let next = self.new_block(&arm.span);
                let test = self.emit(Ty::Bool, Op::IsCase(value, case), &arm.span);
                let yes = self.new_block(&arm.span);
                self.exit(
                    Exit::Branch {
                        test,
                        yes,
                        no: next,
                    },
                    &arm.span,
                );
                self.current = yes;
                next
            } else {
                join
            };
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
                    Case::Ok(_) => self.emit(success.ty(), Op::Payload(value), &arm.span),
                    Case::Err(e) => self.emit(Ty::Error(e), Op::Copy(value), &arm.span),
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
            self.assign(dest, Op::Copy(arm_value), &arm.value.span);
            self.exit(Exit::Jump(join), &arm.span);
            self.current = next;
        }
        self.current = join;
        Ok(result.expect("coverage requires at least one arm"))
    }
}

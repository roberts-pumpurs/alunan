use super::*;
use crate::adr_0035_library_policies::Record;

impl Builder<'_> {
    pub(super) fn append_argument(&mut self, arg: &Expr, expected: Ty) -> Result<LocalId> {
        let (Kind::Borrow(name) | Kind::Name(name)) = &arg.kind else {
            return Err(Error::new(
                arg.span.clone(),
                "expected a borrowed AppendFile",
            ));
        };
        let (id, _) = self.access(name, &arg.span, Access::Exclusive)?;
        if self.ty(id) != expected {
            return Err(self.mismatch(&arg.span, expected, self.ty(id)));
        }
        self.loans.push(Loan {
            place: Place::whole(id),
            access: Access::Exclusive,
            span: arg.span.clone(),
        });
        Ok(id)
    }

    pub(super) fn file_append(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        policy: Record,
        site: &Span,
    ) -> Result<(Ty, Op)> {
        if method != "append" {
            return Err(Error::new(
                site.clone(),
                format!("a borrowed AppendFile permits only append, found `{method}`"),
            ));
        }
        let [data] = args else {
            return Err(Error::new(site.clone(), "append expects one byte view"));
        };
        self.require(&[Effect::FsAppend(policy)], site, "AppendFile.append")?;
        let start = self.loans.len();
        let file = self.append_argument(receiver, Ty::AppendFile(policy))?;
        let bytes = self.argument(data, Ty::Bytes)?;
        self.loans.truncate(start);
        Ok((Ty::WRITE, Op::FileAppend(file, bytes)))
    }
}

use super::*;
use crate::adr_0030_generic_scopes::Policy;
use crate::{adr_0029_scoped_io::append::Operation, stream::Failure};

impl Builder<'_> {
    pub(super) fn directory_argument(&mut self, arg: &Expr, ty: Ty) -> Result<LocalId> {
        let Kind::Name(name) = &arg.kind else {
            return Err(Error::new(
                arg.span.clone(),
                "expected a borrowed AppendDir",
            ));
        };
        let (id, _) = self.lookup(name, &arg.span)?;
        if !matches!((ty,self.ty(id)), (Ty::AppendDir(want),Ty::AppendDir(got)) if want.accepts(got))
        {
            return Err(self.mismatch(&arg.span, ty, self.ty(id)));
        }
        Ok(id)
    }

    fn file_error(&self, family: &str, variant: &str, site: &Span) -> Result<(Errors, Failure)> {
        let aliases = &self.defs.aliases;
        let (errors, index) = aliases.variant(family, variant, site)?;
        if !aliases.leaf(errors) {
            return Err(Error::new(
                site.clone(),
                format!("declare {family}.{variant} as a fieldless error"),
            ));
        }
        Ok((errors, Failure::Variant(errors, index)))
    }

    pub(super) fn open_append(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        policy: Policy,
        site: &Span,
    ) -> Result<(Ty, Op)> {
        if method != "openAppend" || args.len() != 1 {
            return Err(Error::new(
                site.clone(),
                "AppendDir permits only openAppend(path)",
            ));
        }
        self.require(
            &[Effect::File(Operation::Open, policy)],
            site,
            "AppendDir.openAppend",
        )?;
        let dir = self.directory_argument(receiver, Ty::AppendDir(policy))?;
        let path = self.argument(&args[0], Ty::Bytes)?;
        let (errors, denied) = self.file_error("OpenError", "Denied", site)?;
        let ty = Ty::Result(ResultShape::File(policy), errors);
        let Some(record) = self.instance.directory(policy) else {
            return Ok((
                ty,
                Op::Call(
                    Target::Abstract("AppendDir.openAppend".into()),
                    vec![dir, path],
                    None,
                ),
            ));
        };
        let rule = self
            .defs
            .constants
            .get(record, "pattern", site)?
            .expect("PathPolicy declaration");
        Ok((
            ty,
            Op::OpenFile {
                dir,
                path,
                pattern: Some((record, rule)),
                denied,
            },
        ))
    }

    pub(super) fn close_file(&self, args: &[Expr], site: &Span) -> Result<(Ty, Op)> {
        let [
            Expr {
                kind: Kind::Move(name),
                span,
            },
        ] = args
        else {
            return Err(Error::new(
                site.clone(),
                "AppendFile.close requires an explicit move",
            ));
        };
        let (file, _) = self.access(name, span, Access::Exclusive)?;
        let Ty::OwnedFile(policy) = self.ty(file) else {
            return Err(Error::new(
                span.clone(),
                "AppendFile.close requires an owned file",
            ));
        };
        self.require(
            &[Effect::File(Operation::Close, policy)],
            site,
            "AppendFile.close",
        )?;
        let (errors, failed) = self.file_error("CloseError", "Failed", site)?;
        Ok((
            Ty::Result(ResultShape::UNIT, errors),
            Op::CloseFile(file, failed),
        ))
    }

    pub(super) fn append_argument(&mut self, arg: &Expr, expected: Ty) -> Result<LocalId> {
        let (Kind::Borrow(name) | Kind::Name(name)) = &arg.kind else {
            return Err(Error::new(
                arg.span.clone(),
                "expected a borrowed AppendFile",
            ));
        };
        let (id, mutable) = self.access(name, &arg.span, Access::Exclusive)?;
        if matches!(self.ty(id), Ty::OwnedFile(_)) && !matches!(arg.kind, Kind::Borrow(_)) {
            return Err(Error::new(
                arg.span.clone(),
                format!("borrow the owned file with `&mut {name}`"),
            ));
        }
        self.lend_file(id, mutable, name, expected, &arg.span)
    }

    fn lend_file(
        &mut self,
        id: LocalId,
        mutable: bool,
        name: &str,
        expected: Ty,
        site: &Span,
    ) -> Result<LocalId> {
        if !mutable {
            return Err(Error::new(
                site.clone(),
                format!("declare `{name}` with let mut to append"),
            ));
        }
        if !matches!((expected, self.ty(id)), (Ty::AppendFile(want),Ty::AppendFile(got) | Ty::OwnedFile(got)) if want.accepts(got))
        {
            return Err(self.mismatch(site, expected, self.ty(id)));
        }
        self.loans.push(Loan {
            place: Place::whole(id),
            access: Access::Exclusive,
            span: site.clone(),
        });
        if let Ty::OwnedFile(policy) = self.ty(id) {
            Ok(self.emit(Ty::AppendFile(policy), Op::LendFile(id), site))
        } else {
            Ok(id)
        }
    }

    pub(super) fn file_append(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        policy: Policy,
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
        self.require(
            &[Effect::File(Operation::Append, policy)],
            site,
            "AppendFile.append",
        )?;
        let start = self.loans.len();
        let Kind::Name(name) = &receiver.kind else {
            unreachable!()
        };
        let (id, mutable) = self.access(name, &receiver.span, Access::Exclusive)?;
        let file = self.lend_file(id, mutable, name, Ty::AppendFile(policy), &receiver.span)?;
        let bytes = self.argument(data, Ty::Bytes)?;
        self.loans.truncate(start);
        Ok((Ty::WRITE, Op::FileAppend(file, bytes)))
    }
}

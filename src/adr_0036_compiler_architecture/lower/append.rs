use super::*;
use crate::adr_0031_grant_identity::FileScope;
use crate::{adr_0029_scoped_io::append::Operation, stream::Failure};

impl Builder<'_> {
    pub(super) fn grant_scope(
        &mut self,
        directory: &(String, Span),
        handle: &(String, Span),
        grant: &(String, Span),
        body: &[Stmt],
        expected: Option<Ty>,
        site: &Span,
    ) -> Result<LocalId> {
        use crate::adr_0031_grant_identity::{Parameter, Role};
        let (source, _) = self.lookup(&directory.0, &directory.1)?;
        let Ty::AppendDir(mut scope) = self.ty(source) else {
            return Err(Error::new(
                directory.1.clone(),
                "with grant requires an AppendDir supplied by the caller",
            ));
        };
        self.binding(&handle.0, &handle.1)?;
        self.binding(&grant.0, &grant.1)?;
        if self.names.contains_key(&handle.0) || self.callback(&handle.0).is_some() {
            return Err(Error::new(
                handle.1.clone(),
                "grant binding shadows an existing name",
            ));
        }
        if self.file_parameters.iter().any(|p| p.name == grant.0)
            || self.brands.contains(&grant.0)
            || self.defs.aliases.record(&grant.0).is_some()
        {
            return Err(Error::new(grant.1.clone(), "choose a fresh grant identity"));
        }
        let index = self.file_parameters.len();
        self.file_parameters.push(Parameter {
            name: grant.0.clone(),
            role: Role::Grant,
            binding: Some(grant.1.clone()),
        });
        scope.grant = Some(index);
        let id = self.emit(Ty::AppendDir(scope), Op::Copy(source), &handle.1);
        self.names.insert(handle.0.clone(), (id, false));
        let (returned, tail) = self.statements(body, BlockKind::Value(expected))?;
        self.names.remove(&handle.0);
        self.file_parameters[index].name.clear();
        if returned {
            return Ok(self.local(Ty::Never));
        }
        if let Some(value) = tail
            && self.ty(value).file_scopes().any(|p| p.grant == Some(index))
        {
            return Err(Error::new(
                body.last().unwrap().span.clone(),
                format!("grant `{}` cannot leave this scope", grant.0),
            )
            .related(grant.1.clone(), "grant introduced here"));
        }
        self.emit(Ty::Unit, Op::EndGrant(index), site);
        Ok(tail.unwrap_or_else(|| self.emit(Ty::Unit, Op::Constant(0), site)))
    }

    pub(super) fn directory_argument(&mut self, arg: &Expr, ty: Ty) -> Result<LocalId> {
        let Kind::Name(name) = &arg.kind else {
            return Err(Error::new(
                arg.span.clone(),
                "expected a borrowed AppendDir",
            ));
        };
        let (id, _) = self.lookup(name, &arg.span)?;
        if !matches!((ty,self.ty(id)), (Ty::AppendDir(want),Ty::AppendDir(got)) if want.accepts_policy(got))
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

    pub(super) fn open_file(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        policy: FileScope,
        site: &Span,
    ) -> Result<(Ty, Op)> {
        let (directory, operation, open) = if policy.read_only {
            ("ReadDir", Operation::OpenRead, "openRead")
        } else {
            ("AppendDir", Operation::Open, "openAppend")
        };
        if (method != open && method != "openChecked") || args.len() != 1 {
            return Err(Error::new(
                site.clone(),
                format!("expected {open}(path) or openChecked(name)"),
            ));
        }
        self.require(
            &[Effect::File(operation, policy)],
            site,
            &format!("{directory}.{method}"),
        )?;
        let dir = self.directory_argument(receiver, Ty::AppendDir(policy))?;
        let path = self.argument(&args[0], Ty::Bytes)?;
        let (errors, denied) = self.file_error("OpenError", "Denied", site)?;
        let ty = Ty::Result(ResultShape::File(policy), errors);
        let rule = if let Some(id) = self.instance.directory(policy.policy) {
            let record = self.defs.aliases.records.by_id(id);
            let pattern = self
                .defs
                .constants
                .get(record, "pattern", site)?
                .expect("PathPolicy declaration");
            if !policy.read_only && pattern.as_ref() == b"**" {
                return Err(Error::new(
                    site.clone(),
                    "recursive paths require a ReadDir",
                ));
            }
            Some((id, pattern))
        } else {
            None
        };
        let pattern = if method == "openChecked" {
            if rule.is_none() && !self.function.binds_path_policy(policy.policy) {
                return Err(Error::new(
                    site.clone(),
                    "openChecked requires a directory policy bound by PathPolicy",
                ));
            }
            PathCheck::Checked(rule)
        } else {
            PathCheck::Raw(rule)
        };
        Ok((
            ty,
            Op::OpenFile {
                dir,
                path,
                pattern,
                denied,
            },
        ))
    }

    pub(super) fn close_file(
        &mut self,
        class: &str,
        args: &[Expr],
        site: &Span,
    ) -> Result<(Ty, Op)> {
        let [
            Expr {
                kind: Kind::Move(name),
                span,
            },
        ] = args
        else {
            return Err(Error::new(
                site.clone(),
                format!("{class}.close requires an explicit move"),
            ));
        };
        let (file, _) = self.access(name, span, Access::Exclusive)?;
        let Ty::OwnedFile(mut policy) = self.ty(file) else {
            return Err(Error::new(
                span.clone(),
                format!("{class}.close requires an owned file"),
            ));
        };
        if (class == "ReadFile") != policy.read_only {
            return Err(Error::new(
                span.clone(),
                format!("wrong file type for {class}.close"),
            ));
        }
        // Both access modes discharge the same FsClose obligation.
        policy.read_only = false;
        self.require(
            &[Effect::File(Operation::Close, policy)],
            site,
            &format!("{class}.close"),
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
        if !mutable && matches!(self.ty(id), Ty::AppendFile(_)) {
            return Err(Error::new(
                site.clone(),
                "cannot append through a shared file, use match &mut on the result",
            ));
        }
        if !mutable {
            return Err(Error::new(
                site.clone(),
                format!("declare `{name}` with let mut to append"),
            ));
        }
        if !matches!((expected, self.ty(id)), (Ty::AppendFile(want),Ty::AppendFile(got) | Ty::OwnedFile(got)) if want.accepts_policy(got))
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

    pub(super) fn file_transfer(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        policy: FileScope,
        site: &Span,
    ) -> Result<(Ty, Op)> {
        let class = if policy.read_only {
            "ReadFile"
        } else {
            "AppendFile"
        };
        let op = match (policy.read_only, method) {
            (true, "read" | "readAt") => Operation::Read,
            (false, "append" | "appendSome") => Operation::Append,
            (false, "sync") => Operation::Sync,
            _ => {
                let allowed = if policy.read_only {
                    "read or readAt"
                } else {
                    "append, appendSome or sync"
                };
                return Err(Error::new(
                    site.clone(),
                    format!("a borrowed {class} permits only {allowed}, found `{method}`"),
                ));
            }
        };
        self.require(
            &[Effect::File(op, policy)],
            site,
            &format!("{class}.{method}"),
        )?;
        let start = self.loans.len();
        let Kind::Name(name) = &receiver.kind else {
            unreachable!()
        };
        let (id, mutable) = self.access(name, &receiver.span, Access::Exclusive)?;
        let file = self.lend_file(id, mutable, name, Ty::AppendFile(policy), &receiver.span)?;
        let result = match (method, args) {
            ("sync", []) => {
                let (errors, failed) = self.file_error("SyncError", "Failed", site)?;
                (
                    Ty::Result(ResultShape::UNIT, errors),
                    Op::SyncFile(file, failed),
                )
            }
            ("sync", _) => return Err(Error::new(site.clone(), "sync expects no arguments")),
            ("read", [data]) => (
                Ty::READ,
                Op::FileRead(file, None, self.argument(data, Ty::ByteArray)?),
            ),
            ("readAt", [offset, data]) => (
                Ty::Result(ResultShape::USIZE, Errors::READ.union(Errors::OVERFLOW)),
                Op::FileRead(
                    file,
                    Some(self.expect(offset, Ty::Usize)?),
                    self.argument(data, Ty::ByteArray)?,
                ),
            ),
            ("readAt", _) => {
                return Err(Error::new(
                    site.clone(),
                    "readAt expects an offset and a mutable byte view",
                ));
            }
            ("appendSome", [data]) => (
                Ty::Result(ResultShape::USIZE, Errors::WRITE),
                Op::FileAppendSome(file, self.argument(data, Ty::Bytes)?),
            ),
            ("append", [data]) => (
                Ty::WRITE,
                Op::FileAppend(file, self.argument(data, Ty::Bytes)?),
            ),
            _ => {
                return Err(Error::new(
                    site.clone(),
                    format!("{method} expects one byte view"),
                ));
            }
        };
        self.loans.truncate(start);
        Ok(result)
    }
}

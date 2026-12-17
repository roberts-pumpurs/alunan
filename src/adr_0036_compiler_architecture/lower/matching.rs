use super::*;
use crate::{
    patterns::{self, Case, Test},
    syntax::{Arm, LetElse, Pattern},
};

mod integers;

enum MatchUse<'a> {
    Value(Option<Ty>),
    LetElse(&'a str),
}

impl Builder<'_> {
    fn borrowed_payload(
        &mut self,
        record: crate::adr_0035_library_policies::Record,
        exclusive: bool,
        projection: Op,
        span: &Span,
    ) -> LocalId {
        let writes = if exclusive {
            self.defs.aliases.writes.intern((0..record.width).collect())
        } else {
            None
        };
        self.emit(Ty::SelfRef(record, writes), projection, span)
    }

    pub(super) fn let_else(&mut self, binding: &LetElse) -> Result<LocalId> {
        let input = &binding.input;
        match &input.kind {
            Kind::Call(..) | Kind::PolicyCall(..) | Kind::Method(..) | Kind::Move(_) => {}
            Kind::Try(_, site) => {
                return Err(Error::new(
                    site.clone(),
                    "`?` forwards the error before let-else can match it",
                ));
            }
            _ => {
                return Err(Error::new(
                    input.span.clone(),
                    "let-else expects a call or `move name`, bind other expressions separately",
                ));
            }
        }
        let pattern = &binding.arms[0];
        let value = if let Some(ty) = &binding.ty {
            let expected = self.annotation(ty)?;
            let value = self.expr_with_type(input, Some(expected))?;
            if self.ty(value) != expected {
                return Err(self.mismatch(&ty.span, expected, self.ty(value)));
            }
            value
        } else {
            self.expr(input)?
        };
        match (pattern.variant.as_deref(), self.ty(value)) {
            (Some("Ok"), Ty::Result(ResultShape::Recovery(record, _), errors))
                if !errors.owns() =>
            {
                let owner = Ty::Record(record).name(&self.defs.aliases);
                return Err(Error::new(
                    pattern.span.clone(),
                    format!("cannot discard {owner}, use match with Err((pending, reason))"),
                ));
            }
            (Some("Ok"), Ty::Result(..)) | (Some("Some"), Ty::Optional(_)) => {}
            _ => {
                return Err(Error::new(
                    pattern.span.clone(),
                    "let-else requires Ok(name) for Result or Some(name) for Option",
                ));
            }
        }
        self.match_arms(
            value,
            None,
            &binding.arms,
            MatchUse::LetElse(binding.name()),
            &pattern.span,
        )
    }

    fn borrow_match_input(
        &mut self,
        name: &str,
        mode: Access,
        span: &Span,
    ) -> Result<(LocalId, Place)> {
        let exclusive = mode == Access::Exclusive;
        let (id, mutable) = self.binding_info(name, span)?;
        let (id, place) = if self.ty(id) == Ty::ResultRef {
            let loan = self.held.get(id).unwrap();
            if exclusive && loan.access != mode {
                return Err(
                    Error::new(span.clone(), "cannot borrow a shared result exclusively")
                        .related(loan.span.clone(), "shared borrow starts here"),
                );
            }
            let place = loan.place;
            crate::ownership::check(&self.loans, place, mode, name, span)?;
            let Ty::ResultPair(parts) = self.ty(place.local) else {
                unreachable!()
            };
            let index = place.field.unwrap();
            let part = self.emit(parts.types()[index], Op::Part(id, index), span);
            (part, place)
        } else {
            let place = Place::whole(id);
            crate::ownership::check(&self.loans, place, mode, name, span)?;
            if exclusive && !mutable {
                return Err(Error::new(
                    span.clone(),
                    format!("declare `{name}` with let mut to borrow it exclusively"),
                ));
            }
            (id, place)
        };
        if self.ty(id).rust_owner().is_some() {
            return Err(Error::new(
                span.clone(),
                "use match move to acquire an opaque Rust owner",
            ));
        }
        Ok((id, place))
    }

    pub(super) fn match_expression(
        &mut self,
        input: &Expr,
        arms: &[Arm],
        expected: Option<Ty>,
        span: &Span,
    ) -> Result<LocalId> {
        let depth = self.loans.len();
        let borrow = match &input.kind {
            Kind::Shared(name) => Some((name, Access::Shared)),
            Kind::Borrow(name) => Some((name, Access::Exclusive)),
            _ => None,
        };
        let value = if let Some((name, mode)) = borrow {
            let (id, place) = self.borrow_match_input(name, mode, &input.span)?;
            let exclusive = mode == Access::Exclusive;
            let error = matches!(self.ty(id), Ty::Error(_) | Ty::BorrowedError(_));
            if !error && !matches!(self.ty(id), Ty::Result(..) | Ty::Optional(_) | Ty::Union(_)) {
                return Err(Error::new(
                    input.span.clone(),
                    "borrowed match expects a Result, Option, union or error",
                ));
            }
            if exclusive || error || matches!(self.ty(id), Ty::Union(_)) {
                self.emit(Ty::Unit, Op::CheckLive(id), &input.span);
            }
            self.loans.push(Loan {
                place,
                access: mode,
                span: input.span.clone(),
            });
            id
        } else {
            self.expr(input)?
        };
        let result = self.match_arms(
            value,
            borrow.map(|(_, access)| access),
            arms,
            MatchUse::Value(expected),
            span,
        )?;
        self.loans.truncate(depth);
        Ok(result)
    }

    fn end_pattern(
        &mut self,
        bindings: &[crate::syntax::BoundName],
        tail: Option<LocalId>,
        site: &Span,
    ) -> Result<()> {
        for (name, _) in bindings.iter().filter(|(n, _)| n != "_") {
            let (owner, _) = self.names.remove(name).unwrap();
            if let Some(value) = tail {
                self.check_selected_scope(value, owner, site)?;
            }
        }
        Ok(())
    }

    pub(super) fn then_branch(
        &mut self,
        branch: &Branch,
        yes: BlockId,
        no: BlockId,
        kind: BlockKind,
    ) -> Result<(bool, Option<LocalId>)> {
        match branch {
            Branch::Bool(test, body) => {
                self.branch(test, yes, no)?;
                self.current = yes;
                self.statements(body, kind)
            }
            Branch::Let {
                name,
                input,
                guard,
                arm,
            } => {
                let (value, _) = self.borrow_match_input(name, Access::Shared, input)?;
                let case = patterns::if_pattern(self.ty(value), arm, &self.defs.aliases, input)?;
                let op = match case {
                    Test::Result(tag, _) => Op::IsCase(value, tag),
                    Test::Some(_) => Op::IsSome(value),
                    _ => unreachable!(),
                };
                let test = self.emit(Ty::Bool, op, &arm.span);
                self.exit(Exit::Branch { test, yes, no }, &arm.span);
                self.current = yes;
                let depth = self.loans.len();
                let bindings = self.bind_pattern(value, Some(Access::Shared), case, arm)?;
                if let Some(guard) = guard {
                    let body = self.new_block(&guard.span);
                    self.branch(guard, body, no)?;
                    self.current = body;
                }
                let (returned, tail) = self.statements(&arm.body, kind)?;
                let site = arm.body.last().map_or(&arm.span, |s| &s.span);
                self.end_pattern(bindings, tail, site)?;
                self.loans.truncate(depth);
                Ok((returned, tail))
            }
        }
    }

    fn match_arms(
        &mut self,
        value: LocalId,
        borrow: Option<Access>,
        arms: &[Arm],
        usage: MatchUse<'_>,
        span: &Span,
    ) -> Result<LocalId> {
        let ty = self.ty(value);
        let cases = if let Some(domain) = integers::Domain::of(ty) {
            domain.coverage(arms, &self.defs.aliases, span, &mut self.match_gaps)?
        } else {
            patterns::coverage(ty, arms, &self.defs.aliases, span)?
        };
        let join = self.new_block(span);
        let mut result = None;
        for (i, (case, arm)) in cases.into_iter().zip(arms).enumerate() {
            let next = if i + 1 < arms.len() {
                let next = self.new_block(&arm.span);
                let current = match usage {
                    MatchUse::Value(_) => self.new_block(&arm.span),
                    MatchUse::LetElse(_) => join,
                };
                let (test, yes, no) = match case {
                    Test::Member(s) => (
                        self.emit(Ty::Bool, Op::IsMember(value, s), &arm.span),
                        current,
                        next,
                    ),
                    Test::Some(_) => (
                        self.emit(Ty::Bool, Op::IsSome(value), &arm.span),
                        current,
                        next,
                    ),
                    Test::None => (
                        self.emit(Ty::Bool, Op::IsSome(value), &arm.span),
                        next,
                        current,
                    ),
                    Test::Range(low, high) => {
                        let upper = self.new_block(&arm.span);
                        let lower = self.emit(ty, Op::Constant(low), &arm.span);
                        let test =
                            self.emit(Ty::Bool, Op::Binary(Binary::Ge, value, lower), &arm.span);
                        self.exit(
                            Exit::Branch {
                                test,
                                yes: upper,
                                no: next,
                            },
                            &arm.span,
                        );
                        self.current = upper;
                        let end = self.emit(ty, Op::Constant(high), &arm.span);
                        (
                            self.emit(Ty::Bool, Op::Binary(Binary::Le, value, end), &arm.span),
                            current,
                            next,
                        )
                    }
                    Test::Wildcard => unreachable!("coverage requires a final wildcard"),
                    Test::Compare(op, n) => {
                        let literal = self.emit(ty, Op::Constant(n), &arm.span);
                        (
                            self.emit(Ty::Bool, Op::Binary(op, value, literal), &arm.span),
                            current,
                            next,
                        )
                    }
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
            let arm_depth = self.loans.len();
            let bindings = self.bind_pattern(value, borrow, case, arm)?;
            let site = arm.body.last().map_or(&arm.span, |s| &s.span);
            let expected = match usage {
                MatchUse::Value(expected) => expected,
                MatchUse::LetElse(name) => {
                    if i == 0 {
                        result = Some(self.names.remove(name).unwrap().0);
                    } else if !self.statements(&arm.body, BlockKind::Value(None))?.0 {
                        return Err(Error::new(
                            site.clone(),
                            "let-else failure block must diverge, this path falls through",
                        )
                        .related(span.clone(), format!("`{name}` would be unbound")));
                    }
                    self.current = next;
                    continue;
                }
            };
            let (returned, tail) = self.statements(&arm.body, BlockKind::Value(expected))?;
            self.end_pattern(bindings, tail, site)?;
            self.loans.truncate(arm_depth);
            if returned {
                self.current = next;
                continue;
            }
            let arm_value = tail.unwrap_or_else(|| self.emit(Ty::Unit, Op::Constant(0), site));
            let dest = *result.get_or_insert_with(|| self.local(self.ty(arm_value)));
            self.check_branch_type(
                dest,
                arm_value,
                site,
                "match arms must produce the same type",
            )?;
            self.bind_result(dest, arm_value, site);
            self.exit(Exit::Jump(join), &arm.span);
            self.current = next;
        }
        self.current = join;
        Ok(result.unwrap_or_else(|| {
            self.exit(Exit::Diverge, span);
            self.local(Ty::Never)
        }))
    }

    fn bind_pattern<'a>(
        &mut self,
        value: LocalId,
        borrow: Option<Access>,
        case: Test,
        arm: &'a Arm,
    ) -> Result<&'a [crate::syntax::BoundName]> {
        let exclusive = borrow == Some(Access::Exclusive);
        let bindings: &[crate::syntax::BoundName] = match &arm.pattern {
            Pattern::Binding(name, _) => std::slice::from_ref(name),
            Pattern::Variant(_, _, names) => names,
            Pattern::Pair(names) => names,
            _ => &[],
        };
        let error_type = if borrow.is_some() {
            Ty::BorrowedError
        } else {
            Ty::Error
        };
        // Consume an owned Result once before projecting several
        // error fields. A borrowed arm keeps the original owner.
        let mut input = value;
        let mut retry = None;
        if let Test::Result(case, Some(shape @ ResultShape::Recovery(record, _))) = case {
            if borrow.is_none()
                && case.binds_owner()
                && let Ty::Buffer(storage) = shape.ty()
                && bindings.first().is_none_or(|(name, _)| name == "_")
            {
                return Err(Error::new(
                    arm.span.clone(),
                    format!(
                        "cannot discard the returned {}, bind and release or transfer it",
                        storage.name()
                    ),
                ));
            }
            match case {
                Case::Ok(_)
                    if borrow.is_none() && bindings.first().is_none_or(|(name, _)| name == "_") =>
                {
                    self.emit(shape.ty(), Op::Payload(value), &arm.span);
                }
                Case::Err(e) if e.owns() => {
                    if borrow.is_none() || bindings[0].0 != "_" {
                        return Err(Error::new(
                            arm.span.clone(),
                            "match FinishError.Cleanup and FinishError.Both explicitly to preserve the retry handle",
                        ));
                    }
                }
                Case::Err(_) if borrow.is_none() && bindings[0].0 == "_" => {
                    return Err(Error::new(
                        arm.span.clone(),
                        "cannot discard the cleanup owner, bind and release or transfer it",
                    ));
                }
                Case::Wrapped(c) => {
                    if let Some(reason) = c.payload.second {
                        if borrow.is_some() && bindings[1].0 != "_" {
                            return Err(Error::new(
                                arm.span.clone(),
                                "use match move to take the retry pair, or inspect only the first field with _ for the second",
                            ));
                        }
                        if borrow.is_none() && bindings[1].0 == "_" {
                            return Err(Error::new(
                                arm.span.clone(),
                                "cannot discard the retry pair, bind it and release or transfer the cleanup owner",
                            ));
                        }
                        retry = Some(Ty::RecoveryPair(record, reason));
                    } else {
                        // Work failed but cleanup succeeded. No handle survives.
                        input = self.emit(error_type(c.member), Op::Copy(value), &arm.span);
                    }
                }
                _ => {}
            }
        }
        if let Test::Result(
            case,
            Some(
                ResultShape::RustOwner(_)
                | ResultShape::Buffer(_)
                | ResultShape::Record(_)
                | ResultShape::File(_),
            ),
        ) = case
            && self.ty(value).owns_resource()
        {
            let ignored = bindings.iter().all(|(n, _)| n == "_");
            match case {
                Case::Ok(_) if ignored && borrow.is_none() && bindings.len() == 1 => {
                    return Err(Error::new(
                        arm.span.clone(),
                        if self.ty(value).rust_owner().is_some() {
                            "cannot discard a Rust owner in Ok(_), bind and release it"
                        } else if self.ty(value).file_result() {
                            "cannot discard an opened file in Ok(_), bind and close or transfer it"
                        } else if self.ty(value).record_result() {
                            "cannot discard an owned struct in Ok(_), bind and release or transfer it"
                        } else {
                            "cannot discard a buffer owner in Ok(_), bind and release it"
                        },
                    ));
                }
                Case::Wrapped(_) if case.binds_owner() => {
                    if bindings[0].0 == "_" && borrow.is_none() {
                        return Err(Error::new(
                            arm.span.clone(),
                            "cannot discard the cleanup owner, bind and release or transfer it",
                        ));
                    }
                }
                Case::Err(e) if e.owns() => {
                    if borrow.is_none() || !ignored {
                        return Err(Error::new(
                            arm.span.clone(),
                            "match FinishError.Cleanup(value, error) explicitly to preserve the owner",
                        ));
                    }
                }
                Case::Wrapped(c) => {
                    input = self.emit(error_type(c.member), Op::Copy(value), &arm.span);
                }
                Case::Io(io) if borrow.is_none() => {
                    self.emit(Ty::Error(io.member()), Op::Copy(value), &arm.span);
                }
                Case::Err(e) | Case::Variant(e, _) if ignored && borrow.is_none() => {
                    self.emit(Ty::Error(e), Op::Copy(value), &arm.span);
                }
                _ => {}
            }
        }
        // Project the whole success once. Both bindings refer to the
        // same payload, including when a borrowed arm updates it.
        let fields = if let (
            Test::Result(Case::Ok(_), Some(ResultShape::Record(r))),
            Pattern::Pair(names),
        ) = (case, &arm.pattern)
        {
            self.check_pair_names(names, &arm.span)?;
            let pair = if borrow.is_some() {
                self.borrowed_payload(r, exclusive, Op::Payload(value), &arm.span)
            } else {
                self.emit(Ty::Record(r), Op::Payload(value), &arm.span)
            };
            self.split_storage_pair(
                pair,
                names,
                borrow.map(|access| (access, exclusive)),
                &arm.span,
            )?;
            &[][..]
        } else {
            bindings
        };
        // Read the non-owning field before transferring the owner.
        for offset in 0..fields.len() {
            let index = if retry.is_some() {
                offset
            } else {
                fields.len() - 1 - offset
            };
            let (name, _) = &fields[index];
            if name == "_" {
                continue;
            }
            self.binding(name, &arm.span)?;
            if self.names.contains_key(name) || self.callback(name).is_some() {
                return Err(Error::new(
                    arm.span.clone(),
                    "pattern shadows an existing binding",
                ));
            }
            let id = match case {
                Test::Result(case, Some(ResultShape::File(scope)))
                    if borrow.is_some() && index == 0 && case.binds_owner() =>
                {
                    self.emit(Ty::AppendFile(scope), Op::LendFile(value), &arm.span)
                }
                Test::Result(case, Some(success))
                    if borrow.is_some()
                        && index == 0
                        && case.binds_owner()
                        && self.ty(value).buffer_result() =>
                {
                    let id = self.local(success.ty());
                    self.body.borrowed_buffers.insert(id, value);
                    if !exclusive {
                        self.emit(Ty::Unit, Op::CheckLive(id), &arm.span);
                    }
                    id
                }
                Test::Result(Case::Err(e), Some(ResultShape::Recovery(r, _)))
                    if bindings.len() == 1 =>
                {
                    if borrow.is_some() {
                        return Err(Error::new(
                            arm.span.clone(),
                            "borrow the cleanup fields with Err((owner, error))",
                        ));
                    }
                    self.emit(Ty::RecoveryPair(r, e), Op::Take(value), &arm.span)
                }
                Test::Result(Case::Err(e), Some(ResultShape::Recovery(..))) if index == 1 => {
                    self.emit(error_type(e), Op::UnwrapError(value, index), &arm.span)
                }
                Test::Result(Case::Err(_), Some(ResultShape::Recovery(r, _)))
                    if borrow.is_none() =>
                {
                    self.emit(Ty::Record(r), Op::UnwrapError(value, index), &arm.span)
                }
                Test::Result(
                    Case::Ok(_),
                    Some(ResultShape::Recovery(_, RecoveryValue::Scalar(scalar))),
                ) if borrow.is_some() => self.emit(scalar.ty(), Op::ReadSuccess(value), &arm.span),
                Test::Result(c, Some(shape))
                    if borrow.is_some()
                        && index == 0
                        && let Some(r) = c.record_owner(shape) =>
                {
                    let projection = if matches!(c, Case::Ok(_)) {
                        Op::Payload(value)
                    } else {
                        Op::UnwrapError(value, 0)
                    };
                    self.borrowed_payload(r, exclusive, projection, &arm.span)
                }
                Test::Result(Case::Ok(_), Some(ResultShape::Payload(member))) => {
                    self.emit(error_type(member), Op::Payload(value), &arm.span)
                }
                Test::Result(Case::Ok(_), success) => {
                    self.emit(success.unwrap().ty(), Op::Payload(value), &arm.span)
                }
                Test::Member(s) if matches!(s.shape(), ResultShape::Union(_)) => {
                    self.emit(s.shape().ty(), Op::Copy(value), &arm.span)
                }
                Test::Member(s) | Test::Result(Case::OkMember(s), _) => {
                    self.emit(s.shape().ty(), Op::Payload(value), &arm.span)
                }
                Test::Some(ty) => self.emit(ty, Op::Payload(value), &arm.span),
                Test::None
                | Test::Compare(..)
                | Test::Range(..)
                | Test::Wildcard
                | Test::Bool(_)
                | Test::Result(Case::Variant(..) | Case::Io(_), _) => {
                    unreachable!("literal pattern has no binding")
                }
                Test::Result(Case::Wrapped(_), _)
                    if index == 1
                        && let Some(pair) = retry =>
                {
                    self.emit(pair, Op::UnwrapError(input, index), &arm.span)
                }
                Test::Result(Case::Wrapped(c), success) => {
                    let ty = match c.payload.field(index) {
                        recover::Field::Error(e) => error_type(e),
                        recover::Field::Value(set) => set.shape().ty(),
                        recover::Field::Record(record) if borrow.is_some() => {
                            Ty::SelfRef(record, None)
                        }
                        recover::Field::Record(record) => Ty::Record(record),
                        recover::Field::Owner(_) => success.unwrap().ty(),
                    };
                    self.emit(ty, Op::UnwrapError(input, index), &arm.span)
                }
                Test::Result(Case::Err(e), _) => {
                    self.emit(error_type(e), Op::Copy(value), &arm.span)
                }
            };
            // A scalar can be read by value. A nested aggregate stays
            // borrowed even when its native representation fits in a word.
            if borrow.is_some() && matches!(self.ty(id), Ty::Union(_) | Ty::Result(..)) {
                self.loans.push(Loan {
                    place: Place::whole(id),
                    access: Access::Shared,
                    span: arm.span.clone(),
                });
            }
            let mutable = exclusive
                && matches!(
                    self.ty(id),
                    Ty::Buffer(_) | Ty::SelfRef(..) | Ty::AppendFile(_)
                );
            self.names.insert(name.clone(), (id, mutable));
        }
        self.pattern_sites(bindings);
        Ok(bindings)
    }
}

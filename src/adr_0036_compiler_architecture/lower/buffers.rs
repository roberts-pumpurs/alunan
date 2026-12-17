use super::{
    Access, Builder, Effect, Error, Errors, Expr, FieldAllocator, Kind, Loan, LocalId, Op, Result,
    ResultShape, Span, Ty,
};
use crate::{
    data::{Exit, Place, Storage, View},
    defer::{Action, Release, Timing},
};

pub(super) enum Resource {
    Allocator,
    Buffer,
}

impl Builder<'_> {
    pub(super) fn moving_buffer(&self, expr: &Expr) -> Result<LocalId> {
        let Kind::Move(name) = &expr.kind else {
            return Err(Error::new(
                expr.span.clone(),
                "use move to transfer an owned Buffer or String",
            ));
        };
        let (id, _) = self.access(name, &expr.span, Access::Exclusive)?;
        if !matches!(self.ty(id), Ty::Buffer(_)) {
            return Err(Error::new(expr.span.clone(), "expected a buffer owner"));
        }
        self.check_reserved(id, &expr.span)?;
        Ok(id)
    }

    pub(super) fn check_reserved(&self, id: LocalId, span: &Span) -> Result<()> {
        if let Some(release) = self
            .releases
            .iter()
            .find(|r| r.owner == id && r.timing == Timing::Always)
        {
            return Err(Error::new(span.clone(), "owner already reserved by defer")
                .related(release.span.clone(), "scheduled release"));
        }
        Ok(())
    }

    pub(super) fn initialize_buffer(
        &mut self,
        ty: &crate::syntax::TypeName,
        init: &Expr,
    ) -> Result<LocalId> {
        let storage = Storage::resolve(ty, &self.brands)?;
        let id = self.expr_with_type(init, Some(Ty::Buffer(storage)))?;
        if self.ty(id) != Ty::Buffer(storage) {
            return Err(Error::new(
                init.span.clone(),
                format!(
                    "expected an owned {} with the declared allocator identity",
                    storage.name()
                ),
            ));
        }
        Ok(id)
    }

    pub(super) fn resource(&mut self, arg: &Expr, expected: Resource) -> Result<(LocalId, usize)> {
        let name = match &arg.kind {
            Kind::Borrow(name) | Kind::Name(name) => name,
            _ => {
                return Err(Error::new(
                    arg.span.clone(),
                    "expected a mutable resource argument",
                ));
            }
        };
        let (id, mutable) = self.access(name, &arg.span, Access::Exclusive)?;
        let brand = match (self.ty(id), expected) {
            (Ty::Allocator(i), Resource::Allocator) => i,
            (Ty::Buffer(i), Resource::Buffer) if mutable => {
                if matches!(arg.kind, Kind::Name(_))
                    && !self
                        .function
                        .params
                        .iter()
                        .enumerate()
                        .any(|(i, (n, _))| n == name && !self.function.owners.contains_key(&i))
                    && !self.function.captures.iter().any(|(n, _)| n == name)
                {
                    return Err(Error::new(
                        arg.span.clone(),
                        "borrow the buffer with `&mut`",
                    ));
                }
                i.brand
            }
            (_, Resource::Allocator) => {
                return Err(Error::new(
                    arg.span.clone(),
                    "expected an explicit allocator argument",
                ));
            }
            _ => return Err(Error::new(arg.span.clone(), "expected a mutable buffer")),
        };
        self.loans.push(Loan {
            place: Place::whole(id),
            access: Access::Exclusive,
            span: arg.span.clone(),
        });
        Ok((id, brand))
    }

    fn swap_operand(&mut self, owner: &str, arg: &Expr) -> Result<(Place, FieldAllocator)> {
        let (place, brand, view) =
            if let Some((place, view)) = self.storage_field(arg, Access::Exclusive, true)? {
                let root = self.held.root(place.local);
                self.loans.push(Loan {
                    place: Place {
                        local: root,
                        ..place
                    },
                    access: Access::Exclusive,
                    span: arg.span.clone(),
                });
                (place, self.field_allocator(place), view)
            } else {
                let (id, brand) = self.resource(arg, Resource::Buffer)?;
                (
                    Place::whole(id),
                    FieldAllocator::Named(brand),
                    self.ty(id).storage().unwrap().view,
                )
            };
        if view.owner_name() != owner {
            return Err(Error::new(
                arg.span.clone(),
                format!("{owner}.swap expects two mutable {owner} values"),
            ));
        }
        Ok((place, brand))
    }

    pub(super) fn swap_storage(
        &mut self,
        owner: &str,
        args: &[Expr],
        site: &Span,
    ) -> Result<(Ty, Op)> {
        let [left, right] = args else {
            return Err(Error::new(
                site.clone(),
                format!("{owner}.swap expects two mutable {owner} values"),
            ));
        };
        let start = self.loans.len();
        let (a, first) = self.swap_operand(owner, left)?;
        let (b, second) = self.swap_operand(owner, right)?;
        self.loans.truncate(start);
        if first != second {
            let message = match (first, second) {
                (FieldAllocator::Named(i), FieldAllocator::Named(j)) => format!(
                    "allocator identity mismatch: expected {}, found {}",
                    self.brands[i], self.brands[j]
                ),
                _ => "swap requires the same named allocator identity on both inputs".to_owned(),
            };
            return Err(Error::new(right.span.clone(), message)
                .related(left.span.clone(), "first swap operand"));
        }
        Ok((Ty::Unit, Op::Swap([a, b])))
    }

    fn allocator_for(&mut self, brand: usize, arg: &Expr, owner: &Span) -> Result<LocalId> {
        let (id, actual) = self.resource(arg, Resource::Allocator)?;
        if actual != brand {
            let names = &self.brands;
            return Err(Error::new(
                arg.span.clone(),
                format!(
                    "allocator identity mismatch: expected {}, found {}",
                    names[brand], names[actual]
                ),
            )
            .related(owner.clone(), "buffer belongs to this allocator identity"));
        }
        Ok(id)
    }

    pub(super) fn concat(&mut self, args: &[Expr], span: &Span) -> Result<(Ty, Op)> {
        let [parts, allocator] = args else {
            return Err(Error::new(
                span.clone(),
                "String.concat expects &[&str] and an allocator",
            ));
        };
        let parts = self.expect(parts, Ty::TextParts)?;
        let start = self.loans.len();
        let (allocator, brand) = self.resource(allocator, Resource::Allocator)?;
        self.loans.truncate(start);
        self.require(&[Effect::Alloc(Some(brand))], span, "String.concat")?;
        let owner = Storage {
            brand,
            view: View::Text,
        };
        Ok((
            Ty::Result(ResultShape::Buffer(owner), Errors::MEMORY),
            Op::Concat(parts, allocator),
        ))
    }

    fn append_field(&self, dest: &Expr, explicit: bool) -> Result<Option<(Place, View)>> {
        if let Kind::Deref(reference) = &dest.kind
            && let (Kind::Borrow(name), true) | (Kind::Name(name), false) =
                (&reference.kind, explicit)
            && let Some(&(id, _)) = self.names.get(name)
            && let Ty::SelectedStorage(view, mode) = self.ty(id)
        {
            if mode != Access::Exclusive {
                return Err(Error::new(
                    dest.span.clone(),
                    "cannot write through a shared field reference",
                ));
            }
            self.access(name, &dest.span, Access::Exclusive)?;
            return Ok(Some((Place::whole(id), view)));
        }
        self.storage_field(dest, Access::Exclusive, explicit)
    }

    pub(super) fn append(
        &mut self,
        receiver: Option<&Expr>,
        name: &str,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let (dest, part, alloc) = match (receiver, name, args) {
            (Some(dest), "appendGrowing", [part, a]) | (None, "appendGrowing", [dest, part, a]) => {
                (dest, part, Some(a))
            }
            (Some(dest), "appendWithinCapacity", [part])
            | (None, "appendWithinCapacity", [dest, part]) => (dest, part, None),
            _ => {
                let message = match (receiver.is_some(), name) {
                    (true, "appendGrowing") => "appendGrowing expects &str and an allocator",
                    (true, _) => "appendWithinCapacity expects &str",
                    (false, "appendGrowing") => {
                        "appendGrowing expects a buffer, bytes and an allocator"
                    }
                    (false, _) => "appendWithinCapacity expects a buffer and bytes",
                };
                return Err(Error::new(span.clone(), message));
            }
        };
        let start = self.loans.len();
        let field = self.append_field(dest, receiver.is_none())?;
        let (buffer, brand, part_type) = if let Some((place, view)) = field {
            let brand = match self.field_allocator(place) {
                FieldAllocator::Named(id) => Some(id),
                FieldAllocator::Hidden(..) => None,
            };
            if receiver.is_some() != (view == View::Text) {
                return Err(Error::new(
                    dest.span.clone(),
                    "use a String method for text and a buffer function for bytes",
                ));
            }
            self.loans.push(Loan {
                place: Place {
                    local: self.held.root(place.local),
                    ..place
                },
                access: Access::Exclusive,
                span: dest.span.clone(),
            });
            (place, brand, view.ty())
        } else if receiver.is_some() {
            let Kind::Name(local) = &dest.kind else {
                return Err(Error::new(
                    dest.span.clone(),
                    "append requires a mutable String binding",
                ));
            };
            let (id, mutable) = self.access(local, &dest.span, Access::Exclusive)?;
            let Ty::Buffer(Storage {
                brand,
                view: View::Text,
            }) = self.ty(id)
            else {
                return Err(Error::new(
                    dest.span.clone(),
                    "expected a String for this method",
                ));
            };
            if !mutable {
                return Err(Error::new(
                    dest.span.clone(),
                    "append requires a mutable String",
                ));
            }
            self.loans.push(Loan {
                place: Place::whole(id),
                access: Access::Exclusive,
                span: dest.span.clone(),
            });
            (Place::whole(id), Some(brand), Ty::Text)
        } else {
            let (id, brand) = self.resource(dest, Resource::Buffer)?;
            if self.ty(id).storage().unwrap().view != View::Bytes {
                return Err(Error::new(
                    dest.span.clone(),
                    format!("raw writes require a Buffer, use message.{name} with &str"),
                ));
            }
            (Place::whole(id), Some(brand), Ty::Bytes)
        };
        let bytes = self.argument(part, part_type)?;
        let (allocator, errors) = if let Some(arg) = alloc {
            let brand = brand.ok_or_else(|| {
                Error::new(
                    dest.span.clone(),
                    "growth requires a named allocator identity on the struct permission",
                )
            })?;
            let allocator = self.allocator_for(brand, arg, &dest.span)?;
            self.require(
                &[Effect::Alloc(Some(brand)), Effect::Free(Some(brand))],
                span,
                name,
            )?;
            (Some(allocator), Errors::MEMORY)
        } else {
            (None, Errors::FULL)
        };
        self.loans.truncate(start);
        Ok((
            Ty::Result(ResultShape::UNIT, errors),
            Op::Append {
                buffer,
                bytes,
                allocator,
            },
        ))
    }

    pub(super) fn release(&mut self, expr: &Expr, timing: Timing) -> Result<Release> {
        if let Kind::Method(receiver, member, args) = &expr.kind
            && let Some(release) = self.rust_release(receiver, member, args, timing, &expr.span)?
        {
            return Ok(release);
        }
        let invalid = || {
            let form = match &expr.kind {
                Kind::Call(_, args) | Kind::Method(_, _, args) if args.len() == 3 => {
                    "release(move record, left, right)"
                }
                _ => "release(move owner, alloc)",
            };
            Error::new(
                expr.span.clone(),
                format!("defer requires an infallible release of the form {form}"),
            )
        };
        let (function, args) = match &expr.kind {
            Kind::Method(receiver, member, args)
                if member == "free"
                    && matches!(&receiver.kind, Kind::Name(n) if matches!(n.as_str(),"Buffer"|"String")) =>
            {
                return self.free_buffer(expr, receiver, args, timing);
            }
            Kind::Method(receiver, member, args) => {
                let Some((function, None)) = self.inherent_method(receiver, member)? else {
                    return Err(invalid());
                };
                (function, args)
            }
            Kind::Call(name, args) if self.callback(name).is_none() => {
                (self.target(name, &expr.span).ok_or_else(invalid)?, args)
            }
            _ => return Err(invalid()),
        };
        let callee = &self.signatures[function];
        let [(_, expected), (_, Ty::Allocator(_)), extra @ ..] = callee.params.as_slice() else {
            return Err(invalid());
        };
        let [owner, alloc, rest @ ..] = args.as_slice() else {
            return Err(invalid());
        };
        let second = match (expected, extra, rest) {
            (_, [], []) => None,
            (Ty::Record(r), [(_, Ty::Allocator(_))], [arg]) if r.two_brands() => Some(arg),
            _ => return Err(invalid()),
        };
        if !callee.owners.contains_key(&0)
            || !expected.holds_buffer()
            || !callee.callbacks.is_empty()
            || callee.result != Ty::Unit
            || !callee
                .needs
                .iter()
                .all(|effect| matches!(effect, Effect::Free(_)))
        {
            return Err(invalid().related(
                callee.span.clone(),
                "a deferred release must consume owned storage, return Unit and require only Free",
            ));
        }
        let Kind::Move(name) = &owner.kind else {
            return Err(invalid());
        };
        let (id, _) = self.access(name, &owner.span, Access::Exclusive)?;
        // The signature and caller number their allocators independently.
        // Match the entire owner shape here, then bind the allocators below.
        let shape = |ty| crate::identity::substitute(ty, |_| 0);
        if shape(*expected) != shape(self.ty(id)) {
            return Err(self.mismatch(&owner.span, shape(*expected), shape(self.ty(id))));
        }
        let start = self.loans.len();
        let (allocator, _) = self.resource(alloc, Resource::Allocator)?;
        let mut types = vec![
            (self.ty(id), &owner.span),
            (self.ty(allocator), &alloc.span),
        ];
        let second = if let Some(arg) = second {
            let (other, _) = self.resource(arg, Resource::Allocator)?;
            types.push((self.ty(other), &arg.span));
            Some(other)
        } else {
            None
        };
        self.loans.truncate(start);
        let (_, effects) = crate::identity::instantiate(callee, &self.brands, &types)?;
        self.require(&effects, &expr.span, &callee.name)?;
        Ok(Release {
            timing,
            owner: id,
            action: Action::Call {
                function,
                first: allocator,
                second,
            },
            span: expr.span.clone(),
        })
    }

    fn free_buffer(
        &mut self,
        expr: &Expr,
        receiver: &Expr,
        args: &[Expr],
        timing: Timing,
    ) -> Result<Release> {
        let [owner, alloc] = args else {
            return Err(Error::new(
                expr.span.clone(),
                "Buffer.free expects an owner and allocator",
            ));
        };
        let name = crate::moves::moved_owner(owner)?;
        let (buffer, _) = self.access(name, &owner.span, Access::Exclusive)?;
        let Ty::Buffer(storage) = self.ty(buffer) else {
            return Err(Error::new(owner.span.clone(), "expected a buffer owner"));
        };
        let operation = format!("{}.free", storage.name());
        if !matches!(&receiver.kind, Kind::Name(n) if n==storage.name()) {
            return Err(Error::new(
                receiver.span.clone(),
                format!("use {operation} for this owner"),
            ));
        }
        let brand = storage.brand;
        let start = self.loans.len();
        let allocator = self.allocator_for(brand, alloc, &owner.span)?;
        self.loans.truncate(start);
        self.require(&[Effect::Free(Some(brand))], &expr.span, &operation)?;
        Ok(Release {
            timing,
            owner: buffer,
            action: Action::Free(allocator),
            span: expr.span.clone(),
        })
    }

    pub(super) fn cleanup_result(&mut self, start: usize, result: LocalId, span: &Span) {
        if !self.releases[start..]
            .iter()
            .any(|r| r.timing == Timing::OnError)
        {
            self.cleanup(start, false, span);
            return;
        }
        if let Some(failed) = crate::adr_0051_error_cleanup::failure(&self.body, result) {
            self.cleanup(start, failed, span);
            return;
        }
        let test = self.emit(
            Ty::Bool,
            Op::IsCase(result, crate::patterns::Case::Ok(None)),
            span,
        );
        let yes = self.new_block(span);
        let no = self.new_block(span);
        let join = self.new_block(span);
        self.exit(Exit::Branch { test, yes, no }, span);
        for (next, failed) in [(yes, false), (no, true)] {
            self.current = next;
            self.cleanup(start, failed, span);
            self.exit(Exit::Jump(join), span);
        }
        self.current = join;
    }

    pub(super) fn cleanup(&mut self, start: usize, failed: bool, exit: &Span) {
        for i in (start..self.releases.len()).rev() {
            let release = self.releases[i].clone();
            if failed || release.timing == Timing::Always {
                // The final move belongs to this exit. A reservation must
                // leave the original binding available for intervening borrows.
                let owner = if matches!(release.action, Action::Call { .. })
                    && !matches!(self.ty(release.owner), Ty::Buffer(_))
                {
                    self.emit(
                        self.ty(release.owner),
                        Op::Take(release.owner),
                        &release.span,
                    )
                } else {
                    release.owner
                };
                let dest = self.emit(Ty::Unit, release.operation(owner), &release.span);
                if !self.function.forbids.is_empty() {
                    let site = self.body.sites.record(exit);
                    self.body.cleanup_exits.push((dest, site));
                }
            }
        }
    }

    pub(super) fn view(&mut self, name: &str, span: &Span) -> Result<LocalId> {
        let (buffer, _) = self.lookup(name, span)?;
        if !matches!(
            self.ty(buffer),
            Ty::Buffer(Storage {
                view: View::Bytes,
                ..
            })
        ) {
            return Err(Error::new(
                span.clone(),
                "expected a Buffer, use bytes(message.asStr()) for a String",
            ));
        }
        self.loans.push(Loan {
            place: Place::whole(buffer),
            access: Access::Shared,
            span: span.clone(),
        });
        Ok(self.emit(Ty::Bytes, Op::BufferView(buffer), span))
    }
}

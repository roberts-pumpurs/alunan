use super::{
    Access, Builder, Effect, Error, Errors, Expr, Kind, Loan, LocalId, Op, Result, Span, Success,
    Ty,
};
use crate::{
    data::Exit,
    defer::{Release, Timing},
    identity,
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
                "use move to transfer an owned Buffer",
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
            .find(|r| r.buffer == id && r.timing == Timing::Always)
        {
            return Err(Error::new(span.clone(), "buffer already reserved by defer")
                .related(release.span.clone(), "scheduled release"));
        }
        Ok(())
    }

    pub(super) fn initialize_buffer(
        &mut self,
        ty: &crate::syntax::TypeName,
        init: &Expr,
        span: &Span,
    ) -> Result<LocalId> {
        if let Kind::Move(_) = init.kind {
            let id = self.moving_buffer(init)?;
            let brand = identity::brand(ty, &self.function.brands)?;
            if self.ty(id) != Ty::Buffer(brand) {
                return Err(Error::new(
                    init.span.clone(),
                    "allocator identity mismatch on move",
                ));
            }
            return Ok(self.emit(Ty::Buffer(brand), Op::MoveBuffer(id), &init.span));
        }
        if ty.name != "Buffer"
            || !matches!(&init.kind, Kind::Method(receiver, member, args)
            if matches!(&receiver.kind, Kind::Name(n) if n == "Buffer") && member == "empty" && args.is_empty())
        {
            return Err(Error::new(
                span.clone(),
                "expected a Buffer<A> initialized with Buffer.empty()",
            ));
        }
        let brand = identity::brand(ty, &self.function.brands)?;
        Ok(self.emit(Ty::Buffer(brand), Op::EmptyBuffer, span))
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
                i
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
            local: id,
            access: Access::Exclusive,
            span: arg.span.clone(),
        });
        Ok((id, brand))
    }

    fn allocator_for(&mut self, brand: usize, arg: &Expr, owner: &Span) -> Result<LocalId> {
        let (id, actual) = self.resource(arg, Resource::Allocator)?;
        if actual != brand {
            let names = &self.function.brands;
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

    pub(super) fn append(&mut self, name: &str, args: &[Expr], span: &Span) -> Result<(Ty, Op)> {
        let (dest, part, alloc) = match (name, args) {
            ("appendGrowing", [buf, part, alloc]) => (buf, part, Some(alloc)),
            ("appendWithinCapacity", [buf, part]) => (buf, part, None),
            ("appendGrowing", _) => {
                return Err(Error::new(
                    span.clone(),
                    "appendGrowing expects a buffer, bytes and an allocator",
                ));
            }
            _ => {
                return Err(Error::new(
                    span.clone(),
                    "appendWithinCapacity expects a buffer and bytes",
                ));
            }
        };
        let start = self.loans.len();
        let (buffer, brand) = self.resource(dest, Resource::Buffer)?;
        let bytes = self.argument(part, Ty::Bytes)?;
        let (allocator, errors) = if let Some(arg) = alloc {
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
            Ty::Result(Success::Unit, errors),
            Op::Append {
                buffer,
                bytes,
                allocator,
            },
        ))
    }

    pub(super) fn release(&mut self, expr: &Expr, timing: Timing) -> Result<Release> {
        let Kind::Method(receiver, member, args) = &expr.kind else {
            return Err(Error::new(
                expr.span.clone(),
                "expected Buffer.free(move owner, alloc)",
            ));
        };
        let [owner, alloc] = args.as_slice() else {
            return Err(Error::new(
                expr.span.clone(),
                "Buffer.free expects an owner and allocator",
            ));
        };
        if !matches!(&receiver.kind, Kind::Name(n) if n == "Buffer") || member != "free" {
            return Err(Error::new(
                expr.span.clone(),
                "defer requires an infallible Buffer.free",
            ));
        }
        let name = crate::moves::moved_owner(owner)?;
        let (buffer, _) = self.access(name, &owner.span, Access::Exclusive)?;
        let Ty::Buffer(brand) = self.ty(buffer) else {
            return Err(Error::new(owner.span.clone(), "expected a buffer owner"));
        };
        let start = self.loans.len();
        let allocator = self.allocator_for(brand, alloc, &owner.span)?;
        self.loans.truncate(start);
        self.require(&[Effect::Free(Some(brand))], &expr.span, "Buffer.free")?;
        Ok(Release {
            timing,
            buffer,
            allocator,
            span: expr.span.clone(),
        })
    }

    pub(super) fn cleanup_result(&mut self, start: usize, result: LocalId, span: &Span) {
        if !self.releases[start..]
            .iter()
            .any(|r| r.timing == Timing::OnError)
        {
            self.cleanup(start, false);
            return;
        }
        if let Some(failed) = crate::adr_0051_error_cleanup::failure(
            &self.body,
            &self.body.blocks[self.current],
            result,
        ) {
            self.cleanup(start, failed);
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
            self.cleanup(start, failed);
            self.exit(Exit::Jump(join), span);
        }
        self.current = join;
    }

    pub(super) fn cleanup(&mut self, start: usize, failed: bool) {
        for i in (start..self.releases.len()).rev() {
            let release = self.releases[i].clone();
            if failed || release.timing == Timing::Always {
                self.emit(Ty::Unit, release.operation(), &release.span);
            }
        }
    }

    pub(super) fn view(&mut self, name: &str, span: &Span) -> Result<LocalId> {
        let (buffer, _) = self.lookup(name, span)?;
        if !matches!(self.ty(buffer), Ty::Buffer(_)) {
            return Err(Error::new(span.clone(), "expected a buffer"));
        }
        self.loans.push(Loan {
            local: buffer,
            access: Access::Shared,
            span: span.clone(),
        });
        Ok(self.emit(Ty::Bytes, Op::BufferView(buffer), span))
    }
}

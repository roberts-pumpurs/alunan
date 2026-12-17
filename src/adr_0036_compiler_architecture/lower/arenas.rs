use super::*;

pub(super) fn fixed(value: &Expr) -> Result<Option<usize>> {
    let Kind::Method(receiver, member, args) = &value.kind else {
        return Ok(None);
    };
    if !matches!(&receiver.kind, Kind::Name(n) if n == "Arena") || member != "fixed" {
        return Ok(None);
    }
    let [
        Expr {
            kind: Kind::Constant(size, Ty::Usize),
            ..
        },
    ] = args.as_slice()
    else {
        return Err(Error::new(
            value.span.clone(),
            "Arena.fixed expects a literal byte count",
        ));
    };
    if *size > 1024 * 1024 {
        return Err(Error::new(
            value.span.clone(),
            "fixed arenas support up to 1 MiB",
        ));
    }
    Ok(Some(*size))
}

impl Builder<'_> {
    pub(super) fn only_brand(&self) -> Option<usize> {
        let mut active = self
            .brands
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty());
        let index = active.next()?.0;
        active.next().is_none().then_some(index)
    }

    pub(super) fn arena(&self, name: &str, span: &Span) -> Result<LocalId> {
        let (id, mutable) = self.access(name, span, Access::Exclusive)?;
        if self.ty(id) != Ty::Arena || !mutable {
            return Err(Error::new(span.clone(), "expected a mutable Arena"));
        }
        Ok(id)
    }

    pub(super) fn arena_argument(&mut self, arg: &Expr) -> Result<LocalId> {
        let name = match &arg.kind {
            Kind::Borrow(name) => name,
            Kind::Name(name)
                if self
                    .function
                    .params
                    .iter()
                    .chain(&self.function.captures)
                    .any(|(n, ty)| n == name && *ty == Ty::Arena) =>
            {
                name
            }
            _ => return Err(Error::new(arg.span.clone(), "pass the arena with `&mut`")),
        };
        let id = self.arena(name, &arg.span)?;
        self.loans.push(Loan {
            place: Place::whole(id),
            access: Access::Exclusive,
            span: arg.span.clone(),
        });
        Ok(id)
    }

    pub(super) fn allocator_scope(
        &mut self,
        pool: &(String, Span),
        handle: &(String, Span),
        brand: &(String, Span),
        body: &[Stmt],
        expected: Option<Ty>,
        span: &Span,
    ) -> Result<LocalId> {
        let arena = self.arena(&pool.0, &pool.1)?;
        self.binding(&handle.0, &handle.1)?;
        if self.names.contains_key(&handle.0) || self.callback(&handle.0).is_some() {
            return Err(Error::new(
                handle.1.clone(),
                "allocator binding shadows an existing name",
            ));
        }
        self.binding(&brand.0, &brand.1)?;
        if self.brands.contains(&brand.0) {
            return Err(Error::new(
                brand.1.clone(),
                "allocator identity already in scope",
            ));
        }
        self.loans.push(Loan {
            place: Place::whole(arena),
            access: Access::Exclusive,
            span: pool.1.clone(),
        });
        let index = self.brands.len();
        self.brands.push(brand.0.clone());
        let allocator = self.emit(Ty::Allocator(index), Op::OpenArena(arena), &handle.1);
        self.names.insert(handle.0.clone(), (allocator, true));
        let (returned, tail) = self.statements(body, BlockKind::Value(expected))?;
        self.names.remove(&handle.0);
        self.loans.pop();
        // Keep the index unique in this graph even when a sibling scope
        // uses the same spelling. Empty names cannot occur in source.
        self.brands[index].clear();
        if returned {
            return Ok(self.local(Ty::Never));
        }
        if let Some(value) = tail
            && crate::identity::parameters(self.ty(value)).any(|i| i == index)
        {
            return Err(Error::new(
                body.last().unwrap().span.clone(),
                format!("allocator identity `{}` cannot leave this scope", brand.0),
            )
            .related(brand.1.clone(), "local identity introduced here"));
        }
        self.emit(Ty::Unit, Op::EndAllocator(index), span);
        if let Some(value) = tail {
            let result = self.local(self.ty(value));
            self.bind_result(result, value, span);
            Ok(result)
        } else {
            Ok(self.emit(Ty::Unit, Op::Constant(0), span))
        }
    }
}

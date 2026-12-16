use super::*;

pub(super) fn projection(expr: &Expr) -> bool {
    match &expr.kind {
        Kind::Index(base, _) => matches!(base.kind, Kind::Shared(_) | Kind::Borrow(_)),
        Kind::Member(_, field) => field == "ptr",
        _ => false,
    }
}

impl Builder<'_> {
    pub(super) fn byte_reference(&mut self, expr: &Expr, access: Access) -> Result<LocalId> {
        let span = &expr.span;
        let (source, mode, index) = match &expr.kind {
            Kind::Name(name) => {
                let (id, _) = self.access(name, span, access)?;
                if !matches!(self.ty(id), Ty::ByteRef(_)) {
                    return Err(Error::new(span.clone(), "expected a byte reference"));
                }
                return Ok(id);
            }
            Kind::Index(base, index) => {
                let (name, mode) = match &base.kind {
                    Kind::Borrow(name) => (name, Access::Exclusive),
                    Kind::Shared(name) => (name, Access::Shared),
                    _ => {
                        return Err(Error::new(
                            span.clone(),
                            "borrow the byte with `&` or `&mut`",
                        ));
                    }
                };
                let (source, writable) = self.lookup(name, span)?;
                if mode == Access::Exclusive && (!writable || self.ty(source) != Ty::ByteArray) {
                    return Err(Error::new(
                        span.clone(),
                        "an exclusive byte reference requires a mutable byte array or slice",
                    ));
                }
                (source, mode, Some(index))
            }
            Kind::Member(base, field) if field == "ptr" => {
                let (id, writable) = match &base.kind {
                    Kind::Name(name) => self.lookup(name, &base.span)?,
                    Kind::Range(..) => (self.argument(base, Ty::ByteArray)?, true),
                    _ => (self.expr(base)?, false),
                };
                let mode = if writable && self.ty(id) == Ty::ByteArray {
                    Access::Exclusive
                } else {
                    Access::Shared
                };
                (id, mode, None)
            }
            _ => return Err(Error::new(span.clone(), "expected a byte reference")),
        };
        if !matches!(self.ty(source), Ty::ByteArray | Ty::Bytes) {
            return Err(Error::new(span.clone(), "expected a byte array or slice"));
        }
        // The same bounds and separation obligations apply to .ptr and
        // an indexed borrow. Empty views cannot supply a byte.
        let index = match index {
            Some(index) => ByteIndex::At(self.expect(index, Ty::Usize)?),
            None => ByteIndex::First,
        };
        let view = self.emit(Ty::ByteRef(mode), Op::ByteRef(source, index), span);
        self.body.slice_parents.insert(view, source);
        Ok(view)
    }

    pub(super) fn element_argument(&mut self, arg: &Expr, expected: Access) -> Result<LocalId> {
        let id = self.byte_reference(arg, expected)?;
        if self.ty(id) != Ty::ByteRef(expected) {
            let aliases = &self.defs.aliases;
            return Err(Error::new(
                arg.span.clone(),
                format!(
                    "expected {}, found {}",
                    Ty::ByteRef(expected).name(aliases),
                    self.ty(id).name(aliases)
                ),
            ));
        }
        self.loans.push(Loan {
            place: Place::whole(id),
            access: expected,
            span: arg.span.clone(),
        });
        Ok(id)
    }
}

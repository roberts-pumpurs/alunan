use super::*;
use crate::{
    adr_0092_binding_generation::{
        ByteInput, Mode, Operation, Output, Passing, Payload, RUST_ERROR,
    },
    defer::{Action, Release},
};

impl Builder<'_> {
    fn prove_rust_length(
        &mut self,
        value: LocalId,
        n: usize,
        span: &Span,
        arg: &Expr,
        requirement: String,
    ) {
        use crate::adr_0042_reusable_indices::{Conditions, Limit};
        let bound = Conditions {
            clauses: vec![vec![(Binary::Eq, Limit::Literal(n))]],
        };
        let proof = self.emit(Ty::Unit, Op::CheckLimit(value, bound), &arg.span);
        self.body.limit_sites.insert(
            proof,
            crate::aliases::limits::Site {
                declaration: span.clone(),
                definition: None,
                requirement,
            },
        );
    }

    pub(super) fn rust_visit(
        &mut self,
        index: usize,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let rust = &self.defs.aliases.visibility.rust;
        let [input, callback] = args else {
            return Err(Error::new(
                span.clone(),
                "expected input and a Rust visitor",
            ));
        };
        let Kind::Name(name) = &callback.kind else {
            return Err(Error::new(
                callback.span.clone(),
                "expected a visitor parameter",
            ));
        };
        let Some((_, Provider::Parameter(slot))) = self.callback(name) else {
            return Err(Error::new(
                callback.span.clone(),
                "missing visitor parameter",
            ));
        };
        if rust
            .calls
            .get(index)
            .and_then(|call| call.visitor())
            .is_none()
        {
            return Err(Error::new(span.clone(), "missing reviewed Rust visitor"));
        }
        let bytes = self.expect(input, Ty::Bytes)?;
        Ok((
            self.function.result,
            Op::Rust(Operation::Visit { index, slot }, vec![bytes]),
        ))
    }

    pub(super) fn rust_call(
        &mut self,
        index: usize,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let rust = &self.defs.aliases.visibility.rust;
        let import = &rust.calls[index];
        let dep = &rust.dependencies[import.dependency];
        let path = format!("rust::{}::{}", dep.alias, import.path.join("::"));
        let signature = import
            .native
            .as_ref()
            .ok_or_else(|| Error::new(span.clone(), "missing checked Rust binding"))?
            .signature;
        let payload = signature.output.payload();
        let arity = usize::from(signature.owner.is_some())
            + usize::from(signature.bytes.is_some())
            + usize::from(matches!(payload, Payload::Array(_)));
        if args.len() != arity {
            return Err(Error::new(
                span.clone(),
                format!("{path} expects {}", signature.describe(&rust.owners)),
            ));
        }
        if import.mode == Mode::Foreign {
            self.require(
                &[Effect::Foreign(dep.instance), Effect::Abort, Effect::Stall],
                span,
                &path,
            )?;
        }
        if matches!(payload, Payload::Owner(_)) {
            self.require(&[Effect::RustAlloc], span, &path)?;
        }
        if signature.consumes() {
            self.require(&[Effect::RustFree], span, &path)?;
        }
        let depth = self.loans.len();
        let mut values = Vec::with_capacity(args.len());
        if let Some((id, pass)) = signature.owner {
            let arg = &args[0];
            let (name, access) = match (&arg.kind, pass) {
                (Kind::Shared(name), Passing::Borrow(Access::Shared)) => (name, Access::Shared),
                (Kind::Borrow(name), Passing::Borrow(Access::Exclusive)) => {
                    (name, Access::Exclusive)
                }
                (Kind::Move(name), Passing::Consume) => (name, Access::Exclusive),
                _ => {
                    return Err(Error::new(
                        arg.span.clone(),
                        format!(
                            "{path} expects {} before the Rust owner",
                            if signature.consumes() {
                                "move"
                            } else {
                                pass.prefix().trim()
                            }
                        ),
                    ));
                }
            };
            let (owner, mutable) = self.access(name, &arg.span, access)?;
            if self.ty(owner) != Ty::RustOwner(id) {
                return Err(self.mismatch(&arg.span, Ty::RustOwner(id), self.ty(owner)));
            }
            if pass == Passing::Borrow(Access::Exclusive) && !mutable {
                return Err(Error::new(
                    arg.span.clone(),
                    "a mutable Rust loan requires a mutable owner",
                ));
            }
            if signature.consumes() {
                self.check_reserved(owner, &arg.span)?;
            }
            self.loans.push(Loan {
                place: Place::whole(owner),
                access,
                span: arg.span.clone(),
            });
            values.push(owner);
        }
        if let Some(bytes) = signature.bytes {
            let arg = &args[values.len()];
            if bytes.ty() == Ty::Bytes && matches!(arg.kind, Kind::Borrow(_) | Kind::Range(..)) {
                return Err(Error::new(
                    arg.span.clone(),
                    format!("{path} expects shared Bytes, found an exclusive loan"),
                ));
            }
            let input = self.argument(arg, bytes.ty()).map_err(|e| {
                e.related(
                    span.clone(),
                    format!("{path} has type {}", signature.describe(&rust.owners)),
                )
            })?;
            if let ByteInput::Array(n) = bytes {
                self.prove_rust_length(
                    input,
                    n,
                    span,
                    arg,
                    format!("{path} takes [u8; {n}] by value and requires exactly {n} bytes"),
                );
            }
            values.push(input);
        }
        let value = match payload {
            Payload::Owner(id) => Ty::RustOwner(id),
            Payload::U32 => Ty::U32,
            Payload::Array(n) => {
                let dest = &args[values.len()];
                let output = self.argument(dest, Ty::ByteArray)?;
                self.prove_rust_length(
                    output,
                    n,
                    span,
                    dest,
                    format!("{path} returns [u8; {n}] and requires exactly {n} destination bytes"),
                );
                values.push(output);
                Ty::Unit
            }
        };
        self.loans.truncate(depth);
        let result = match signature.output {
            Output::Value(_) => value,
            Output::Result(_) => Ty::Result(
                match value {
                    Ty::RustOwner(id) => ResultShape::RustOwner(id),
                    _ => ResultShape::from_value(value).unwrap(),
                },
                self.defs
                    .aliases
                    .errors(RUST_ERROR)
                    .ok_or_else(|| Error::new(span.clone(), "missing core::rust::RustError"))?,
            ),
        };
        Ok((result, Op::Rust(Operation::Invoke(index), values)))
    }

    pub(super) fn rust_release(
        &mut self,
        receiver: &Expr,
        member: &str,
        args: &[Expr],
        timing: Timing,
        span: &Span,
    ) -> Result<Option<Release>> {
        let Kind::Name(name) = &receiver.kind else {
            return Ok(None);
        };
        if member != "release" || !self.names.contains_key(name) {
            return Ok(None);
        }
        let (owner, _) = self.binding_info(name, &receiver.span)?;
        let Ty::RustOwner(id) = self.ty(owner) else {
            return Ok(None);
        };
        if !args.is_empty() {
            return Err(Error::new(
                span.clone(),
                "Rust owner release takes no arguments",
            ));
        }
        self.access(name, &receiver.span, Access::Exclusive)?;
        self.check_reserved(owner, span)?;
        let instance = self.defs.aliases.visibility.rust.owners[id.0].instance;
        self.require(
            &[
                Effect::Foreign(instance),
                Effect::Abort,
                Effect::Stall,
                Effect::RustFree,
            ],
            span,
            "Rust owner release",
        )?;
        Ok(Some(Release {
            owner,
            timing,
            action: Action::Rust(id),
            span: span.clone(),
        }))
    }
}

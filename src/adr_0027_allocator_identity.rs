use crate::{
    data::{ResultShape, Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::TypeName,
};

pub fn brand(t: &TypeName, names: &[String]) -> Result<usize> {
    if let [arg] = t.args.as_slice()
        && arg.args.is_empty()
        && arg.bound.is_none()
        && let Some(index) = names.iter().position(|n| n == &arg.name)
    {
        return Ok(index);
    }
    Err(Error::new(
        t.span.clone(),
        format!("{} requires one declared allocator identity", t.name),
    ))
}

fn slot(ty: &mut Ty) -> Option<&mut usize> {
    match ty {
        Ty::Buffer(storage) | Ty::Result(ResultShape::Buffer(storage), _) => {
            Some(&mut storage.brand)
        }
        Ty::Allocator(i) => Some(i),
        Ty::Record(r)
        | Ty::RecoveryPair(r, _)
        | Ty::Result(ResultShape::Record(r) | ResultShape::Recovery(r, _), _)
        | Ty::SelfRef(r, _)
        | Ty::Fields(r, _) => r.brand.as_mut(),
        _ => None,
    }
}

pub fn parameter(mut ty: Ty) -> Option<usize> {
    slot(&mut ty).copied()
}

pub fn substitute(mut ty: Ty, lookup: impl FnOnce(usize) -> usize) -> Ty {
    if let Some(i) = slot(&mut ty) {
        *i = lookup(*i);
    }
    ty
}

pub fn effect(effect: Effect, lookup: impl FnOnce(usize) -> usize) -> Effect {
    match effect {
        Effect::Alloc(Some(i)) => Effect::Alloc(Some(lookup(i))),
        Effect::Free(Some(i)) => Effect::Free(Some(lookup(i))),
        _ => effect,
    }
}

// A callback service numbers its identities by first use. Compare
// signatures in that order, then charge effects in the caller's order.
pub fn callback_order(actual: &Signature, expected: &Signature) -> Option<Vec<usize>> {
    if actual.brands.is_empty() && actual.owners.is_empty() {
        return actual.matches_operation(expected).then(Vec::new);
    }
    let mut order = Vec::new();
    let mut normalized = actual.clone();
    for (_, ty) in &mut normalized.params {
        *ty = substitute(*ty, |i| {
            order.iter().position(|&id| id == i).unwrap_or_else(|| {
                order.push(i);
                order.len() - 1
            })
        });
    }
    if order.len() != actual.brands.len() {
        return None;
    }
    normalized.result = substitute(actual.result, |i| {
        order.iter().position(|&id| id == i).unwrap()
    });
    // Once the owner transfers, mutability is local to the function body.
    normalized
        .owners
        .values_mut()
        .for_each(|mutable| *mutable = false);
    normalized.matches_operation(expected).then_some(order)
}

pub fn mismatch(expected: Ty, actual: Ty, names: &[String]) -> Option<String> {
    if let (Some(want), Some(got)) = (expected.owned_record(), actual.owned_record())
        && want.id == got.id
        && want.brand != got.brand
    {
        return Some(format!(
            "allocator identity mismatch for struct: expected {}, found {}",
            names[want.brand?], names[got.brand?]
        ));
    }
    let want = expected.storage()?;
    let got = actual.storage()?;
    (want.view == got.view && want.brand != got.brand).then(|| {
        format!(
            "allocator identity mismatch for {}: expected {}, found {}",
            want.name(),
            names[want.brand],
            names[got.brand]
        )
    })
}

// A callee's identity parameters are local to its signature. Infer each
// substitution from the actual buffer and allocator arguments.
pub fn instantiate(
    callee: &Signature,
    caller_brands: &[String],
    args: &[(Ty, &Span)],
) -> Result<(Ty, Vec<Effect>)> {
    let mut bindings = vec![None; callee.brands.len()];
    for ((_, formal), &(actual, span)) in callee.captures.iter().chain(&callee.params).zip(args) {
        let Some(index) = parameter(*formal) else {
            continue;
        };
        if let (Ty::Buffer(want), Ty::Buffer(got)) = (*formal, actual)
            && want.view != got.view
        {
            return Err(Error::new(
                span.clone(),
                format!("expected {}, found {}", want.name(), got.name()),
            ));
        }
        let brand = parameter(actual).expect("checked resource argument");
        if let Some((previous, first)) = bindings[index].clone()
            && previous != brand
        {
            return Err(Error::new(
                span.clone(),
                format!(
                    "allocator identity mismatch in {}: expected {}, found {}",
                    callee.name, caller_brands[previous], caller_brands[brand]
                ),
            )
            .related(first, "identity fixed by this argument"));
        }
        bindings[index] = Some((brand, span.clone()));
    }
    let lookup = |i: usize| bindings[i].as_ref().unwrap().0;
    Ok((
        substitute(callee.result, lookup),
        callee.needs.iter().map(|&e| effect(e, lookup)).collect(),
    ))
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn returned_owners_substitute_the_callers_allocator_identity() {
        let wrong = include_str!("../tests/programs/wrong-return-allocator.alu");
        let err = compile(wrong).err().unwrap();
        assert_eq!(&wrong[err.span], "x");
        assert!(err.message.contains("expected Y, found X"));
        compile(&wrong.replace("make(y)", "make(x)")).unwrap();
        let correct = wrong
            .replace("Free<X>", "Free<Y>")
            .replace("move owner, x", "move owner, y");
        compile(&correct).unwrap();
    }

    #[test]
    fn returned_owners_reject_unreleased_discarded_and_reserved_values() {
        let src = include_str!("../tests/programs/return-owner.alu");
        for (s, reason) in [
            (
                src.replace("let first =", "let unused = make(alloc); let first ="),
                "without Buffer.free",
            ),
            (
                src.replace("let first =", "discard make(alloc); let first ="),
                "cannot discard an owner",
            ),
            (src.replace("move incoming", "incoming"), "cannot copy"),
            (
                src.replace(
                    "    move incoming",
                    "    defer Buffer.free(move incoming, alloc); move incoming",
                ),
                "reserved by defer",
            ),
            (
                src.replace(
                    "    move incoming",
                    "    Buffer.free(move incoming, alloc); move incoming",
                ),
                "released buffer",
            ),
            (
                src.replace(
                    "    send(move first, alloc);",
                    "    send(move first, alloc); discard first.len();",
                ),
                "moved buffer",
            ),
        ] {
            let err = compile(&s).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }

    #[test]
    fn finish_owned_checks_brands_in_returns_blocks_constructors_and_propagation() {
        let base = include_str!("../tests/programs/finish-owned.alu");
        let header = "fn outer<X, Y>(x: &mut Allocator<X>, y: &mut Allocator<Y>)
        -> Result<Buffer<Y>, FinishError<Buffer<Y>, OutOfMemory, Utf8Error>>
        needs Alloc<X>, Free<X>, Alloc<Y>, Free<Y> ";
        for body in [
            "complete(x, true)",
            "-> Result<Buffer<Y>, FinishError<Buffer<Y>, OutOfMemory, Utf8Error>> { complete(x, true) }",
            "match close(true) {
                Ok(_) => complete(y, false),
                Err(c) => -> Result<Buffer<Y>, FinishError<Buffer<Y>, OutOfMemory, Utf8Error>> {
                    let b: Buffer<X> = Buffer.empty();
                    Err(FinishError.Cleanup(move b, c))
                },
            }",
        ] {
            let src = format!("{base}{header}{{ {body} }}");
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains("expected Y, found X"), "{err:?}");
        }
        let source = format!(
            "{base}{header}{{ let b = complete(x, true)?; Buffer.free(move b, x); complete(y, false) }}"
        );
        let err = compile(&source).err().unwrap();
        assert!(
            err.message.contains("cannot propagate a cleanup owner"),
            "{err:?}"
        );
        compile(
            &source
                .replace("complete(x, true)", "complete(y, true)")
                .replace("move b, x", "move b, y"),
        )
        .unwrap();
    }
}

#[cfg(test)]
mod owned_remainder {
    use crate::compiler::compile;

    #[test]
    fn every_owner_shares_the_inferred_identity_through_returns_and_reordered_parameters() {
        let base = include_str!("../tests/programs/owned-remainder.alu");
        for first in ["X", "Y"] {
            for second in ["X", "Y"] {
                for factory in ["x", "y"] {
                    for receiver in ["x", "y"] {
                        let src = format!("{base}
                        fn pair<X,Y>(x: &mut Allocator<X>, y: &mut Allocator<Y>) -> State<{first}> {{
                            let b: Buffer<{first}> = Buffer.empty();
                            let s: String<{second}> = String.empty();
                            State {{ data: move b, count: 4, label: move s }}
                        }}
                        fn test<Y,X>(x: &mut Allocator<X>, y: &mut Allocator<Y>) -> Stats
                            needs Alloc<X>, Alloc<Y>, Free<X>, Free<Y>, Stdout {{
                            let s = prepare({factory});
                            discard s.hits();
                            discard inspect(&s);
                            let p = send(move s, {receiver});
                            finishLabel(move p, {factory})
                        }}");
                        let result = compile(&src);
                        if first == second && factory == receiver {
                            result.unwrap();
                        } else {
                            let err = result.err().unwrap();
                            assert!(
                                err.message.contains("allocator identity mismatch"),
                                "{err:?}"
                            );
                        }
                    }
                }
            }
        }
        let wrong = format!("{base}
            fn bad<X,Y>(x: &mut Allocator<X>, y: &mut Allocator<Y>) -> State<Y> needs Alloc<X>, Free<X> {{
                prepare(x)
            }}");
        let err = compile(&wrong).err().unwrap();
        assert!(err.message.contains("expected Y, found X"), "{err:?}");
    }
}

#[cfg(test)]
mod field_writes {
    use crate::compiler::compile;

    #[test]
    fn growth_uses_the_owners_brand_even_when_the_field_declaration_uses_another_name() {
        let src = "
            struct State<A> { data: Buffer<A>, text: String<A> }
            fn update<P,S>(mut state: State<S>, p: &mut Allocator<P>, s: &mut Allocator<S>) -> State<S> needs Alloc<S>, Free<S> {
                let b = &mut state.data;
                discard appendGrowing(&mut b.*, b\"data\", s);
                let label = &mut state.text;
                discard label.*.appendGrowing(\"text\", s);
                move state
            }";
        compile(src).unwrap();
        for wrong in [
            src.replace("b\"data\", s", "b\"data\", p"),
            src.replace("\"text\", s", "\"text\", p"),
        ] {
            let e = compile(&wrong).err().unwrap();
            assert!(e.message.contains("expected S, found P"), "{e:?}");
        }
        let missing = src.replace("needs Alloc<S>, Free<S>", "needs Free<S>");
        let err = compile(&missing).err().unwrap();
        assert!(err.message.contains("Alloc"), "{err:?}");
    }
}

#[cfg(test)]
mod field_growth {
    use crate::compiler::compile;

    #[test]
    fn both_argument_orders_check_the_callers_identity_and_effects() {
        let wrong = include_str!("../tests/programs/field-growth-wrong.alu");
        for (src, mismatch) in [
            (wrong.to_owned(), "expected S, found P"),
            (
                wrong
                    .replace(
                        "row: State<S> only { &mut data }, scratch: &mut Allocator<S>",
                        "scratch: &mut Allocator<S>, row: State<S> only { &mut data }",
                    )
                    .replace("fill(&mut state, other)", "fill(other, &mut state)"),
                "expected P, found S",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(error.message.contains(mismatch), "{error:?}");
            let correct = src
                .replace(", other)", ", scratch)")
                .replace("fill(other,", "fill(scratch,")
                .replace("Alloc<P>, Free<P>, ", "");
            compile(&correct).unwrap();
            let missing = correct.replace(
                "needs Alloc<S>, Free<S> {\n    fill",
                "needs Alloc<P>, Free<P> {\n    fill",
            );
            let error = compile(&missing).err().unwrap();
            assert!(error.message.contains("Alloc<S>"), "{error:?}");
        }
    }

    #[test]
    fn a_catch_checks_the_shared_permissions_before_handling_panic() {
        let src = "
            struct State<A> { data: Buffer<A>, count: usize }
            fn together<T>(left: &State<T>, right: State<T> only { &data }) -> Unit needs Panic {
                if left.data.len() != right.data.len() { panic(PanicInfo(2)); }
            }
            fn check<P, S>(left: &State<P>, right: &State<S>) -> Unit {
                discard handle together(&left, &right) with CatchPanic;
            }";
        let err = compile(src).err().unwrap();
        assert_eq!(&src[err.span.clone()], "&right");
        assert!(err.message.contains("expected P, found S"), "{err:?}");
        compile(
            &src.replace("check<P, S>", "check<P>")
                .replace("&State<S>", "&State<P>"),
        )
        .unwrap();
    }
}

#[cfg(test)]
mod method_growth {
    use crate::compiler::compile;

    #[test]
    fn method_parameters_can_supply_an_independent_allocator() {
        let program = "
            struct State<A> { data: Buffer<A>, n: usize }
            impl<S> State<S> {
                fn copyTo<P>(self only { &data }, dst: &mut Buffer<P>, pool: &mut Allocator<P>) -> Unit needs Alloc<P>, Free<P> {
                    discard appendGrowing(dst, self.data.bytes(), pool);
                }
            }
            fn save<X,Y>(state: &State<Y>, dst: &mut Buffer<X>, pool: &mut Allocator<X>) -> Unit needs Alloc<X>, Free<X> {
                state.copyTo(dst, pool);
            }";
        compile(program).unwrap();
        let err = compile(&program.replace("pool: &mut Allocator<X>", "pool: &mut Allocator<Y>"))
            .err()
            .unwrap();
        assert!(err.message.contains("expected X, found Y"), "{err:?}");
    }
}

#[cfg(test)]
mod callback_storage {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/callback-storage.alu");

    #[test]
    fn every_invocation_checks_storage_identity_aliasing_and_effects() {
        let wrong = include_str!("../tests/programs/callback-storage-wrong.alu");
        let err = compile(wrong).err().unwrap();
        assert_eq!(&wrong[err.span], "other");
        assert!(err.message.contains("expected X, found Y"));
        for (src, why) in [
            (
                SOURCE.replace("fn(&mut Buffer<T>", "fn(&mut Buffer<X>"),
                "no parameter supplies callback allocator",
            ),
            (
                SOURCE.replace("fn(&mut Buffer<T>", "fn(&mut String<T>"),
                "does not match",
            ),
            (
                SOURCE.replace("Alloc<A>, Free<A>, Stdout", "Free<A>, Stdout"),
                "grow requires Alloc<A>",
            ),
            (
                SOURCE.replace("write(dest, b\"one\"", "write(dest, dest.bytes()"),
                "already borrowed",
            ),
            (
                SOURCE
                    .replace(
                        "let status = relay",
                        "let old = buffer.bytes(); let status = relay",
                    )
                    .replace("Stdout.line(buffer.bytes())", "Stdout.line(old)"),
                "invalidate borrowed bytes",
            ),
            (SOURCE.replace("E: NoRaise", "E"), "NoRaise"),
            (
                SOURCE.replace("fn(&mut Buffer<A>", "fn(Buffer<A>"),
                "use move to transfer",
            ),
        ] {
            let err = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(err.message.contains(why), "{err:?} expected {why}");
        }
    }

    #[test]
    fn independent_allocator_permissions_follow_the_actual_argument_order() {
        let orders = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for params in orders {
            let decl = params.map(|i| ["A", "B", "C"][i]).join(", ");
            for args in orders {
                let call = args.map(|i| ["x", "y", "z"][i]).join(", ");
                for (i, chosen) in ["A", "B", "C"].iter().enumerate() {
                    let needed = ["X", "Y", "Z"][args[i]];
                    for allowed in ["X", "Y", "Z"] {
                        let src = format!("
                            fn store<{decl}>(a: &mut Allocator<A>, b: &mut Allocator<B>, c: &mut Allocator<C>)
                                -> Unit needs Alloc<{chosen}>, Free<{chosen}> {{}}
                            fn invoke<L, M, N, E: NoRaise>(f: fn(&mut Allocator<L>, &mut Allocator<M>, &mut Allocator<N>) needs E,
                                l: &mut Allocator<L>, m: &mut Allocator<M>, n: &mut Allocator<N>) -> Unit needs E {{ f(l, m, n); }}
                            fn caller<X, Y, Z>(x: &mut Allocator<X>, y: &mut Allocator<Y>, z: &mut Allocator<Z>)
                                -> Unit needs Alloc<{allowed}>, Free<{allowed}> {{ invoke(store, {call}); }}
                        ");
                        if allowed == needed {
                            compile(&src).unwrap_or_else(|e| panic!("{src} {e:?}"));
                        } else {
                            let err = compile(&src)
                                .err()
                                .unwrap_or_else(|| panic!("accepted {src}"));
                            assert_eq!(err.message, format!("store requires Alloc<{needed}>"));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn forwarding_cannot_silently_change_the_bound_allocator() {
        let src = "
            fn invoke<X,Y,E:NoRaise>(a: &mut Allocator<X>, b: &mut Allocator<Y>,
                f: fn(&mut Allocator<X>, &mut Allocator<Y>) needs E) -> Unit needs E {
                f(a, b);
            }
            fn test<P,Q,F:NoRaise>(a: &mut Allocator<P>, b: &mut Allocator<Q>,
                g: fn(&mut Allocator<Q>, &mut Allocator<P>) needs F) -> Unit needs F {
                invoke(a, b, g);
            }";
        let e = compile(src).err().unwrap();
        assert!(
            e.message.contains("forwarding g: expected P, found Q"),
            "{e:?}"
        );
        assert_eq!(e.labels().len(), 2);
        compile(&src.replace("invoke(a, b", "invoke(b, a")).unwrap();
    }
}

#[cfg(test)]
mod nested_owner {
    use crate::compiler::compile;

    #[test]
    fn both_field_orders_require_the_same_allocator_on_construction_and_release() {
        for init in [
            "data: move chunk, name: move original",
            "name: move original, data: move chunk",
        ] {
            for source in ["X", "Y"] {
                for target in ["x", "y"] {
                    let program = format!("
                        struct Entry<A> {{ data: Chunk<A>, name: String<A> }}
                        struct Chunk<B> {{ value: Buffer<B> }}
                        fn test<Y,X>(x: &mut Allocator<X>, y: &mut Allocator<Y>) -> Unit needs Free<X>, Free<Y> {{
                            let v: Buffer<{source}> = Buffer.empty();
                            let chunk = Chunk {{ value: move v }};
                            let original: String<X> = String.empty();
                            let entry = Entry {{ {init} }};
                            let {{ data, ..rest }} = move entry;
                            let {{ value }} = move data;
                            let {{ name }} = move rest;
                            String.free(move name, x);
                            Buffer.free(move value, {target});
                        }}");
                    let result = compile(&program);
                    if source == "X" && target == "x" {
                        result.unwrap();
                    } else {
                        let err = result.err().unwrap();
                        assert!(
                            err.message.contains("allocator identity mismatch"),
                            "{err:?}"
                        );
                    }
                }
            }
        }
    }
}

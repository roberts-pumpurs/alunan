use crate::{
    data::{Signature, Span, Success, Ty},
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

pub fn parameter(ty: Ty) -> Option<usize> {
    match ty {
        Ty::Buffer(storage) | Ty::Result(Success::Buffer(storage), _) => Some(storage.brand),
        Ty::Allocator(i) => Some(i),
        _ => None,
    }
}

pub fn mismatch(expected: Ty, actual: Ty, names: &[String]) -> Option<String> {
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
    caller: &Signature,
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
                    callee.name, caller.brands[previous], caller.brands[brand]
                ),
            )
            .related(first, "identity fixed by this argument"));
        }
        bindings[index] = Some((brand, span.clone()));
    }
    let substitute = |s: crate::data::Storage| crate::data::Storage {
        brand: bindings[s.brand].as_ref().unwrap().0,
        ..s
    };
    let result = match callee.result {
        Ty::Buffer(i) => Ty::Buffer(substitute(i)),
        Ty::Result(Success::Buffer(i), errors) => {
            Ty::Result(Success::Buffer(substitute(i)), errors)
        }
        ty => ty,
    };
    Ok((
        result,
        callee
            .needs
            .iter()
            .map(|&effect| match effect {
                Effect::Alloc(Some(i)) => Effect::Alloc(Some(bindings[i].as_ref().unwrap().0)),
                Effect::Free(Some(i)) => Effect::Free(Some(bindings[i].as_ref().unwrap().0)),
                _ => effect,
            })
            .collect(),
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

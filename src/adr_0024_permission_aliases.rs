use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
};

pub fn resolve(
    params: &[(String, Ty)],
    owners: &std::collections::BTreeMap<usize, bool>,
    result: Ty,
    names: &[String],
    span: &Span,
) -> Result<Vec<usize>> {
    if result == Ty::SlicePair {
        let sources = resolve(params, owners, Ty::Bytes, names, span)?;
        if !matches!(sources.as_slice(), [i] if params[*i].1 == Ty::ByteArray) {
            return Err(Error::new(
                span.clone(),
                "a pair of mutable slices needs one mutable byte input as its source",
            ));
        }
        return Ok(sources);
    }
    if !result.borrowed_view() {
        return if names.is_empty() {
            Ok(vec![])
        } else {
            Err(Error::new(span.clone(), "from requires a borrowed result"))
        };
    }
    let inputs = params
        .iter()
        .enumerate()
        .filter_map(|(i, (_, ty))| {
            // A moved struct can carry views of other storage. It never
            // lends one of its own buffers through a by-value parameter.
            (ty.borrowed_view()
                || (!owners.contains_key(&i) && matches!(ty, Ty::ByteArray | Ty::Buffer(_))))
            .then_some(i)
        })
        .collect::<Vec<_>>();
    if names.is_empty() {
        if inputs.len() > 1 {
            return Err(Error::new(
                span.clone(),
                "name the borrowed result's input with from",
            ));
        }
        return Ok(inputs);
    }
    let mut from = Vec::new();
    for name in names {
        let Some(&index) = inputs.iter().find(|&&i| &params[i].0 == name) else {
            return Err(Error::new(
                span.clone(),
                format!("expected a borrowed input, found {name}"),
            ));
        };
        if from.contains(&index) {
            return Err(Error::new(span.clone(), "duplicate input in from clause"));
        }
        from.push(index);
    }
    from.sort_unstable();
    Ok(from)
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    #[test]
    fn result_lifetimes_hold_only_the_declared_inputs() {
        let s = include_str!("../tests/programs/return-view.alu");
        let p = compile(s).unwrap();
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut out,
                &mut vec![],
                &mut System
            ),
            Some(0)
        );
        assert_eq!(out, b"aa\n");
        for (src,reason) in [
            (s.replace(" from line",""),"with from"),
            (s.replace(" from line"," from { line, pattern }"),"borrowed bytes"),
            (s.replace("pattern[0] =", "line[0] ="),"borrowed bytes"),
            (include_str!("../tests/programs/wrong-source.alu").to_owned(),"escape"),
            ("fn id(x: Bytes) -> Bytes { x } fn bad() -> Bytes { let a = [0u8; 1]; id(&a[0..1]) }".to_owned(),"escape"),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason),"{err:?}");
        }
    }
}

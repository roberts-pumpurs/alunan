use crate::{
    aliases::Aliases,
    data::{Signature, Ty},
    diagnostic::{Error, Result},
    syntax::{Bound, Header, Parameter},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Source {
    pub param: usize,
    pub field: Option<usize>,
}

// A permission list can cover the entire receiver. Its calling convention
// then matches &self, but each field still has its own lifetime.
pub struct Contract {
    names: Vec<String>,
    lists: Vec<usize>,
}

impl Contract {
    pub fn new(header: &Header, aliases: &Aliases) -> Self {
        let lists = header
            .params
            .iter()
            .enumerate()
            .filter_map(|(i, param)| {
                let Parameter::Value { ty, .. } = param else {
                    return None;
                };
                (matches!(ty.bound, Some(Bound::BorrowFields(_)))
                    || aliases.permission(ty).is_some())
                .then_some(i)
            })
            .collect();
        Self {
            names: header.from.clone(),
            lists,
        }
    }

    pub fn resolve(&self, sig: &Signature, aliases: &Aliases) -> Result<Vec<Source>> {
        let span = &sig.span;
        // An effect's type argument decides which variable positions carry
        // loans. Check explicit sources now and repeat after substitution.
        if sig.result == Ty::Variable && self.names.is_empty() {
            return Ok(vec![]);
        }
        if !sig.result.borrowed_view() && !matches!(sig.result, Ty::SlicePair | Ty::Variable) {
            return if self.names.is_empty() {
                Ok(vec![])
            } else {
                Err(Error::new(span.clone(), "from requires a borrowed result"))
            };
        }
        let inputs = sig
            .params
            .iter()
            .enumerate()
            .filter_map(|(param, (_, ty))| {
                // A moved struct can carry views of other storage. It never
                // lends one of its own buffers through a by-value parameter.
                (ty.borrowed_view()
                    || (*ty == Ty::Variable && !self.names.is_empty())
                    || (!sig.owners.contains_key(&param)
                        && matches!(ty, Ty::ByteArray | Ty::Buffer(_))))
                .then_some(param)
            })
            .collect::<Vec<_>>();
        let mut from = Vec::new();
        let mut add = |param: usize, field: Option<&str>| {
            let (name, ty) = &sig.params[param];
            let field = if let Ty::Fields(record, _) | Ty::SelfRef(record, _) = *ty
                && self.lists.contains(&param)
            {
                let record = aliases.records.get(record);
                match field {
                    Some(field) => Some(record.index(field, span)?),
                    None if record.fields.len() == 1 => Some(0),
                    None => {
                        return Err(Error::new(
                            span.clone(),
                            format!(
                                "ambiguous borrow from {name}, name a field with from {name}.{}",
                                record.fields[0].name
                            ),
                        ));
                    }
                }
            } else if field.is_some() {
                return Err(Error::new(
                    span.clone(),
                    format!("declare a field permission list for {name} to name a field in from"),
                ));
            } else {
                None
            };
            let source = Source { param, field };
            if from.contains(&source) {
                return Err(Error::new(span.clone(), "duplicate input in from clause"));
            }
            from.push(source);
            Ok(())
        };
        if self.names.is_empty() {
            if inputs.len() > 1 {
                return Err(Error::new(
                    span.clone(),
                    "name the borrowed result's input with from",
                ));
            }
            if let Some(&param) = inputs.first() {
                add(param, None)?;
            }
        } else {
            for source in &self.names {
                let (name, field) = source
                    .split_once('.')
                    .map_or((source.as_str(), None), |(n, f)| (n, Some(f)));
                let Some(&param) = inputs.iter().find(|&&i| sig.params[i].0 == name) else {
                    return Err(Error::new(
                        span.clone(),
                        format!("expected a borrowed input, found {name}"),
                    ));
                };
                add(param, field)?;
            }
        }
        if sig.result == Ty::SlicePair
            && !matches!(from.as_slice(), [source] if sig.params[source.param].1 == Ty::ByteArray)
        {
            return Err(Error::new(
                span.clone(),
                "a pair of mutable slices needs one mutable byte input as its source",
            ));
        }
        from.sort_unstable();
        Ok(from)
    }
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

#[cfg(test)]
mod permissions {
    use crate::compiler::compile;

    #[test]
    fn permission_aliases_respect_effect_parameter_scope() {
        compile(
            "
            struct Row { a: Bytes, b: Bytes }
            type Access = Row only { &a, &b };
            effect Visit<Access> { fn visit(row: Access) -> Access from row; }
            fn request(row: Bytes) -> Bytes needs Visit<Bytes> { Visit<Bytes>.visit(row) }
        ",
        )
        .unwrap();
    }

    #[test]
    fn permission_aliases_check_unused_effect_declarations_before_substitution() {
        let src = "
            struct Row { a: Bytes, b: Bytes, c: Bytes }
            type Access = Row only { &b, &a };
            effect Visit<T> { fn visit(row: Access, x: T) -> Bytes from row.a; }
        ";
        compile(src).unwrap();
        for (code, reason) in [
            (src.replace("from row.a", "from row.c"), "has no field"),
            (
                src.replace("from row.a", "from {row.a,row.a}"),
                "duplicate input",
            ),
            (src.replace("from row.a", ""), "ambiguous"),
        ] {
            let err = compile(&code).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn permission_aliases_count_borrows_even_for_whole_receivers() {
        let source = "
            struct Row { a: Bytes, b: Bytes }
            type Access = Row only { &a, &b };
            fn pick(row: Access, flag: Bool) -> Bytes from {row.a,row.b} {
                if flag { row.a } else { row.b }
            }
            fn test(flag: Bool) -> Unit {
                let mut x = [b'x'; 1];
                let mut y = [b'y'; 1];
                let row = Row { a: &x[0..1], b: &y[0..1] };
                let bytes = pick(&row,flag);
                discard bytes.len();
            }";
        compile(source).unwrap();
        for (code, reason) in [
            (source.replace(" from {row.a,row.b}", ""), "ambiguous"),
            (source.replace("{row.a,row.b}", "row"), "ambiguous"),
            (source.replace("{row.a,row.b}", "row.a"), "row.b"),
            (source.replace("{row.a,row.b}", "row.b"), "row.a"),
            (
                source.replace("discard", "x[0] = 0u8; discard"),
                "invalidate",
            ),
            (
                source.replace("discard", "y[0] = 0u8; discard"),
                "invalidate",
            ),
        ] {
            let error = compile(&code).err().unwrap();
            assert!(error.message.contains(reason), "{error:?}");
        }
    }

    #[test]
    fn permission_aliases_keep_disjoint_sources_of_a_join_separate() {
        let src = include_str!("../tests/programs/permission-ranges.alu");
        for (setup, base) in [("", "data"), ("let base = &data[0..3];", "base")] {
            let code = src
                .replace("&data[", &format!("&{base}["))
                .replace("let row", &format!("{setup} let row"));
            compile(&code).unwrap();
            for write in ["data[0]", "data[2]"] {
                let err = compile(&code.replace("data[1] =", &format!("{write} =")))
                    .err()
                    .unwrap();
                assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
            }
        }
    }

    #[test]
    fn permission_aliases_infer_one_borrow_and_remap_fields_on_reborrow() {
        let src = "
            struct Row { a: Bytes, b: Bytes, c: Bytes }
            type Access = Row only { &c, &b };
            fn last(row: Row only { &c }) -> Bytes { row.c }
            fn forward(row: Access) -> Bytes from row.c { last(row) }
        ";
        compile(src).unwrap();
        let err = compile(&src.replace("from row.c", "from row.b"))
            .err()
            .unwrap();
        assert!(err.message.contains("row.c"), "{err:?}");
    }
}

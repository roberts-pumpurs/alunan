pub mod stored;
use crate::{
    aliases::Aliases,
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Bound, Header, Parameter, TypeName},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Source {
    pub param: usize,
    pub field: Option<usize>,
}

impl Signature {
    pub fn source_description(&self, aliases: &Aliases) -> String {
        let mut labels = vec![];
        for src in &self.from {
            let mut label = format!("argument {}", src.param + 1);
            if let Some(index) = src.field {
                let record = self.params[src.param].1.record().unwrap();
                let fields = aliases.records.get(record);
                label.push('.');
                label.push_str(&fields.fields[index].name);
            }
            labels.push(label);
        }
        if labels.is_empty() {
            "no input".to_owned()
        } else {
            labels.join(", ")
        }
    }
}

fn take_lifetime(ty: &mut TypeName) -> Option<(String, Span)> {
    if let Some(Bound::Lifetime(name, site)) = &mut ty.bound {
        let life = (std::mem::take(name), site.clone());
        ty.bound = None;
        Some(life)
    } else {
        None
    }
}

pub fn name_sources(header: &mut Header) -> Result<()> {
    let mut declared = std::collections::BTreeSet::new();
    for generic in &header.generics {
        if generic.name.starts_with('\'') && !declared.insert(generic.name.clone()) {
            return Err(Error::new(
                header.span.clone(),
                format!("duplicate lifetime `{}`", generic.name),
            ));
        }
    }
    header.generics.retain(|g| !g.name.starts_with('\''));
    let check = |name: &str, site: &Span| {
        if declared.contains(name) {
            Ok(())
        } else {
            Err(Error::new(
                site.clone(),
                format!(
                    "undeclared lifetime `{name}`, add it to the parameters of `{}`",
                    header.name
                ),
            ))
        }
    };
    let output = take_lifetime(&mut header.result)
        .or_else(|| header.result.args.first_mut().and_then(take_lifetime));
    if let Some((name, site)) = &output {
        check(name, site)?;
        if !header.from.is_empty() {
            return Err(Error::new(
                site.clone(),
                "choose one return lifetime spelling, a name or `from`",
            ));
        }
    }
    let mut input = |life: (String, Span), source: String| -> Result<()> {
        check(&life.0, &life.1)?;
        if output.as_ref().is_some_and(|(name, _)| *name == life.0) {
            header.from.push(source);
        }
        Ok(())
    };
    for param in &mut header.params {
        let Parameter::Value { name, ty, .. } = param else {
            continue;
        };
        if let Some(life) = take_lifetime(ty) {
            input(life, name.clone())?;
        }
        // Consume the lifetime annotations before resolving the value
        // type. A move still transfers all of the record's owned fields.
        if let Some(Bound::ValueFields(fields)) = &mut ty.bound {
            for (field, life) in fields.drain(..) {
                input(life, format!("{name}.{field}"))?;
            }
            ty.bound = None;
        }
        if let Some(Bound::BorrowFields(fields)) = &mut ty.bound {
            for field in fields {
                if let Some(life) = field.lifetime.take() {
                    input(life, format!("{name}.{}", field.name.0))?;
                }
            }
        }
    }
    if let Some((name, site)) = output
        && header.from.is_empty()
    {
        return Err(Error::new(
            site,
            format!("no borrowed input supplies lifetime `{name}`"),
        ));
    }
    Ok(())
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
                    Some(field) => Some(record.source_index(field, span)?),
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
            } else if let Ty::Record(record) = *ty {
                let record = aliases.records.get(record);
                if let Some(field) = field {
                    let index = record.source_index(field, span)?;
                    if !record.fields[index].ty.borrowed_view() {
                        return Err(Error::new(
                            span.clone(),
                            format!("{name}.{field} is not a stored borrow"),
                        ));
                    }
                    Some(index)
                } else if self.names.is_empty() && !matches!(sig.result, Ty::Record(_)) {
                    let mut inputs = record
                        .fields
                        .iter()
                        .enumerate()
                        .filter(|(_, field)| field.ty.borrowed_view());
                    let first = inputs.next().expect("record carries borrowed fields");
                    if inputs.next().is_some() {
                        return Err(Error::new(
                            span.clone(),
                            format!(
                                "ambiguous borrow from {name}, name a field with from {name}.{}",
                                first.1.name
                            ),
                        ));
                    }
                    Some(first.0)
                } else {
                    None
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

#[cfg(test)]
mod lifetimes {
    use crate::compiler::compile;

    #[test]
    fn named_lifetimes_are_local_to_each_signature() {
        let source = include_str!("../tests/programs/permission-effect.alu")
            .replace(
                "visit(row: Access, value: T) -> Bytes from row.line",
                "visit<'a>(row: Row only { &'a line, &prefix }, value: T) -> &'a [u8]",
            )
            .replace(
                "visit(input: Access, value: usize) -> Bytes from input.line",
                "visit<'b>(input: Row only { &prefix, &'b line }, value: usize) -> &'b [u8]",
            );
        compile(&source).unwrap();
        for (src, reason) in [
            (
                source.replace("&'b line", "&'a line"),
                "undeclared lifetime `'a`",
            ),
            (
                source.replace("&'b line", "&line"),
                "no borrowed input supplies",
            ),
            (
                source.replace("visit<'b>", "visit<'b, 'b>"),
                "duplicate lifetime",
            ),
            (
                source.replace("&prefix, &'b line", "&'b prefix, &line"),
                "does not match",
            ),
            (
                source.replace("&'b [u8] {", "&'b [u8] from input.line {"),
                "one return lifetime",
            ),
            (
                source.replace(
                    "type Access = Row only { &line",
                    "type Access = Row only { &'a line",
                ),
                "function signature",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn named_lifetimes_hold_each_possible_source_across_the_call() {
        let src = "
            fn choose<'a>(left: &'a [u8], right: &'a [u8], first: Bool) -> &'a [u8] {
                if first { left } else { right }
            }
            fn test(first: Bool) -> usize {
                let mut a = [0u8; 1];
                let mut b = [0u8; 1];
                let hit = choose(&a[0..1], &b[0..1], first);
                hit.len()
            }";
        compile(src).unwrap();
        for data in ["a", "b"] {
            let bad = src.replace("hit.len()", &format!("{data}[0] = 1u8; hit.len()"));
            let e = compile(&bad).err().unwrap();
            assert!(e.message.contains("invalidate borrowed bytes"), "{e:?}");
        }
        compile("fn id<'text>(a: &'text str) -> &'text str { a }").unwrap();
        compile("fn read<'buf>(a: &'buf mut [u8]) -> &'buf [u8] { &a[0..a.len()] }").unwrap();
    }
}

#[cfg(test)]
mod callback_sources {
    use crate::compiler::compile;

    #[test]
    fn callback_lifetimes_apply_to_the_forwarding_body_and_both_callers() {
        let src = include_str!("../tests/programs/callback-lifetimes.alu");
        for (src, why) in [
            (
                src.replace("key[0] = b'c'", "line[0] = b'c'"),
                "invalidate borrowed bytes",
            ),
            (
                src.replace("fn<'a>(&'a [u8], Bytes)", "fn<'a>(Bytes, &'a [u8])"),
                "callback `g`",
            ),
            (src.replace("fn<'a>", "fn"), "undeclared lifetime"),
            (
                src.replace("-> &'a [u8]", "-> &'line [u8]"),
                "undeclared lifetime",
            ),
            (src.replace("f(text, key)", "f(key, text)"), "escape"),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(why), "{err:?} expected {why}");
        }
        let src = src
            .replace("fn<'a>", "fn")
            .replace("fn forward(", "fn forward<'a>(");
        let err = compile(&src).err().unwrap();
        assert!(err.message.contains("undeclared lifetime"), "{err:?}");
    }
}

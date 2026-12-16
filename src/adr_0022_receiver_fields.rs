use crate::{
    adr_0021_typed_remainders::Selection,
    adr_0035_library_policies::Record,
    aliases::Aliases,
    data::{Span, Ty},
    diagnostic::{Error, Result},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MethodRoot {
    Record(usize),
    Enum(crate::aliases::EnumId),
}

// The original declaration owns its methods. The declared field set
// determines which remainders can supply the receiver at a call.
pub struct Method {
    pub scope: Span,
    pub root: MethodRoot,
    pub name: String,
    pub function: usize,
}

pub fn parameter(
    aliases: &Aliases,
    source: Record,
    fields: &[crate::adr_0023_mixed_field_borrows::Field],
) -> Result<Ty> {
    if let Some((_, site)) = fields.iter().find_map(|f| f.lifetime.as_ref()) {
        return Err(Error::new(
            site.clone(),
            "declare named lifetimes in the function signature",
        ));
    }
    let names = fields
        .iter()
        .map(|field| field.name.clone())
        .collect::<Vec<_>>();
    let selected = aliases.records.select(source, Selection::Only, &names)?;
    let decl = aliases.records.get(selected);
    let writes = aliases.writes.intern(
        decl.fields
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                fields
                    .iter()
                    .any(|field| {
                        field.name.0 == f.name
                            && field.access == crate::ownership::Access::Exclusive
                    })
                    .then_some(i)
            })
            .collect(),
    );
    // If the list names every field, a whole reference already
    // has exactly these permissions and supports whole-receiver calls.
    if aliases.records.get(selected).root == selected.id {
        Ok(Ty::SelfRef(selected, writes))
    } else {
        Ok(Ty::Fields(selected, writes))
    }
}

pub fn indices(aliases: &Aliases, source: Record, target: Ty, site: &Span) -> Result<Vec<usize>> {
    let input = aliases.records.get(source);
    let required = aliases.records.get(target.record().unwrap());
    if input.root != required.root {
        return Err(Error::new(
            site.clone(),
            format!(
                "expected a receiver from {}, found {}",
                required.name, input.name
            ),
        ));
    }
    required
        .fields
        .iter()
        .map(|field| {
            input.position(field).ok_or_else(|| {
                Error::new(
                    site.clone(),
                    format!("{} lacks required field `{}`", input.name, field.name),
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn receiver_fields_do_not_shadow_the_builtin_text_view() {
        compile(
            "
            struct str { n: usize }
            impl str { fn size(&self) -> usize { self.n } }
            fn length(x: &str) -> usize { x.len() }
        ",
        )
        .unwrap();
    }

    #[test]
    fn receiver_fields_register_parameterized_effects_before_checking_unused_methods() {
        let source = "
            effect Visit<T> { fn visit(value: T) -> Unit; }
            struct Row { n: usize, active: Bool }
            impl Row {
                fn send(self only { &n }) -> Unit needs Visit<usize> {
                    Visit<usize>.visit(self.n);
                }
            }";
        compile(source).unwrap();
        let err = compile(&source.replace("needs Visit<usize>", "needs Visit<Bool>"))
            .err()
            .unwrap();
        assert!(err.message.contains("Visit<usize>"), "{err:?}");
    }

    #[test]
    fn receiver_fields_keep_only_the_selected_view_live() {
        let source = "
            struct Row { a: Bytes, b: Bytes, n: usize }
            impl Row {
                fn view(self only { &READ }) -> Bytes from self { self.READ }
            }
            fn test() -> Unit {
                let mut a1 = [b'a'; 2];
                let mut b1 = [b'b'; 2];
                let row = Row { a: &a1[0..2], b: &b1[0..2], n: 1 };
                let bytes = row.view();
                WRITE1[0] = b'z';
                discard bytes.len();
            }";
        for read in ["a", "b"] {
            for write in ["a", "b"] {
                let code = source.replace("READ", read).replace("WRITE", write);
                let result = compile(&code);
                if read == write {
                    let err = result.err().unwrap();
                    assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
                } else {
                    result.unwrap();
                }
            }
        }
    }
}

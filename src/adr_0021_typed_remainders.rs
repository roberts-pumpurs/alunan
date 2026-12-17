use crate::{
    adr_0035_library_policies::{Declaration, Field, Record},
    data::{Span, Storage, Ty},
    diagnostic::{Error, Result},
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Selection {
    Only,
    Without,
}

// A split can introduce a type that has no source alias. Intern these
// alongside named structs so every consumer sees the same field layout.
#[derive(Default)]
pub struct Records(RefCell<Vec<Rc<Declaration>>>);

impl Records {
    pub fn name(&self, id: usize) -> String {
        self.0.borrow()[id].name.clone()
    }

    pub fn declaration_mismatch(&self, expected: Ty, actual: Ty, site: &Span) -> Option<Error> {
        let (Ty::Record(want), Ty::Record(got)) = (expected, actual) else {
            return None;
        };
        let want = self.get(want);
        let got = self.get(got);
        if want.span == got.span
            || crate::adr_0067_modules::readable(&want.name)
                != crate::adr_0067_modules::readable(&got.name)
        {
            return None;
        }
        Some(
            Error::new(
                site.clone(),
                format!("{} refers to a different struct declaration", got.name),
            )
            .related(want.span.clone(), "expected struct declared here")
            .related(got.span.clone(), "actual struct declared here"),
        )
    }

    pub fn by_id(&self, id: usize) -> Record {
        self.0.borrow()[id].record(id, [Some(0), Some(1)])
    }

    pub fn get(&self, record: Record) -> Rc<Declaration> {
        self.0.borrow()[record.id].clone()
    }

    pub fn root_name(&self, record: Record) -> String {
        let records = self.0.borrow();
        records[records[record.id].root].name.clone()
    }

    pub fn all(&self) -> impl DoubleEndedIterator<Item = Rc<Declaration>> + ExactSizeIterator {
        self.0.borrow().clone().into_iter()
    }

    pub fn original_fields(
        &self,
    ) -> impl Iterator<Item = Rc<crate::adr_0035_library_policies::Field>> {
        self.all()
            .enumerate()
            .filter(|(id, decl)| *id == decl.root)
            .flat_map(|(_, decl)| decl.fields.clone())
    }

    pub fn declare(&self, mut declaration: Declaration) -> Record {
        let mut records = self.0.borrow_mut();
        declaration.root = records.len();
        let record = declaration.record(declaration.root, [Some(0), Some(1)]);
        records.push(Rc::new(declaration));
        record
    }

    // A storage pair has the same layout and cleanup obligations as a
    // two-field struct. Only its positions and storage types identify it.
    pub fn storage_pair(&self, parts: [Storage; 2], span: &Span) -> Result<Record> {
        let brand = parts[0].brand;
        if parts[1].brand != brand {
            return Err(Error::new(
                span.clone(),
                "both owners in a pair must use the same allocator",
            ));
        }
        let types = parts.map(|s| Ty::Buffer(Storage { brand: 0, ..s }));
        let mut records = self.0.borrow_mut();
        if let Some((id, decl)) = records
            .iter()
            .enumerate()
            .find(|(_, decl)| decl.positional && decl.fields.iter().map(|f| f.ty).eq(types))
        {
            return Ok(decl.record(id, [Some(brand), None]));
        }
        let id = records.len();
        let declaration = Declaration {
            root: id,
            positional: true,
            name: format!("({}, {})", parts[0].name(), parts[1].name()),
            fields: types
                .into_iter()
                .enumerate()
                .map(|(i, ty)| {
                    Rc::new(Field {
                        name: i.to_string(),
                        scope: 0..usize::MAX,
                        ty,
                        requirement: None,
                    })
                })
                .collect(),
            copy: false,
            span: span.clone(),
        };
        let record = declaration.record(id, [Some(brand), None]);
        records.push(Rc::new(declaration));
        Ok(record)
    }

    pub fn select(
        &self,
        source: Record,
        selection: Selection,
        names: &[(String, Span)],
    ) -> Result<Record> {
        let input = self.get(source);
        let mut selected = vec![false; source.width];
        for (name, site) in names {
            let index = input.index(name, site)?;
            if selected[index] {
                return Err(Error::new(
                    site.clone(),
                    format!("duplicate field `{name}`"),
                ));
            }
            selected[index] = true;
        }
        let fields: Vec<_> = input
            .fields
            .iter()
            .zip(selected)
            .filter(|(_, chosen)| *chosen == matches!(selection, Selection::Only))
            .map(|(field, _)| field.clone())
            .collect();
        let selected = |decl: &Declaration, id| {
            let mut r = decl.record(id, source.brands);
            r.files = std::array::from_fn(|i| r.files[i].and(source.files[i]));
            r
        };
        let mut records = self.0.borrow_mut();
        // Field references come from the original declaration, in its
        // order. Removing a then b gives the same type as removing both.
        for (id, other) in records.iter().enumerate() {
            if other.root == input.root
                && other.fields.len() == fields.len()
                && other
                    .fields
                    .iter()
                    .zip(&fields)
                    .all(|(a, b)| Rc::ptr_eq(a, b))
            {
                return Ok(selected(other, id));
            }
        }
        let root = &records[input.root];
        let missing = root
            .fields
            .iter()
            .filter(|f| !fields.iter().any(|g| Rc::ptr_eq(f, g)))
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let declaration = Declaration {
            root: input.root,
            positional: false,
            name: format!("{} without {{ {missing} }}", root.name),
            fields,
            copy: input.copy,
            span: root.span.clone(),
        };
        let record = selected(&declaration, records.len());
        records.push(Rc::new(declaration));
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn nested_struct_cannot_hide_a_local_view_or_confuse_sibling_fields() {
        let declarations = "struct Outer { pair: Pair, n: usize }
            struct Pair { a: Bytes, b: Bytes }";
        let escape = format!(
            "{declarations}
            fn bad() -> Outer {{
                let local = [b'a'; 1];
                Outer {{ n: 1, pair: Pair {{ a: &local[0..0], b: &local[0..1] }} }}
            }}"
        );
        let err = compile(&escape).err().unwrap();
        assert!(err.message.contains("escape"), "{err:?}");

        let bounded = format!(
            "{declarations}
            fn difference(row: Outer) -> usize {{
                let {{ pair, n }} = move row;
                if pair.a.len() > n {{ return pair.a.len() - n; }}
                0
            }}"
        );
        compile(&bounded).unwrap();
        let err = compile(&bounded.replace("return pair.a", "return pair.b"))
            .err()
            .unwrap();
        assert!(
            err.message.contains("subtraction stays nonnegative"),
            "{err:?}"
        );
    }

    #[test]
    fn typed_remainders_guard_the_extracted_binding_only() {
        let source = "
            struct Row { a: Bytes, b: Bytes }
            type Checked = { x: Bytes | present(x) };
            fn present(x: Bytes) -> Bool { x.len() > 0 }
            fn show(x: Checked) -> usize { x.len() }
            fn test(row: Row) -> usize {
                let { a, SECOND } = move row;
                if present(a) { return show(ARG); }
                0
            }";
        for (binding, sibling) in [("b", "b"), ("..rest", "rest.b")] {
            let code = source.replace("SECOND", binding);
            compile(&code.replace("ARG", "a")).unwrap();
            let err = compile(&code.replace("ARG", sibling)).err().unwrap();
            assert!(err.message.contains("cannot prove present"), "{err:?}");
        }
    }

    #[test]
    fn typed_remainders_identify_the_same_fields_in_every_split_order() {
        let mut source = String::from(
            "struct Row { a: usize, b: usize, c: usize, last: Bool } type Answer = Row only { last };",
        );
        for (i, [a, b, c]) in [
            ["a", "b", "c"],
            ["a", "c", "b"],
            ["b", "a", "c"],
            ["b", "c", "a"],
            ["c", "a", "b"],
            ["c", "b", "a"],
        ]
        .into_iter()
        .enumerate()
        {
            source.push_str(&format!(
                "fn order{i}(row: Row) -> Answer {{
                let {{ {a}, ..r1 }} = move row;
                let {{ {b}, ..r2 }} = move r1;
                let {{ {c}, ..r3 }} = move r2;
                move r3
            }}"
            ));
        }
        compile(&source).unwrap();
    }

    #[test]
    fn typed_remainders_keep_selector_names_usable_in_expressions() {
        compile(
            "
        struct Row { only: usize, without: usize }
        type Last = Row only { without };
        fn test(a: usize, only: usize, without: usize) -> Bool {
            if a < without && a > only { return true; }
            if a > without { return false; }
            let row = Row { only: only, without: without };
            row.only == row.without
        }
    ",
        )
        .unwrap();
    }
}

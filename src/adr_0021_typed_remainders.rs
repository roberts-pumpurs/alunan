use crate::{
    adr_0035_library_policies::{Declaration, Record},
    data::Span,
    diagnostic::{Error, Result},
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy)]
pub enum Selection {
    Only,
    Without,
}

// A split can introduce a type that has no source alias. Intern these
// alongside named structs so every consumer sees the same field layout.
#[derive(Default)]
pub struct Records(RefCell<Vec<Rc<Declaration>>>);

impl Records {
    pub fn get(&self, record: Record) -> Rc<Declaration> {
        self.0.borrow()[record.id].clone()
    }

    pub fn root_name(&self, record: Record) -> String {
        let records = self.0.borrow();
        records[records[record.id].root].name.clone()
    }

    pub fn all(&self) -> impl Iterator<Item = Rc<Declaration>> {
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

    pub fn declare(&mut self, mut declaration: Declaration) -> Record {
        let records = self.0.get_mut();
        declaration.root = records.len();
        let record = declaration.record(declaration.root, 0);
        records.push(Rc::new(declaration));
        record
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
                return Ok(other.record(id, source.brand.unwrap_or_default()));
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
            name: format!("{} without {{ {missing} }}", root.name),
            fields,
            copy: input.copy,
            span: root.span.clone(),
        };
        let record = declaration.record(records.len(), source.brand.unwrap_or_default());
        records.push(Rc::new(declaration));
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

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

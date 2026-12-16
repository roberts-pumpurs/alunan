// A stored lifetime selects the fields that can supply an output.
// Expand a whole receiver to a complete list before resolving the
// method's lifetime names. The full list still uses one pointer.
use crate::{
    adr_0023_mixed_field_borrows::Field,
    data::Span,
    diagnostic::{Error, Result},
    ownership::Access,
    syntax::{Bound, Declaration, Generic, Header, Parameter, TypeName},
};
use std::collections::BTreeMap;

struct Stored {
    span: Span,
    arity: usize,
    fields: Vec<(String, Option<usize>)>,
}

impl Stored {
    fn permissions(&self, access: Access, arguments: &[(String, Span)]) -> Bound {
        Bound::BorrowFields(
            self.fields
                .iter()
                .map(|(name, slot)| Field {
                    // The declaration supplies these implicit names, even
                    // when the caller cannot project a private field.
                    name: (name.clone(), self.span.clone()),
                    access,
                    lifetime: slot.map(|i| arguments[i].clone()),
                })
                .collect(),
        )
    }

    fn check_arity(&self, name: &str, count: usize, site: &Span) -> Result<()> {
        if count != self.arity {
            return Err(Error::new(
                site.clone(),
                format!("expected {} lifetime arguments for {name}", self.arity),
            ));
        }
        Ok(())
    }
}

fn unique(names: &[(String, Span)]) -> Result<()> {
    for (i, (name, site)) in names.iter().enumerate() {
        if names[..i].iter().any(|(n, _)| n == name) {
            return Err(Error::new(
                site.clone(),
                format!("duplicate lifetime `{name}`"),
            ));
        }
    }
    Ok(())
}

pub fn expand(declarations: &mut [Declaration]) -> Result<()> {
    let mut records = BTreeMap::new();
    for declaration in &mut *declarations {
        let Declaration::Struct {
            name,
            span,
            lifetimes,
            fields,
            ..
        } = declaration
        else {
            continue;
        };
        if lifetimes.is_empty()
            && !fields
                .iter()
                .any(|field| matches!(field.ty.bound, Some(Bound::Lifetime(..))))
        {
            continue;
        }
        unique(lifetimes)?;
        let mut stored = Stored {
            span: span.clone(),
            arity: lifetimes.len(),
            fields: Vec::new(),
        };
        for crate::syntax::StructField {
            name: field, ty, ..
        } in fields
        {
            let slot = if let Some((life, site)) = super::take_lifetime(ty) {
                Some(
                    lifetimes
                        .iter()
                        .position(|(n, _)| *n == life)
                        .ok_or_else(|| {
                            Error::new(site, format!("undeclared lifetime `{life}` on {name}"))
                        })?,
                )
            } else {
                None
            };
            stored.fields.push((field.clone(), slot));
        }
        if !lifetimes.is_empty() {
            records.insert(name.clone(), stored);
        }
    }
    for declaration in &mut *declarations {
        let Declaration::Impl {
            bound: None,
            record,
            lifetimes,
            arguments,
            methods,
            span,
            ..
        } = declaration
        else {
            continue;
        };
        let Some(stored) = records.get(record) else {
            if !arguments.is_empty() {
                return Err(Error::new(
                    span.clone(),
                    format!("{record} declares no stored lifetimes"),
                ));
            }
            continue;
        };
        unique(lifetimes)?;
        stored.check_arity(record, arguments.len(), span)?;
        for (life, site) in arguments.iter() {
            if !lifetimes.iter().any(|(name, _)| name == life) {
                return Err(Error::new(
                    site.clone(),
                    format!("undeclared lifetime `{life}` on impl"),
                ));
            }
        }
        for method in methods {
            let header = &mut method.header;
            header
                .generics
                .extend(lifetimes.iter().map(|(name, _)| Generic {
                    arguments: vec![],
                    name: name.clone(),
                    bound: None,
                }));
            let Some(Parameter::Value { ty, .. }) = header.params.first_mut() else {
                continue;
            };
            if ty.bound.is_some() {
                continue;
            }
            if !ty.args.is_empty() && matches!(ty.name.as_str(), "&Self" | "&mut Self") {
                return Err(Error::new(
                    ty.span.clone(),
                    "expected a receiver without type arguments",
                ));
            }
            let access = match ty.name.as_str() {
                "&Self" => Access::Shared,
                "&mut Self" => Access::Exclusive,
                _ => continue,
            };
            ty.name = "&Self".into();
            ty.bound = Some(stored.permissions(access, arguments));
        }
    }

    // Expand stored arguments in the scope that binds them. A callback
    // has its own lifetime parameters, independent of the enclosing header.
    let expand_type = |ty: &mut TypeName, declared: &dyn Fn(&str) -> bool| -> Result<()> {
        let Some(Bound::Stored(access, args)) = &ty.bound else {
            return Ok(());
        };
        let stored = records.get(&ty.name).ok_or_else(|| {
            Error::new(
                ty.span.clone(),
                format!("{} declares no stored lifetimes", ty.name),
            )
        })?;
        stored.check_arity(&ty.name, args.len(), &ty.span)?;
        for (life, site) in args {
            if !declared(life) {
                return Err(Error::new(
                    site.clone(),
                    format!("undeclared lifetime `{life}` on {}", ty.name),
                ));
            }
        }
        ty.bound = Some(match access {
            Some(mode) => stored.permissions(*mode, args),
            None => Bound::ValueFields(
                stored
                    .fields
                    .iter()
                    .filter_map(|(name, slot)| slot.map(|i| (name.clone(), args[i].clone())))
                    .collect(),
            ),
        });
        Ok(())
    };
    let resolve = |header: &mut Header| -> Result<()> {
        for param in &mut header.params {
            match param {
                Parameter::Value { ty, .. } => {
                    expand_type(ty, &|life| header.generics.iter().any(|g| g.name == life))?
                }
                Parameter::Callback {
                    params, lifetimes, ..
                } => {
                    for ty in params {
                        expand_type(ty, &|life| lifetimes.iter().any(|(name, _)| name == life))?;
                    }
                }
            }
        }
        super::name_sources(header)
    };
    for decl in declarations {
        match decl {
            Declaration::Function(f) => resolve(&mut f.header)?,
            Declaration::Impl { methods, .. } | Declaration::Handler { methods, .. } => {
                for f in methods {
                    resolve(&mut f.header)?;
                }
            }
            Declaration::Trait { methods, .. }
            | Declaration::Effect {
                operations: methods,
                ..
            } => {
                for header in methods {
                    resolve(header)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn stored_lifetimes_bind_by_position_and_check_unused_declarations() {
        let src = include_str!("../../tests/programs/window.alu");
        let (record, rest) = src.split_once('\n').unwrap();
        compile(&format!("{rest}\n{record}")).unwrap();
        for (src, reason) in [
            (
                src.replace("Window<'data, 'key>", "Window<'data, 'data>"),
                "duplicate lifetime",
            ),
            (
                src.replace("Window<'line, 'k>", "Window<'k>"),
                "expected 2 lifetime arguments",
            ),
            (
                src.replace("impl<'k, 'line>", "impl<'k, 'other>"),
                "undeclared lifetime",
            ),
            (
                src.replace("&'key [u8]", "&'wrong [u8]"),
                "undeclared lifetime",
            ),
            (
                src.replace("Window<'line, 'k>", "Window<'k, 'line>"),
                "self.bytes",
            ),
            (src.replace("self.bytes }", "self.key }"), "self.key"),
            (
                src.replace("-> &'line [u8]", "-> &[u8]"),
                "ambiguous borrow",
            ),
            (
                src.replace("-> &'line [u8]", "-> &'data [u8]"),
                "undeclared lifetime",
            ),
            (
                src.replace("fn bytes(", "fn bytes<'line>("),
                "duplicate lifetime",
            ),
            (
                src.replace("let mut line = [b'x'; 2];", "")
                    .replace("let window =", "let line = [b'x'; 2]; let window =")
                    .replace("line[0] = b'y';", ""),
                "outlive the array",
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
    fn stored_lifetimes_protect_every_field_with_the_same_lifetime() {
        let src = include_str!("../../tests/programs/window.alu")
            .replace("&'key [u8]", "&'data [u8]")
            .replace("Window<'data, 'key>", "Window<'data>")
            .replace(
                "impl<'k, 'line> Window<'line, 'k>",
                "impl<'line> Window<'line>",
            );
        let ok = src.replace("prefix[0] = b'q';", "");
        compile(&ok).unwrap();
        for name in ["line", "prefix"] {
            let hit = ok.replace(
                "discard Stdout.line(hit);",
                &format!("{name}[0] = 0u8; discard Stdout.line(hit);"),
            );
            let e = compile(&hit).err().unwrap();
            assert!(e.message.contains("invalidate borrowed bytes"), "{e:?}");
        }
    }
}

#[cfg(test)]
mod stored_allocator {
    use crate::compiler::compile;

    #[test]
    fn growth_or_clear_invalidates_only_views_into_the_changed_storage() {
        let template = "
          struct Query<'a, 'b, A> {
              text: &'a [u8], left: Buffer<A>, key: &'b [u8], right: Buffer<A>
          }
          impl<'key, 'input, S> Query<'input, 'key, S> {
              fn update(&mut self, pool: &mut Allocator<S>) -> Unit needs Alloc<S>, Free<S>, Stdout {
                  let view = self.SOURCE;
                  CHANGE;
                  discard Stdout.line(view);
              }
          }";
        for source in ["text", "left.bytes()", "key", "right.bytes()"] {
            for target in ["left", "right"] {
                for update in [
                    format!("self.{target}.clear()"),
                    format!("discard appendGrowing(&mut self.{target}, self.key, pool)"),
                    format!("discard appendWithinCapacity(&mut self.{target}, self.text)"),
                ] {
                    let src = template
                        .replace("SOURCE", source)
                        .replace("CHANGE", &update);
                    let result = compile(&src);
                    if source.starts_with(target) {
                        let error = result.err().unwrap();
                        assert!(
                            error.message.contains("invalidate borrowed bytes"),
                            "{src} {error:?}"
                        );
                    } else {
                        result.unwrap_or_else(|e| panic!("{src} {e:?}"));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod window_value {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../../tests/programs/window-value.alu");
    const OWNER: &str = include_str!("../../tests/programs/window-consume.alu");

    #[test]
    fn by_value_and_callback_contracts_track_fields_and_moves() {
        let wrong = include_str!("../../tests/programs/window-value-wrong.alu");
        let err = compile(wrong).err().unwrap();
        assert_eq!(&wrong[err.span], "view.key");
        assert!(err.message.contains("outside the declared return sources"));
        compile(SOURCE).unwrap();
        for (old, new, reason) in [
            ("prefix[0] =", "line[0] =", "invalidate borrowed bytes"),
            (
                "prefix[0] =",
                "discard Stdout.line(window.key); prefix[0] =",
                "moved struct",
            ),
            (
                "Window<'x, 'y>",
                "Window<'y, 'x>",
                "callback `select` does not match",
            ),
            (
                "Window<'a, 'b>",
                "Window<'a, 'a>",
                "invalidate borrowed bytes",
            ),
            ("Window<'a, 'b>", "Window<'b, 'a>", "window.bytes"),
            (
                "Window<'line, 'k>",
                "Window<'line>",
                "expected 2 lifetime arguments",
            ),
            ("select<'k, 'line>", "select<'line>", "undeclared lifetime"),
            ("-> &'line [u8]", "-> Bytes", "ambiguous borrow from view"),
            (
                "-> &'line [u8]",
                "-> Bytes from view.count",
                "not a stored borrow",
            ),
        ] {
            let err = compile(&SOURCE.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }

    #[test]
    fn consuming_an_owner_cannot_lend_its_storage_or_skip_release() {
        compile(OWNER).unwrap();
        for (old, new, reason) in [
            (
                "-> &'a [u8]",
                "-> Bytes from line.scratch",
                "not a stored borrow",
            ),
            (
                "Buffer.free(move scratch, pool);",
                "",
                "without Buffer.free",
            ),
            (
                "discard Stdout.line",
                "data[0] = b'b'; discard Stdout.line",
                "invalidate borrowed bytes",
            ),
            (
                "let { text, scratch } = move line;\n    Buffer.free(move scratch, pool);\n    text",
                "let old = line.scratch.bytes(); let { text, scratch } = move line; Buffer.free(move scratch, pool); old",
                "line.scratch",
            ),
        ] {
            let err = compile(&OWNER.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }
}

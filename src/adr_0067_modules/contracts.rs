//! Check resolved signatures before aliases and predicates disappear.
//! A private alias can abbreviate a public type, but cannot hide a private one.
use super::{Map, Set};
use crate::{
    data::Span,
    diagnostic::{Error, Result},
    explicit::sources::Visibility,
    syntax::{Bound, Declaration as D, Generic, Header, LimitExpr, Parameter, TypeName},
};

#[derive(Default)]
struct References<'a>(Vec<(&'a str, &'a Span)>);

impl<'a> References<'a> {
    fn argument(&mut self, expr: &'a LimitExpr, span: &'a Span) {
        if let LimitExpr::Call(name, args) = expr {
            self.0.push((name, span));
            for arg in args {
                self.argument(arg, span);
            }
        }
    }

    fn ty(&mut self, ty: &'a TypeName) {
        let name = ty
            .name
            .strip_prefix("&mut ")
            .or_else(|| ty.name.strip_prefix('&'))
            .unwrap_or(&ty.name);
        self.0.push((name, &ty.span));
        for arg in &ty.args {
            self.ty(arg);
        }
        match &ty.bound {
            Some(Bound::Predicate {
                function, policy, ..
            }) => {
                self.0.push((function, &ty.span));
                if let Some((name, span)) = policy {
                    self.0.push((name, span));
                }
            }
            Some(Bound::Apply(args)) => {
                for arg in args {
                    self.argument(arg, &ty.span);
                }
            }
            _ => {}
        }
    }

    fn generic(&mut self, param: &'a Generic) {
        if let Some((name, span)) = &param.bound {
            self.0.push((name, span));
        }
    }

    fn header(&mut self, h: &'a Header) {
        for g in &h.generics {
            self.generic(g);
        }
        for p in &h.params {
            match p {
                Parameter::Value { ty, .. } => self.ty(ty),
                Parameter::Callback { params, result, .. } => {
                    for ty in params.iter().chain(result) {
                        self.ty(ty);
                    }
                }
            }
        }
        self.ty(&h.result);
        for need in &h.needs {
            self.ty(&need.ty);
        }
    }
}

pub fn check_exports(items: &[D], visibility: &Visibility, exports: &Set<String>) -> Result<()> {
    // An impl can spell its receiver with a private alias of a public record.
    let targets = items
        .iter()
        .filter_map(|d| match d {
            D::Alias { name, ty, .. } => Some((name.as_str(), ty.name.as_str())),
            _ => None,
        })
        .collect::<Map<_, _>>();
    let exported_record = |record: &str| {
        let mut seen = Set::new();
        let mut name = record;
        while seen.insert(name) {
            if exports.contains(name) {
                return true;
            }
            let Some(target) = targets.get(name) else {
                break;
            };
            name = target;
        }
        false
    };
    let mut declared = Map::new();
    let mut aliases = Map::new();
    let mut required = References::default();
    for d in items {
        let (name, span) = match d {
            D::Alias { name, span, .. }
            | D::PolicyAlias { name, span, .. }
            | D::Constants { name, span, .. }
            | D::Struct { name, span, .. }
            | D::Enum { name, span, .. }
            | D::Effects { name, span, .. }
            | D::Trait { name, span, .. }
            | D::Effect { name, span, .. }
            | D::Handler { name, span, .. } => (name, span),
            D::Function(f) => (&f.header.name, &f.header.span),
            D::Impl {
                record,
                methods,
                bound,
                effects,
                ..
            } => {
                if exported_record(record) {
                    if let Some(tr) = bound {
                        if exports.contains(tr) {
                            for need in effects.iter().flatten() {
                                required.ty(&need.ty);
                            }
                        }
                    } else {
                        for f in methods {
                            if visibility.exported_member(f.public, f.header.span.start) {
                                required.header(&f.header);
                            }
                        }
                    }
                }
                continue;
            }
            D::Import { .. } => continue,
        };
        if visibility.toolchain(span) {
            continue;
        }
        declared.insert(name.as_str(), span);
        let mut refs = References::default();
        match d {
            D::Alias { ty, .. } => refs.ty(ty),
            D::PolicyAlias { contract, ty, .. } => {
                refs.0.push((contract, span));
                refs.ty(ty);
            }
            D::Effects { members, .. } => {
                for ty in members {
                    refs.ty(ty);
                }
            }
            _ if !exports.contains(name) => continue,
            D::Constants {
                contract, members, ..
            } => {
                if let Some(tr) = contract {
                    refs.0.push((tr, span));
                }
                for m in members {
                    refs.ty(&m.ty);
                }
            }
            D::Function(f) => refs.header(&f.header),
            D::Struct { fields, .. } => {
                for field in fields {
                    if visibility.exported_member(field.public, field.position) {
                        refs.ty(&field.ty);
                    }
                }
            }
            D::Enum { variants, .. } => {
                for ty in variants.iter().flat_map(|v| &v.payload) {
                    refs.ty(ty);
                }
            }
            D::Trait { methods, .. } => {
                for h in methods {
                    refs.header(h);
                }
            }
            D::Effect {
                parameter,
                operations,
                ..
            } => {
                if let Some(param) = parameter {
                    refs.generic(param);
                }
                for h in operations {
                    refs.header(h);
                }
            }
            D::Handler {
                captures,
                effect,
                methods,
                ..
            } => {
                refs.ty(effect);
                for param in captures {
                    refs.ty(&param.ty);
                }
                for f in methods {
                    refs.header(&f.header);
                }
            }
            D::Impl { .. } | D::Import { .. } => unreachable!(),
        }
        if exports.contains(name) {
            required.0.extend(refs.0);
        } else {
            aliases.insert(name.as_str(), refs);
        }
    }
    let mut seen = Set::new();
    while let Some((name, site)) = required.0.pop() {
        if exports.contains(name) || !seen.insert(name) {
            continue;
        }
        if let Some(alias) = aliases.get(name) {
            required.0.extend(&alias.0);
        } else if let Some(decl) = declared.get(name) {
            return Err(Error::new(
                site.clone(),
                format!("public contract has no public path to `{name}`"),
            )
            .related(
                (*decl).clone(),
                "export this declaration or change the contract",
            ));
        }
    }
    Ok(())
}

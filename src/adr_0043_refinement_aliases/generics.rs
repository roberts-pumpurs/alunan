//! Ordinary value parameters are inferred only through other value types.
//! Allocator identities, grants, lifetimes and policies keep their own scopes.
use super::{Aliases, StructField, TypeName, reserved_type};
use crate::{
    adr_0035_library_policies::{Declaration, Field, Record},
    data::{Span, Ty},
    diagnostic::{Error, Result},
};
use std::{cell::RefCell, rc::Rc};

pub enum Pattern {
    Fixed(Ty),
    Parameter(usize),
    Applied(String, Vec<Pattern>),
}

pub fn value(ty: Ty, span: &Span) -> Result<Ty> {
    match ty {
        Ty::Bool
        | Ty::U8
        | Ty::U32
        | Ty::U64
        | Ty::I64
        | Ty::Float
        | Ty::Usize
        | Ty::Int
        | Ty::Unit
        | Ty::Enum(_) => Ok(ty),
        Ty::Record(r) if !r.borrowed && !ty.owns_resource() => Ok(ty),
        _ => Err(Error::new(
            span.clone(),
            "a type parameter requires a scalar, fieldless enum or struct without borrowed views or owned resources",
        )),
    }
}

pub fn specialized_name(aliases: &Aliases, name: &str, args: &[Ty]) -> String {
    let args = args.iter().map(|t| t.name(aliases)).collect::<Vec<_>>();
    format!("{name}<{}>", args.join(", "))
}

impl Pattern {
    pub fn resolve(aliases: &Aliases, parameters: &[String], t: &TypeName) -> Result<Self> {
        if t.bound.is_some() {
            return Err(Error::new(t.span.clone(), "expected a plain value type"));
        }
        if let Some(i) = parameters.iter().position(|p| p == &t.name) {
            if !t.args.is_empty() {
                return Err(Error::new(
                    t.span.clone(),
                    "a type parameter takes no arguments",
                ));
            }
            return Ok(Self::Parameter(i));
        }
        if let Some(template) = aliases.generic_records.get(&t.name) {
            if template.parameters.len() != t.args.len() {
                return Err(Error::new(
                    t.span.clone(),
                    format!(
                        "{} expects {} type arguments",
                        t.name,
                        template.parameters.len()
                    ),
                ));
            }
            let args = t
                .args
                .iter()
                .map(|arg| Self::resolve(aliases, parameters, arg))
                .collect::<Result<_>>()?;
            return Ok(Self::Applied(t.name.clone(), args));
        }
        Ok(Self::Fixed(value(aliases.ty(t)?, &t.span)?))
    }

    pub fn uses(&self, index: usize) -> bool {
        match self {
            Self::Fixed(_) => false,
            Self::Parameter(i) => *i == index,
            Self::Applied(_, args) => args.iter().any(|arg| arg.uses(index)),
        }
    }

    pub fn substitute(&self, aliases: &Aliases, args: &[Option<Ty>]) -> Result<Option<Ty>> {
        match self {
            Self::Fixed(ty) => Ok(Some(*ty)),
            Self::Parameter(i) => Ok(args[*i]),
            Self::Applied(name, patterns) => {
                let mut types = Vec::new();
                for pattern in patterns {
                    let Some(ty) = pattern.substitute(aliases, args)? else {
                        return Ok(None);
                    };
                    types.push(ty);
                }
                aliases.generic_records[name]
                    .instantiate(aliases, &types)
                    .map(|r| Some(Ty::Record(r)))
            }
        }
    }

    pub fn infer(
        &self,
        aliases: &Aliases,
        args: &mut [Option<Ty>],
        actual: Ty,
        span: &Span,
    ) -> Result<()> {
        if let Some(expected) = self.substitute(aliases, args)? {
            if expected != actual {
                return Err(Error::new(
                    span.clone(),
                    format!(
                        "expected {}, found {}",
                        expected.name(aliases),
                        actual.name(aliases)
                    ),
                ));
            }
            return Ok(());
        }
        match self {
            Self::Parameter(i) => args[*i] = Some(value(actual, span)?),
            Self::Applied(name, patterns) => {
                let Some(types) = aliases.generic_records[name].arguments(actual) else {
                    return Err(Error::new(
                        span.clone(),
                        format!("expected {name}, found {}", actual.name(aliases)),
                    ));
                };
                for (pattern, ty) in patterns.iter().zip(types) {
                    pattern.infer(aliases, args, ty, span)?;
                }
            }
            Self::Fixed(_) => unreachable!(),
        }
        Ok(())
    }
}

pub struct Template {
    name: String,
    span: Span,
    copy: bool,
    pub parameters: Vec<String>,
    pub fields: Vec<(StructField, Pattern)>,
    instances: RefCell<Vec<(Vec<Ty>, Record)>>,
}

impl Template {
    pub(super) fn declare(
        aliases: &Aliases,
        name: &str,
        parameters: Vec<String>,
        fields: Vec<StructField>,
        copy: bool,
        span: Span,
    ) -> Result<Self> {
        if reserved_type(name) {
            return Err(Error::new(span, format!("cannot redefine {name}")));
        }
        let fields = Error::collect(fields.into_iter().map(|field| {
            let pattern = Pattern::resolve(aliases, &parameters, &field.ty)?;
            Ok((field, pattern))
        }))?;
        for (i, param) in parameters.iter().enumerate() {
            if parameters[..i].contains(param) || !fields.iter().any(|(_, p)| p.uses(i)) {
                return Err(Error::new(
                    span,
                    format!("duplicate or unused type parameter `{param}`"),
                ));
            }
        }
        Ok(Self {
            name: name.to_owned(),
            span,
            copy,
            parameters,
            fields,
            instances: RefCell::default(),
        })
    }

    pub fn arguments(&self, ty: Ty) -> Option<Vec<Ty>> {
        self.instances
            .borrow()
            .iter()
            .find(|(_, r)| Ty::Record(*r) == ty)
            .map(|(args, _)| args.clone())
    }

    pub fn instantiate(&self, aliases: &Aliases, types: &[Ty]) -> Result<Record> {
        if let Some((_, record)) = self
            .instances
            .borrow()
            .iter()
            .find(|(args, _)| args == types)
        {
            return Ok(*record);
        }
        let args = types.iter().copied().map(Some).collect::<Vec<_>>();
        let mut fields = Vec::new();
        for (field, pattern) in &self.fields {
            let ty = pattern.substitute(aliases, &args)?.unwrap();
            let concrete = Field {
                name: field.name.clone(),
                scope: aliases
                    .visibility
                    .member_scope(field.public, field.position),
                ty,
                requirement: None,
            };
            super::check_copy(aliases, self.copy, &concrete, &field.ty.span)?;
            fields.push(Rc::new(concrete));
        }
        let record = aliases.records.declare(Declaration {
            name: specialized_name(aliases, &self.name, types),
            positional: false,
            root: 0,
            fields,
            copy: self.copy,
            span: self.span.clone(),
        });
        self.instances.borrow_mut().push((types.to_vec(), record));
        Ok(record)
    }
}

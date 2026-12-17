//! Ordinary value parameters are inferred only through other value types.
//! Allocator identities, grants, lifetimes and policies keep their own scopes.
use super::{Aliases, StructField, TypeName, reserved_type};
use crate::{
    adr_0035_library_policies::{Declaration, Field, Record},
    data::{ParameterType, Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Function, Header, Parameter, Stmt},
};
use std::{cell::RefCell, rc::Rc};

pub enum Pattern {
    Fixed(Ty),
    Parameter(usize),
    Applied(String, Vec<Pattern>),
}

fn value(ty: Ty, span: &Span) -> Result<Ty> {
    match ty {
        Ty::Parameter(ParameterType::Value(_) | ParameterType::Copy(_))
        | Ty::Bool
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
            if reserved_type(&t.name) {
                return Err(Error::new(
                    t.span.clone(),
                    format!("cannot redefine {}", t.name),
                ));
            }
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
                        "{} expects {} type argument{}",
                        t.name,
                        template.parameters.len(),
                        if template.parameters.len() == 1 {
                            ""
                        } else {
                            "s"
                        }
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
        if matches!(
            t.name.as_str(),
            "Buffer" | "String" | "Sequence" | "Allocator" | "AppendFile" | "ReadFile"
        ) {
            return Err(Error::new(
                t.span.clone(),
                "ordinary type arguments cannot own storage or files",
            ));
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
                if let Some(error) = aliases.records.declaration_mismatch(expected, actual, span) {
                    return Err(error);
                }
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
                let template = &aliases.generic_records[name];
                let Some(types) = template.arguments(actual) else {
                    return Err(Error::new(
                        span.clone(),
                        format!("expected {name}, found {}", actual.name(aliases)),
                    )
                    .related(template.span.clone(), "expected struct declared here"));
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
        let template = Self {
            name: name.to_owned(),
            span,
            copy,
            parameters,
            fields,
            instances: RefCell::default(),
        };
        if copy {
            let args = (0..template.parameters.len())
                .map(|i| Ty::Parameter(ParameterType::Value(i)))
                .collect::<Vec<_>>();
            template.instantiate(aliases, &args)?;
        }
        Ok(template)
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

// Only follow applications of ordinary records. In Buffer<A>, AppendFile<P>
// and similar types the argument belongs to a different namespace.
pub fn uses_parameter(t: &TypeName, parameters: &[String], record: &impl Fn(&str) -> bool) -> bool {
    parameters.contains(&t.name)
        || record(&t.name)
            && t.args
                .iter()
                .any(|arg| uses_parameter(arg, parameters, record))
}

pub enum Input {
    Value(Pattern),
    Slice(usize),
    Callback {
        name: String,
        operation: Box<Header>,
        params: Vec<Pattern>,
        result: Pattern,
    },
}

pub struct GenericFunction {
    pub header: Header,
    pub parameters: Vec<String>,
    pub abstract_types: Vec<Ty>,
    pub inputs: Vec<Input>,
    pub output: Pattern,
    pub body: Vec<Stmt>,
}

impl GenericFunction {
    pub fn resolve(aliases: &Aliases, f: Function) -> Result<Self> {
        let Function {
            mut header, body, ..
        } = f;
        if header.name == "main"
            || header.generics.iter().any(|g| {
                !g.arguments.is_empty() || g.bound.as_ref().is_some_and(|(b, _)| b != "Copy")
            })
        {
            return Err(Error::new(
                header.span,
                "ordinary type parameters require a helper with no bound or a Copy bound",
            ));
        }
        let abstract_types = header
            .generics
            .iter()
            .enumerate()
            .map(|(i, g)| {
                Ty::Parameter(if g.bound.is_some() {
                    ParameterType::Copy(i)
                } else {
                    ParameterType::Value(i)
                })
            })
            .collect::<Vec<_>>();
        let parameters: Vec<_> = std::mem::take(&mut header.generics)
            .into_iter()
            .map(|g| g.name)
            .collect();
        let mut names = std::collections::BTreeSet::new();
        let pattern = |ty: &TypeName| Pattern::resolve(aliases, &parameters, ty);
        let inputs = Error::collect(std::mem::take(&mut header.params).into_iter().map(|param| {
            let name = match &param {
                Parameter::Value { name, .. } | Parameter::Callback { name, .. } => name,
            };
            if !names.insert(name.clone()) {
                return Err(Error::new(header.span.clone(), "duplicate parameter"));
            }
            match param {
                Parameter::Value {
                    ref ty, mutable, ..
                } => {
                    if mutable {
                        return Err(Error::new(
                            ty.span.clone(),
                            "ordinary generic parameters cannot own mutable storage",
                        ));
                    }
                    let input = if ty.name == "&[]"
                        && ty.bound.is_none()
                        && let [element] = ty.args.as_slice()
                        && let Pattern::Parameter(i) = pattern(element)?
                    {
                        if !matches!(abstract_types[i], Ty::Parameter(ParameterType::Copy(_))) {
                            return Err(Error::new(
                                element.span.clone(),
                                format!(
                                    "slice elements must implement Copy, declare `{}: Copy`",
                                    parameters[i]
                                ),
                            ));
                        }
                        Input::Slice(i)
                    } else {
                        Input::Value(pattern(ty)?)
                    };
                    header.params.push(param);
                    Ok(input)
                }
                Parameter::Callback {
                    name,
                    lifetimes,
                    params,
                    result,
                    variable,
                    forbids,
                    span,
                } => {
                    if !lifetimes.is_empty() || variable.is_some() {
                        return Err(Error::new(
                            span,
                            "ordinary generic helpers require effect-free value callbacks",
                        ));
                    }
                    let inputs = Error::collect(params.iter().map(pattern))?;
                    let operation =
                        Header::callback("invoke".into(), lifetimes, params, result, forbids, span);
                    let result = pattern(&operation.result)?;
                    Ok(Input::Callback {
                        name,
                        operation: Box::new(operation),
                        params: inputs,
                        result,
                    })
                }
            }
        }))?;
        for (i, name) in parameters.iter().enumerate() {
            if parameters[..i].contains(name)
                || !inputs.iter().any(|input| match input {
                    Input::Value(p) => p.uses(i),
                    Input::Slice(slot) => i == *slot,
                    Input::Callback { .. } => false,
                })
            {
                return Err(Error::new(
                    header.span,
                    format!(
                        "expected a distinct type parameter `{name}` inferred from a value argument"
                    ),
                ));
            }
        }
        let output = pattern(&header.result)?;
        Ok(Self {
            header,
            parameters,
            abstract_types,
            inputs,
            output,
            body,
        })
    }
}

// Predicates refer to function indices before signatures are resolved.
// Remove templates before assigning those indices.
pub fn partition(
    declarations: &[(String, super::Pending)],
    functions: Vec<Function>,
) -> (Vec<Function>, Vec<Function>) {
    let mut records = std::collections::BTreeSet::new();
    loop {
        let before = records.len();
        for (name, decl) in declarations {
            if let super::Pending::Struct {
                parameters, fields, ..
            } = decl
                && fields
                    .iter()
                    .any(|f| uses_parameter(&f.ty, parameters, &|n| records.contains(n)))
            {
                records.insert(name.as_str());
            }
        }
        if before == records.len() {
            break;
        }
    }
    functions.into_iter().partition(|f| {
        let parameters = f
            .header
            .generics
            .iter()
            .filter(|g| g.bound.as_ref().is_none_or(|(b, _)| b == "Copy"))
            .map(|g| g.name.clone())
            .collect::<Vec<_>>();
        let ordinary =
            |t: &TypeName| uses_parameter(t, &parameters, &|n| records.contains(n) || n == "&[]");
        !parameters.is_empty()
            && (ordinary(&f.header.result)
                || f.header
                    .params
                    .iter()
                    .any(|param| matches!(param, Parameter::Value { ty, .. } if ordinary(ty))))
    })
}

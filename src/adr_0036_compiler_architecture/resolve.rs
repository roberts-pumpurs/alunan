use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Definitions, Effect, Handler, Service},
    syntax::{Declaration, Function, Header, Stmt, TypeName},
};

pub(super) fn binding(defs: &Definitions, name: &str, span: &Span) -> Result<()> {
    if matches!(name, "Ok" | "Err" | "WriteError" | "ReadError") || defs.effect(name).is_some() {
        return Err(Error::new(span.clone(), format!("reserved name `{name}`")));
    }
    Ok(())
}

fn ty(t: &TypeName) -> Result<Ty> {
    if t.bound.is_some() {
        return Err(Error::new(
            t.span.clone(),
            "expected a read count refinement on the return type",
        ));
    }
    match (t.name.as_str(), t.args.as_slice()) {
        ("Unit", []) => Ok(Ty::Unit),
        ("Bool", []) => Ok(Ty::Bool),
        ("Bytes", []) => Ok(Ty::Bytes),
        ("u8", []) => Ok(Ty::U8),
        ("usize", []) => Ok(Ty::Usize),
        ("Result", [value, err])
            if err.name == "ReadError"
                && err.args.is_empty()
                && err.bound.is_none()
                && ty(value)? == Ty::Usize =>
        {
            Ok(Ty::ReadResult)
        }
        ("Result", [value, err])
            if err.name == "|"
                && ty(value)? == Ty::Bool
                && err
                    .args
                    .iter()
                    .all(|e| e.args.is_empty() && e.bound.is_none())
                && matches!(
                    (err.args[0].name.as_str(), err.args[1].name.as_str()),
                    ("ReadError", "WriteError") | ("WriteError", "ReadError")
                ) =>
        {
            Ok(Ty::SearchResult)
        }
        ("Result", [value, err])
            if err.name == "WriteError" && err.args.is_empty() && err.bound.is_none() =>
        {
            match ty(value)? {
                Ty::Unit => Ok(Ty::WriteResult),
                Ty::Bool => Ok(Ty::ReportResult),
                _ => Err(Error::new(value.span.clone(), "expected Bool or Unit")),
            }
        }
        _ => Err(Error::new(
            t.span.clone(),
            format!("unsupported type `{}`", t.name),
        )),
    }
}

fn signature(defs: &Definitions, header: Header) -> Result<Signature> {
    let Header {
        name,
        span,
        params: raw_params,
        needs: raw_needs,
        mut result,
    } = header;
    let mut params = Vec::new();
    for (param, t) in raw_params {
        binding(defs, &param, &span)?;
        if params.iter().any(|(n, _)| *n == param) {
            return Err(Error::new(span, "duplicate parameter"));
        }
        let parameter = if t.name == "&mut [u8]" {
            Ty::ByteArray
        } else {
            ty(&t)?
        };
        params.push((param, parameter));
    }
    let mut needs = Vec::new();
    for t in raw_needs {
        let Some(effect) = defs
            .effect(&t.name)
            .filter(|_| t.args.is_empty() && t.bound.is_none())
        else {
            return Err(Error::new(
                t.span,
                format!("unsupported effect `{}`", t.name),
            ));
        };
        if needs.contains(&effect) {
            return Err(Error::new(t.span, "duplicate effect"));
        }
        needs.push(effect);
    }
    let read_bound = crate::refinements::read_bound(&mut result, &params)?;
    Ok(Signature {
        captures: Vec::new(),
        name,
        params,
        result: ty(&result)?,
        read_bound,
        needs,
        span,
    })
}

#[derive(Default)]
pub struct Resolved {
    pub defs: Definitions,
    pub signatures: Vec<Signature>,
    pub trees: Vec<Vec<Stmt>>,
}

impl Resolved {
    fn add(&mut self, sig: Signature, body: Vec<Stmt>) -> usize {
        let index = self.signatures.len();
        self.signatures.push(sig);
        self.trees.push(body);
        index
    }

    fn handler(
        &mut self,
        name: String,
        raw_captures: Vec<(String, TypeName)>,
        effect: String,
        methods: Vec<Function>,
        span: Span,
    ) -> Result<()> {
        let Some(Effect::User(id)) = self.defs.effect(&effect) else {
            return Err(Error::new(
                span,
                format!("expected a user-defined effect, found `{effect}`"),
            ));
        };
        let mut captures = Vec::new();
        for (binding_name, t) in raw_captures {
            binding(&self.defs, &binding_name, &t.span)?;
            if captures.iter().any(|(n, _)| *n == binding_name) {
                return Err(Error::new(
                    t.span,
                    format!("duplicate handler capture `{binding_name}`"),
                ));
            }
            if t.bound.is_some() {
                return Err(Error::new(t.span, "unexpected refinement on a capture"));
            }
            let ty = match (t.name.as_str(), t.args.as_slice()) {
                ("[u8]", []) => Ty::ByteArray,
                ("usize", []) => Ty::Usize,
                _ => return Err(Error::new(t.span, "expected &mut usize or &mut [u8]")),
            };
            captures.push((binding_name, ty));
        }
        let mut slots = vec![None; self.defs.services[id].operations.len()];
        for method in methods {
            let mut sig = signature(&self.defs, method.header)?;
            let ops = &self.defs.services[id].operations;
            let Some(slot) = ops.iter().position(|op| op.name == sig.name) else {
                return Err(Error::new(
                    sig.span,
                    format!("{effect} has no operation `{}`", sig.name),
                ));
            };
            if slots[slot].is_some() {
                return Err(Error::new(
                    sig.span,
                    format!("duplicate handler method `{}`", sig.name),
                ));
            }
            let op = &ops[slot];
            if sig.result != op.result
                || sig.read_bound != op.read_bound
                || !sig
                    .params
                    .iter()
                    .map(|p| p.1)
                    .eq(op.params.iter().map(|p| p.1))
            {
                return Err(Error::new(
                    sig.span,
                    format!("{} does not match {effect}.{}", name, op.name),
                )
                .related(op.span.clone(), "operation declared here"));
            }
            for (param, _) in &sig.params {
                if captures.iter().any(|(n, _)| n == param) {
                    return Err(Error::new(
                        sig.span,
                        format!("parameter shadows handler capture `{param}`"),
                    ));
                }
            }
            sig.captures = captures.clone();
            sig.name = format!("{name}.{}", sig.name);
            slots[slot] = Some(self.add(sig, method.body));
        }
        let methods = slots
            .into_iter()
            .enumerate()
            .map(|(i, method)| {
                method.ok_or_else(|| {
                    let op = &self.defs.services[id].operations[i];
                    Error::new(
                        span.clone(),
                        format!("{name} is missing {effect}.{}", op.name),
                    )
                    .related(op.span.clone(), "required operation")
                })
            })
            .collect::<Result<_>>()?;
        self.defs.handlers.push(Handler {
            captures,
            name,
            effect: Effect::User(id),
            methods,
        });
        Ok(())
    }
}

pub fn resolve(declarations: Vec<Declaration>) -> Result<Resolved> {
    let mut out = Resolved::default();
    let mut names = std::collections::HashMap::new();
    let mut services = Vec::new();
    let mut functions = Vec::new();
    let mut handlers = Vec::new();
    // Name lookup must not depend on the order of declarations in the file.
    for declaration in declarations {
        let (name, span) = match &declaration {
            Declaration::Function(f) => (&f.header.name, &f.header.span),
            Declaration::Effect { name, span, .. } | Declaration::Handler { name, span, .. } => {
                (name, span)
            }
        };
        if let Some(first) = names.insert(name.clone(), span.clone()) {
            return Err(
                Error::new(span.clone(), format!("duplicate declaration `{name}`"))
                    .related(first, "first declaration"),
            );
        }
        binding(&out.defs, name, span)?;
        match declaration {
            Declaration::Function(f) => functions.push(f),
            Declaration::Handler {
                name,
                captures,
                effect,
                methods,
                span,
            } => handlers.push((name, captures, effect, methods, span)),
            Declaration::Effect {
                name,
                operations,
                span,
            } => {
                out.defs.services.push(Service {
                    name,
                    operations: Vec::new(),
                });
                services.push((span, operations));
            }
        }
    }
    for (id, (span, operations)) in services.into_iter().enumerate() {
        if operations.is_empty() {
            return Err(Error::new(span, "an effect needs at least one operation"));
        }
        let mut ops: Vec<Signature> = Vec::new();
        for header in operations {
            if !header.needs.is_empty() {
                return Err(Error::new(
                    header.span,
                    "declare handler requirements on the implementation",
                ));
            }
            if ops.iter().any(|op| op.name == header.name) {
                return Err(Error::new(
                    header.span,
                    format!("duplicate operation `{}`", header.name),
                ));
            }
            ops.push(signature(&out.defs, header)?);
        }
        out.defs.services[id].operations = ops;
    }
    for f in functions {
        let sig = signature(&out.defs, f.header)?;
        out.add(sig, f.body);
    }
    for (name, captures, effect, methods, span) in handlers {
        out.handler(name, captures, effect, methods, span)?;
    }
    Ok(out)
}

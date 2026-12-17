pub(super) mod callbacks;
mod traits;
use crate::adr_0006_traits_and_effects::Families;
use crate::adr_0024_permission_aliases::Contract;
use crate::adr_0029_scoped_io::append;
pub(super) mod instances;
use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Definitions, Effect, Handler, Service},
    identity,
    ownership::Access,
    syntax::{Declaration, Expr, Function, Header, Kind, StateParam, Stmt, TypeName},
};

pub(super) fn callback_input(arg: &Expr) -> Result<(&String, &[Expr])> {
    match &arg.kind {
        Kind::Name(name) => Ok((name, &[][..])),
        Kind::Call(bind, args)
            if bind == "bind"
                && args.len() >= 2
                && let Kind::Name(name) = &args[0].kind =>
        {
            Ok((name, &args[1..]))
        }
        _ => Err(Error::new(
            arg.span.clone(),
            "expected a named callback or bind(function, parameter)",
        )),
    }
}

pub(super) fn binding(defs: &Definitions, name: &str, span: &Span) -> Result<()> {
    if matches!(
        name,
        "Ok" | "Err"
            | "FinishError"
            | "None"
            | "Some"
            | "Option"
            | "sliceText"
            | "findText"
            | "Never"
            | "panic"
            | "PanicInfo"
            | "Raise"
            | "abort"
            | "Buffer"
            | "Sequence"
            | "String"
            | "Arena"
            | "ReadDir"
            | "ReadFile"
            | "FsRead"
            | "FsOpenRead"
            | "AppendFile"
            | "FsAppend"
            | "FsSync"
            | "FsOpenAppend"
            | "FsClose"
            | "Capability"
            | "AppendDir"
            | "Allocator"
            | "appendGrowing"
            | "appendWithinCapacity"
            | "OutOfMemory"
            | "checkedAdd"
            | "wrappingAdd"
            | "getByte"
            | "Overflow"
            | "Utf8Error"
            | "BoundsError"
            | "Full"
            | "WriteError"
            | "ReadError"
    ) || crate::data::Bits::parse(name).is_some()
        || crate::data::Conversion::parse(name).is_some()
        || defs.effect(name).is_some()
        || defs.families.contains(name)
    {
        return Err(Error::new(span.clone(), format!("reserved name `{name}`")));
    }
    Ok(())
}

fn signature(defs: &Definitions, header: Header, captures: &[(String, Ty)]) -> Result<Signature> {
    scoped_signature(defs, header, captures, Scope::Source)
}

#[derive(Clone, Copy)]
pub(super) enum Scope<'a> {
    Source,
    Specialization(&'a [Ty], Ty),
    Handler(&'a [crate::adr_0031_grant_identity::Parameter]),
    Effect(&'a crate::syntax::Generic),
    Method(crate::adr_0035_library_policies::Record),
    EnumMethod(crate::aliases::EnumId),
    Library,
}

pub(super) fn scoped_signature(
    defs: &Definitions,
    header: Header,
    captures: &[(String, Ty)],
    scope: Scope<'_>,
) -> Result<Signature> {
    let variable = match scope {
        Scope::Effect(g) if g.bound.is_none() => Some(&g.name),
        _ => None,
    };
    let is_variable =
        |t: &TypeName| variable == Some(&t.name) && t.args.is_empty() && t.bound.is_none();
    let contract = Contract::new(&header, &defs.aliases);
    let Header {
        generics,
        name,
        span,
        params: raw_params,
        needs: raw_needs,
        forbids,
        mut result,
        from: _,
    } = header;
    let mut brands = Vec::new();
    let mut receivers = std::collections::BTreeMap::new();
    let mut policy = match scope {
        Scope::Effect(g) => g.policy(),
        _ => None,
    };
    for generic in generics {
        if let Some((bound, span)) = generic.bound {
            if defs.constants.contains(&bound) {
                if policy.is_some()
                    || !matches!(scope, Scope::Source)
                    || name == "main"
                    || !captures.is_empty()
                {
                    return Err(Error::new(
                        span,
                        "expected one constant trait bound on an ordinary helper",
                    ));
                }
                // One PathPolicy parameter can supply both a constant
                // for a refinement and the policy of a directory input.
                if bound == "PathPolicy" && raw_params.iter().any(|p| {
                    matches!(p, crate::syntax::Parameter::Value { ty, .. }
                        if matches!(ty.name.as_str(),"&AppendDir" | "&ReadDir") && ty.args.first().is_some_and(|t| t.name == generic.name))
                }) {
                    brands.push(generic.name.clone());
                }
                policy = Some(crate::adr_0035_library_policies::constants::Parameter {
                    name: generic.name,
                    contract: bound,
                    record: None,
                });
                continue;
            }
            if let Some(id) = defs.traits.iter().position(|t| t.name == bound) {
                if receivers.contains_key(&generic.name)
                    || !captures.is_empty()
                    || variable.is_some()
                    || name == "main"
                {
                    return Err(Error::new(
                        span,
                        "expected a distinct trait bound on an ordinary helper",
                    ));
                }
                receivers.insert(generic.name, (id, 0usize));
                continue;
            }
            return Err(Error::new(
                span,
                format!("`{bound}` requires a callback effect parameter"),
            ));
        }
        brands.push(generic.name);
    }
    for (i, brand) in brands.iter().enumerate() {
        if brands[..i].contains(brand) {
            return Err(Error::new(span, "duplicate allocator identity"));
        }
    }
    let (file_parameters, brands): (Vec<_>, Vec<_>) = match scope {
        Scope::Handler(parameters) => (parameters.to_vec(), brands),
        _ => crate::adr_0031_grant_identity::partition(
            &defs.aliases,
            brands,
            raw_params.iter().filter_map(|p| match p {
                crate::syntax::Parameter::Value { ty, .. } => Some(ty),
                _ => None,
            }),
        ),
    };
    for (i, parameter) in file_parameters.iter().enumerate() {
        if file_parameters[..i]
            .iter()
            .any(|p| p.name == parameter.name)
            || defs.aliases.record(&parameter.name).is_some()
        {
            return Err(Error::new(
                span,
                format!(
                    "choose a fresh file policy parameter instead of `{}`",
                    parameter.name
                ),
            ));
        }
    }
    if name == "main" && !file_parameters.is_empty() {
        return Err(Error::new(
            span,
            "main requires a concrete file policy for each host handle",
        ));
    }
    let mut predicates = Vec::new();
    let mut limits = Vec::new();
    let mut params = Vec::new();
    let mut parameter_sites = Vec::new();
    let mut owners = std::collections::BTreeMap::new();
    for raw in raw_params {
        let crate::syntax::Parameter::Value {
            mutable,
            name: param,
            site,
            ty: t,
        } = raw
        else {
            return Err(Error::new(span, "callbacks require an ordinary function"));
        };
        if !matches!(scope, Scope::Library) {
            binding(defs, &param, &span)?;
        }
        if params.iter().any(|(n, _)| *n == param) {
            return Err(Error::new(span, "duplicate parameter"));
        }
        parameter_sites.push(site);
        let mut parameter = match t.name.as_str() {
            _ if let Scope::Specialization(inputs, _) = scope => inputs[params.len()],
            "(self)"
                if let Scope::EnumMethod(id) = scope
                    && params.is_empty()
                    && param == "self" =>
            {
                Ty::Enum(id)
            }
            "(self)" => {
                return Err(Error::new(
                    t.span,
                    "only a fieldless enum method can start with bare self",
                ));
            }
            _ if let Some(param) = t
                .name
                .strip_prefix("&mut ")
                .or_else(|| t.name.strip_prefix('&'))
                && let Some((id, count)) = receivers.get_mut(param)
                && t.args.is_empty()
                && t.bound.is_none() =>
            {
                *count += 1;
                Ty::Receiver(
                    *id,
                    None,
                    if t.name.starts_with("&mut ") {
                        crate::ownership::Access::Exclusive
                    } else {
                        crate::ownership::Access::Shared
                    },
                )
            }
            _ if is_variable(&t) => Ty::Variable,
            "&mut Self"
                if let Scope::Method(record) = scope
                    && params.is_empty() =>
            {
                if !t.args.is_empty() || t.bound.is_some() {
                    return Err(Error::new(t.span, "use `&mut self` without type arguments"));
                }
                let writes = defs.aliases.writes.intern((0..record.width).collect());
                Ty::SelfRef(record, writes)
            }
            "&Self"
                if let Scope::Method(record) = scope
                    && params.is_empty() =>
            {
                if !t.args.is_empty() {
                    return Err(Error::new(t.span, "use `&self` without type arguments"));
                }
                match &t.bound {
                    Some(crate::syntax::Bound::BorrowFields(fields)) => {
                        crate::adr_0022_receiver_fields::parameter(&defs.aliases, record, fields)?
                    }
                    None => Ty::SelfRef(record, None),
                    _ => return Err(Error::new(t.span, "expected a receiver field list")),
                }
            }
            "&str" if t.args.is_empty() => Ty::Text,
            _ if let Some(permission) = defs.aliases.permission(&t) => permission,
            _ if let Some(crate::syntax::Bound::BorrowFields(fields)) = &t.bound => {
                let Some(source) = defs.aliases.record(&t.name) else {
                    return Err(Error::new(t.span, "expected a struct before `only`"));
                };
                crate::adr_0022_receiver_fields::parameter(&defs.aliases, source, fields)?
            }
            _ if let Some(record) = t
                .name
                .strip_prefix('&')
                .and_then(|n| defs.aliases.record(n))
                && t.bound.is_none() =>
            {
                Ty::SelfRef(record, None)
            }
            _ if let Some(constraint) = defs.aliases.parameter_bound(&t, &param, &params)? => {
                limits.push(constraint);
                if t.name == "&mut [u8]" {
                    Ty::ByteArray
                } else {
                    defs.aliases.limit_base(&t)?
                }
            }
            _ if let Some(predicate) = defs.predicate(&t, policy.as_ref())? => {
                predicates.push((params.len(), predicate));
                Ty::Bytes
            }
            _ if let Some(record) = t
                .name
                .strip_prefix("&mut ")
                .and_then(|n| defs.aliases.record(n))
                && t.bound.is_none() =>
            {
                let writes = defs.aliases.writes.intern((0..record.width).collect());
                Ty::SelfRef(record, writes)
            }
            "&mut [u8]" => Ty::ByteArray,
            "&mut u8" if t.args.is_empty() => Ty::ByteRef(crate::ownership::Access::Exclusive),
            "&u8" if t.args.is_empty() => Ty::ByteRef(crate::ownership::Access::Shared),
            _ if let Some(cap) = defs.capability(&t, policy.as_ref())? => cap,
            "&AppendDir" | "&ReadDir" => Ty::AppendDir(append::policy(defs, &t, &file_parameters)?),
            "&mut AppendFile" | "&mut ReadFile" => Ty::AppendFile(
                crate::adr_0029_scoped_io::append::policy(defs, &t, &file_parameters)?,
            ),
            "&mut Arena" if t.args.is_empty() && t.bound.is_none() => Ty::Arena,
            "&mut Allocator" => Ty::Allocator(identity::brand(&t, &brands)?),
            "&mut Buffer" | "&mut String" | "&mut Sequence" => {
                Ty::Buffer(crate::data::Storage::resolve(&t, &brands, &defs.aliases)?)
            }
            "Buffer" | "String" | "Sequence" => {
                owners.insert(params.len(), mutable);
                Ty::Buffer(crate::data::Storage::resolve(&t, &brands, &defs.aliases)?)
            }
            "AppendFile" | "ReadFile" | "Result" | "(,)" => {
                let ty = append::value_type(defs, &t, &brands, &file_parameters)?;
                if ty.owns_resource() {
                    owners.insert(params.len(), mutable);
                }
                ty
            }
            _ if defs.aliases.record(&t.name).is_some() => {
                let ty = append::value_type(defs, &t, &brands, &file_parameters)?;
                if ty.owns_resource() {
                    owners.insert(params.len(), mutable);
                }
                ty
            }
            _ => defs.aliases.ty(&t)?,
        };
        if let Ty::SelfRef(record, _) | Ty::Fields(record, _) = &mut parameter {
            // A permission can hide its owner's allocator. Never use the
            // declaration's local index as a brand in this signature.
            record.brands = if let Scope::Method(receiver) = scope
                && params.is_empty()
            {
                if receiver.has_storage() && !record.has_storage() {
                    return Err(Error::new(
                        t.span,
                        "the receiver selects no owned storage, declare this method in an impl without an allocator identity",
                    ));
                }
                receiver.brands
            } else if t.args.is_empty() {
                [None; 2]
            } else if record.has_storage() {
                let source = defs.aliases.record(&t.name).unwrap_or(*record);
                record.selected_brands(identity::record_brands(source, &t, &brands)?)
            } else {
                return Err(Error::new(
                    t.span,
                    "this permission selects no owned storage",
                ));
            };
        }
        if mutable && !owners.contains_key(&params.len()) {
            return Err(Error::new(
                t.span,
                "mut parameters require a buffer, string or aggregate that owns storage",
            ));
        }
        params.push((param, parameter));
    }
    if let Some((parameter, _)) = receivers.iter().find(|(_, (_, count))| *count != 1) {
        return Err(Error::new(
            span,
            format!("expected exactly one receiver of type &{parameter}"),
        ));
    }
    for (i, parameter) in file_parameters.iter().enumerate() {
        if !params.iter().chain(captures).any(|(_, ty)| {
            ty.file_scopes()
                .any(|scope| scope.slots().any(|slot| slot == i))
        }) {
            return Err(Error::new(
                span,
                format!("no parameter supplies file identity `{}`", parameter.name),
            ));
        }
    }
    for (i, brand) in brands.iter().enumerate() {
        let mut resources = params.iter().chain(captures);
        if resources
            .clone()
            .filter(|(_, ty)| *ty == Ty::Allocator(i))
            .count()
            > 1
        {
            return Err(Error::new(
                span,
                format!("duplicate allocator handle for identity `{brand}`"),
            ));
        }
        if !resources.any(|(_, ty)| identity::parameters(*ty).any(|slot| slot == i)) {
            return Err(Error::new(
                span,
                format!("no parameter supplies allocator identity `{brand}`"),
            ));
        }
    }
    let needs = resolve_needs(defs, raw_needs, policy.as_ref(), &brands, &file_parameters)?;
    let slices = crate::adr_0056_slice_results::resolve(&defs.aliases, &result, &params)?;
    let result_predicate = if matches!(scope, Scope::Specialization(..)) || is_variable(&result) {
        None
    } else {
        defs.predicate(&result, policy.as_ref())?
    };
    let (result, result_bound) = if let Scope::Specialization(_, ty) = scope {
        (ty, None)
    } else if is_variable(&result) {
        (Ty::Variable, None)
    } else if result_predicate.is_some() {
        (Ty::Bytes, None)
    } else if slices.is_some() {
        (Ty::SlicePair, None)
    } else {
        let bound = defs.aliases.result_bound(&mut result, &params)?;
        (
            append::value_type(defs, &result, &brands, &file_parameters)?,
            bound,
        )
    };
    if let Some(p) = &policy
        && (brands.contains(&p.name) || params.iter().any(|(n, _)| *n == p.name))
    {
        return Err(Error::new(
            span,
            format!("duplicate policy parameter `{}`", p.name),
        ));
    }
    let mut sig = Signature {
        receiver_effects: Default::default(),
        receiver_access: crate::ownership::Access::Shared,
        forbids: crate::restrictions::parse(forbids, &span)?,
        policy,
        callbacks: vec![],
        brands,
        file_parameters,
        captures: captures.to_vec(),
        name,
        params,
        capture_sites: Vec::new(),
        parameter_sites,
        owners,
        result,
        from: vec![],
        predicates,
        result_predicate,
        limits,
        slices,
        result_bound,
        needs,
        span,
    };
    crate::restrictions::needs(&sig, defs, &sig.needs)?;
    sig.from = contract.resolve(&sig, &defs.aliases)?;
    Ok(sig)
}

#[derive(Default)]
pub struct Resolved {
    pub defs: Definitions,
    pub signatures: Vec<Signature>,
    pub trees: Vec<Vec<Stmt>>,
    pub scoped: Vec<Function>,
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
        brands: Vec<String>,
        raw_captures: Vec<StateParam>,
        effect: TypeName,
        methods: Vec<Function>,
        span: Span,
    ) -> Result<()> {
        let id = if self.defs.families.contains(&effect.name) {
            let Effect::User(id) = Families::applied(&self.defs, &effect, None)? else {
                unreachable!()
            };
            id
        } else if let Some(Effect::User(id)) = self.defs.effect(&effect.name)
            && effect.args.is_empty()
            && effect.bound.is_none()
        {
            id
        } else {
            return Err(Error::new(
                effect.span,
                format!("expected a user-defined effect, found `{}`", effect.name),
            ));
        };
        let effect = self.defs.services[id].name.clone();
        let (file_parameters, brands) = crate::adr_0031_grant_identity::partition(
            &self.defs.aliases,
            brands,
            raw_captures.iter().map(|param| &param.ty),
        );
        let mut captures = Vec::new();
        let mut permissions = Vec::new();
        let mut capture_sites = Vec::new();
        for StateParam {
            site,
            name: binding_name,
            access,
            ty: t,
        } in raw_captures
        {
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
                ("Buffer" | "String" | "Sequence", _) => Ty::Buffer(crate::data::Storage::resolve(
                    &t,
                    &brands,
                    &self.defs.aliases,
                )?),
                ("Arena", []) => Ty::Arena,
                ("AppendFile" | "ReadFile", _) => Ty::AppendFile(
                    crate::adr_0029_scoped_io::append::policy(&self.defs, &t, &file_parameters)?,
                ),
                ("Allocator", _) => Ty::Allocator(identity::brand(&t, &brands)?),
                (name, []) if let Some(record) = self.defs.aliases.record(name) => {
                    if record.borrowed || record.has_storage() || record.has_files() {
                        return Err(Error::new(
                            t.span,
                            "handler state requires a struct without views or owned resources",
                        ));
                    }
                    let writes = match access {
                        Access::Shared => None,
                        Access::Exclusive => {
                            self.defs.aliases.writes.intern((0..record.width).collect())
                        }
                    };
                    Ty::SelfRef(record, writes)
                }
                _ => return Err(Error::new(t.span, "unsupported handler capture type")),
            };
            if access == Access::Shared && !matches!(ty, Ty::SelfRef(..)) {
                return Err(Error::new(
                    t.span,
                    "shared handler captures require a struct",
                ));
            }
            permissions.push((access, ty));
            captures.push((binding_name, ty));
            capture_sites.push(site);
        }
        let mut slots = vec![None; self.defs.services[id].operations.len()];
        for mut method in methods {
            if !method.header.generics.is_empty() {
                return Err(Error::new(
                    method.header.span,
                    "generic handler methods are unsupported",
                ));
            }
            method.header.generics = brands
                .iter()
                .map(|name| crate::syntax::Generic {
                    arguments: vec![],
                    name: name.clone(),
                    bound: None,
                })
                .collect();
            let mut sig = scoped_signature(
                &self.defs,
                method.header,
                &captures,
                Scope::Handler(&file_parameters),
            )?;
            sig.capture_sites.clone_from(&capture_sites);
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
            if !sig.same_exits(op) {
                return Err(Error::new(sig.span, format!("control effects must match {effect}.{}, catch undeclared exits inside the handler", op.name))
                    .related(op.span.clone(), "declare the same Panic and Raise effects here and on the method"));
            }
            crate::restrictions::require(&sig, op, &sig.span)?;
            if !sig.matches_operation(op) {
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
            captures: permissions,
            name,
            effect: Effect::User(id),
            methods,
        });
        Ok(())
    }
}

fn check_names(defs: &Definitions, declarations: &[Declaration]) -> Result<()> {
    let mut names = std::collections::HashMap::new();
    // Name lookup must not depend on the order of declarations in the file.
    Error::collect(declarations.iter().map(|declaration| {
        let (name, span) = match declaration {
            Declaration::Import { span, .. } => {
                return Err(Error::new(span.clone(), "imports require a source file"));
            }
            Declaration::Impl { .. } => return Ok(()),
            Declaration::Constants { name, span, .. } | Declaration::Trait { name, span, .. } => {
                (name, span)
            }
            Declaration::Function(f) => (&f.header.name, &f.header.span),
            Declaration::Struct { name, span, .. }
            | Declaration::Enum { name, span, .. }
            | Declaration::PolicyAlias { name, span, .. }
            | Declaration::Alias { name, span, .. }
            | Declaration::Effects { name, span, .. }
            | Declaration::Effect { name, span, .. }
            | Declaration::Handler { name, span, .. } => (name, span),
        };
        match names.entry(name) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(span);
            }
            std::collections::hash_map::Entry::Occupied(first) => {
                return Err(
                    Error::new(span.clone(), format!("duplicate declaration `{name}`"))
                        .related((*first.get()).clone(), "first declaration"),
                );
            }
        }
        binding(defs, name, span)?;
        if matches!(name.as_str(), "bytes" | "utf8")
            && matches!(declaration, Declaration::Function(_))
        {
            return Err(Error::new(
                span.clone(),
                format!("reserved text conversion `{name}`"),
            ));
        }
        Ok(())
    }))?;
    Ok(())
}

pub fn resolve(
    mut declarations: Vec<Declaration>,
    visibility: crate::explicit::sources::Visibility,
) -> Result<Resolved> {
    let mut out = Resolved::default();
    out.defs.aliases.visibility = visibility;
    check_names(&out.defs, &declarations)?;
    crate::adr_0024_permission_aliases::stored::expand(&mut declarations)?;
    let mut aliases = Vec::new();
    use crate::aliases::Pending;
    let mut payloads = vec![];
    let mut services = Vec::new();
    let mut functions = Vec::new();
    let mut handlers = Vec::new();
    let mut constants = vec![];
    let mut capabilities = vec![];
    let mut traits = Vec::new();
    let mut sets = crate::adr_0029_scoped_io::Sets::default();
    let mut implementations = Vec::new();
    let wide_errors = crate::aliases::wide_errors(&declarations);
    for declaration in declarations {
        match declaration {
            Declaration::Import { .. } => unreachable!(),
            Declaration::Impl { .. } => implementations.push(declaration),
            Declaration::Constants {
                name,
                contract,
                members,
                span,
            } => {
                if contract.is_some() {
                    aliases.push((
                        name.clone(),
                        Pending::Struct {
                            has_lifetimes: false,
                            parameters: vec![],
                            copy: false,
                            fields: vec![],
                            span: span.clone(),
                        },
                    ));
                }
                constants.push(crate::adr_0035_library_policies::constants::Declaration {
                    name,
                    contract,
                    members,
                    span,
                });
            }
            Declaration::Trait {
                name,
                parameter,
                methods,
                span,
            } => traits.push((name, parameter, methods, span)),
            Declaration::Struct {
                lifetimes,
                name,
                parameters,
                marker,
                fields,
                span,
            } => {
                if marker.as_deref().is_some_and(|m| m != "Copy") {
                    return Err(Error::new(
                        span,
                        "only implements Copy is supported on struct declarations",
                    ));
                }
                aliases.push((
                    name,
                    Pending::Struct {
                        has_lifetimes: !lifetimes.is_empty(),
                        parameters,
                        fields,
                        copy: marker.is_some(),
                        span,
                    },
                ));
            }
            Declaration::Enum {
                name,
                variants,
                span,
            } => out.defs.aliases.declare_enum(
                wide_errors.contains(&name),
                name,
                variants,
                &mut payloads,
                span,
            )?,
            Declaration::PolicyAlias {
                name,
                parameter,
                contract,
                ty,
                ..
            } if ty.name == "Capability" => capabilities.push((name, parameter, contract, ty)),
            Declaration::PolicyAlias {
                name,
                parameter,
                contract,
                ty,
                span,
            } => aliases.push((name, Pending::Policy(parameter, contract, ty, span))),
            Declaration::Alias {
                name,
                brand: Some(brand),
                ty,
                ..
            } => aliases.push((name, Pending::Branded(brand, ty))),
            Declaration::Alias {
                name,
                brand: None,
                parameter: Some(parameter),
                ty,
                span,
            } => aliases.push((name, Pending::Limit(parameter, ty, span))),
            Declaration::Alias { name, ty, span, .. }
                if matches!(ty.bound, Some(crate::syntax::Bound::Compare { .. })) =>
            {
                aliases.push((name, Pending::Limit(vec![], ty, span)));
            }
            Declaration::Alias { name, ty, .. } => aliases.push((name, Pending::Alias(ty))),
            Declaration::Function(f) => functions.push(f),
            Declaration::Handler {
                name,
                brands,
                captures,
                effect,
                methods,
                span,
            } => handlers.push((name, brands, captures, effect, methods, span)),
            Declaration::Effects {
                name,
                parameters,
                members,
                span,
            } => {
                sets.declare(name, parameters, members, span);
            }
            Declaration::Effect {
                name,
                parameter,
                operations,
                span,
            } => {
                let id = if let Some(generic) = &parameter {
                    out.defs.families.declare(&name, generic);
                    if let Some(parameter) = generic.policy() {
                        out.defs
                            .aliases
                            .capabilities
                            .register(name.clone(), parameter);
                    }
                    None
                } else {
                    let id = out.defs.services.len();
                    out.defs.services.push(Service {
                        callback: false,
                        name: name.clone(),
                        operations: Vec::new(),
                    });
                    Some(id)
                };
                services.push((span, name, parameter, id, operations));
            }
        }
    }
    for (name, parameter, contract, ty) in capabilities {
        out.defs
            .aliases
            .capabilities
            .declare(name, parameter, contract, ty)?;
    }
    let (mut generic, mut functions) = crate::aliases::generics::partition(&aliases, functions);
    crate::aliases::resolve(&mut out.defs.aliases, aliases, &functions, payloads)?;
    out.defs.constants =
        crate::adr_0035_library_policies::constants::resolve(&out.defs.aliases, constants)?;
    for (_, _, parameter, _, _) in &services {
        if let Some(g) = parameter
            && let Some((bound, span)) = &g.bound
            && !out.defs.constants.contains(bound)
        {
            return Err(Error::new(
                span.clone(),
                format!("unknown constant trait `{bound}`"),
            ));
        }
    }
    let sets = sets.resolve(&out.defs)?;
    let headers = functions
        .iter_mut()
        .chain(&mut generic)
        .map(|f| &mut f.header)
        .chain(services.iter_mut().flat_map(|(_, _, _, _, ops)| ops))
        .chain(
            handlers
                .iter_mut()
                .flat_map(|(_, _, _, _, methods, _)| methods.iter_mut().map(|f| &mut f.header)),
        )
        .chain(traits.iter_mut().flat_map(|(_, _, methods, _)| methods))
        .chain(implementations.iter_mut().flat_map(|decl| {
            let Declaration::Impl { methods, .. } = decl else {
                unreachable!()
            };
            methods.iter_mut().map(|method| &mut method.header)
        }));
    Error::collect(headers.map(|header| sets.expand(header)))?;
    let mut templates = std::collections::BTreeMap::new();
    for (span, name, parameter, id, operations) in services {
        let mut sources = vec![];
        if operations.is_empty() {
            return Err(Error::new(span, "an effect needs at least one operation"));
        }
        let mut ops: Vec<Signature> = Vec::new();
        for header in operations {
            if !header.generics.is_empty() {
                return Err(Error::new(
                    header.span,
                    "generic operations are unsupported",
                ));
            }
            if ops.iter().any(|op| op.name == header.name) {
                return Err(Error::new(
                    header.span,
                    format!("duplicate operation `{}`", header.name),
                ));
            }
            sources.push(Contract::new(&header, &out.defs.aliases));
            let op = scoped_signature(
                &out.defs,
                header,
                &[],
                parameter.as_ref().map_or(Scope::Source, Scope::Effect),
            )?;
            if op.needs.iter().any(|e| {
                e.raised().is_none()
                    && !(*e == Effect::Suspend && out.defs.aliases.visibility.toolchain(&op.span))
            }) {
                return Err(Error::new(
                    op.span,
                    "declare handler requirements on the implementation, only Panic and Raise change operation exits",
                ));
            }
            if op.can_raise() && op.result != Ty::Variable {
                op.outcome()?;
            }
            ops.push(op);
        }
        if let Some(id) = id {
            out.defs.services[id].operations = ops;
        } else {
            templates.insert(name, ops.into_iter().zip(sources).collect());
        }
    }
    for (_, _, _, effect, methods, _) in &handlers {
        Families::register(&mut out.defs, effect, &templates, None)?;
        for need in methods.iter().flat_map(|f| &f.header.needs) {
            need.register(&mut out.defs, &[], &templates)?;
        }
    }
    for f in functions.iter().chain(&generic) {
        for need in &f.header.needs {
            need.register(&mut out.defs, &f.header.generics, &templates)?;
        }
    }
    for header in traits.iter().flat_map(|(_, _, methods, _)| methods) {
        for need in &header.needs {
            need.register(&mut out.defs, &[], &templates)?;
        }
    }
    for declaration in &mut implementations {
        if let Declaration::Impl {
            methods, effects, ..
        } = declaration
        {
            for needs in effects {
                sets.expand_set(needs)?;
                for need in needs {
                    need.register(&mut out.defs, &[], &templates)?;
                }
            }
            for need in methods.iter().flat_map(|f| &f.header.needs) {
                need.register(&mut out.defs, &[], &templates)?;
            }
        }
    }
    for (name, parameter, methods, span) in traits {
        out.declare_trait(name, parameter, methods, span)?;
    }
    // These signatures depend on types and effects but never on each other's
    // bodies. Do not validate aliases or lower calls against a partial table.
    let mut errors = Vec::new();
    for f in generic {
        let name = f.header.name.clone();
        let template = crate::aliases::generics::GenericFunction::resolve(&out.defs.aliases, f)?;
        out.defs.generic_functions.insert(name, template);
    }
    for f in functions {
        // The socket library binds T from the visitor at each call site.
        if matches!(
            f.header.name.as_str(),
            crate::host::CONNECT
                | crate::host::CONNECTION_RESULTS
                | crate::host::RESOLVED_CONNECT
                | crate::host::RESOLVED_CONNECT_TO
                | crate::host::RESOLVED_RESULTS
        ) && out.defs.aliases.visibility.toolchain(&f.header.span)
        {
            out.scoped.push(f);
            continue;
        }
        match callbacks::resolve(&mut out.defs, f.header) {
            Ok(sig) => {
                out.add(sig, f.body);
            }
            Err(error) => errors.push(error),
        }
    }
    for (name, brands, captures, effect, methods, span) in handlers {
        if let Err(error) = out.handler(name, brands, captures, effect, methods, span) {
            errors.push(error);
        }
    }
    if let Some(error) = Error::combine(errors) {
        return Err(error);
    }
    for declaration in implementations {
        let Declaration::Impl {
            bound,
            effects,
            brand,
            record,
            methods,
            span,
            ..
        } = declaration
        else {
            unreachable!()
        };
        if let Some(bound) = bound {
            out.implement(bound, effects, record, methods, span)?;
        } else {
            let brand = if let Some((declared, (used, site))) = brand {
                if declared != used {
                    return Err(Error::new(
                        site,
                        format!("expected allocator identity `{declared}` on {record}"),
                    ));
                }
                Some(declared)
            } else {
                None
            };
            out.inherent(record, brand, methods, span)?;
        }
    }
    out.defs.aliases.validate(&out.signatures)?;
    Ok(out)
}

fn resolve_needs(
    defs: &Definitions,
    raw_needs: Vec<crate::syntax::Need>,
    policy: Option<&crate::adr_0035_library_policies::constants::Parameter>,
    brands: &[String],
    file_parameters: &[crate::adr_0031_grant_identity::Parameter],
) -> Result<Vec<Effect>> {
    let mut needs = Vec::new();
    let mut explicit = Vec::new();
    for crate::syntax::Need { ty: t, alias } in raw_needs {
        let effect = if let Some(op) = crate::adr_0029_scoped_io::append::Operation::parse(&t.name)
        {
            Effect::File(
                op,
                crate::adr_0029_scoped_io::append::policy(defs, &t, file_parameters)?,
            )
        } else if t.name == "Raise" {
            let [arg] = t.args.as_slice() else {
                return Err(Error::new(t.span, "Raise requires one error type"));
            };
            crate::adr_0049_typed_raise::effect(&defs.aliases, arg)?
        } else if defs.families.contains(&t.name) {
            Families::applied(defs, &t, policy)?
        } else if let Some(effect) = defs.effect(&t.name).filter(|_| t.bound.is_none()) {
            effect
        } else {
            return Err(Error::new(
                t.span,
                format!("unsupported effect `{}`", t.name),
            ));
        };
        let effect = match effect {
            Effect::User(_) if defs.families.contains(&t.name) => effect,
            Effect::Raise(_) | Effect::File(..) => effect,
            _ if t.args.is_empty() => effect,
            Effect::Alloc(_) => Effect::Alloc(Some(identity::brand(&t, brands)?)),
            Effect::Free(_) => Effect::Free(Some(identity::brand(&t, brands)?)),
            _ => {
                return Err(Error::new(
                    t.span,
                    "only Alloc and Free take an allocator identity",
                ));
            }
        };
        // Overlapping sets can supply the same resolved permission.
        // Repeating a directly written effect is still a source error.
        if alias.is_none() {
            if explicit.contains(&effect) {
                return Err(Error::new(t.span, "duplicate effect"));
            }
            explicit.push(effect);
        }
        if needs.contains(&effect) {
            continue;
        }
        needs.push(effect);
    }
    Ok(needs)
}

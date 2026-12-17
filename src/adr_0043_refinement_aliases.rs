pub mod generics;
pub mod limits;
pub mod policies;
use crate::adr_0035_library_policies::Requirement;
use crate::recover::{Field, Payload};
use crate::{
    data::{Errors, RecoveryValue, ResultShape, Ty},
    diagnostic::{Error, Result},
    syntax::{Bound, Function, StructField, TypeName},
};
use std::collections::{BTreeMap, BTreeSet};

fn reserved_type(name: &str) -> bool {
    matches!(
        name,
        "Unit"
            | "Bool"
            | "u8"
            | "u32"
            | "u64"
            | "i64"
            | "Float"
            | "usize"
            | "Int"
            | "Result"
            | "Bytes"
    )
}

#[derive(Clone, Copy)]
enum Alias {
    Permission(Ty),
    Value(Ty),
    Errors(Errors),
    Predicate(usize),
}

/// Index into the declared enums. Only a declaration with no payloads can
/// supply an ordinary value. Error unions and built-in failures have no ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnumId {
    index: usize,
    pub variants: usize,
}

struct EnumDecl {
    member: Errors,
    name: String,
    variants: Vec<String>,
    span: crate::data::Span,
}

// Choose widths before giving enums their error-set bits. A single-field
// wrapper inherits both payload words through forward aliases and unions.
pub fn wide_errors<'a>(declarations: &'a [crate::syntax::Declaration]) -> BTreeSet<String> {
    use crate::syntax::Declaration;
    let mut users = BTreeMap::<&str, Vec<&str>>::new();
    let mut pending = Vec::new();
    for declaration in declarations {
        let mut link = |name: &'a str, ty: &'a TypeName| {
            let parts = if ty.name == "|" {
                &ty.args[..]
            } else {
                std::slice::from_ref(ty)
            };
            for part in parts {
                users.entry(&part.name).or_default().push(name);
            }
        };
        match declaration {
            Declaration::Enum { name, variants, .. } => {
                for variant in variants {
                    match &variant.payload[..] {
                        [_, _] => pending.push(name.as_str()),
                        [ty] => link(name, ty),
                        _ => {}
                    }
                }
            }
            Declaration::Alias { name, ty, .. } => link(name, ty),
            _ => {}
        }
    }
    let mut wide = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if wide.insert(name.to_owned())
            && let Some(dependents) = users.get(name)
        {
            pending.extend(dependents);
        }
    }
    wide
}

#[derive(Default)]
pub struct Aliases {
    pub visibility: crate::explicit::sources::Visibility,
    pub capabilities: crate::adr_0035_library_policies::capabilities::Capabilities,
    pub policies: policies::Policies,
    pub writes: crate::adr_0023_mixed_field_borrows::WriteSets,
    pub finish: crate::adr_0018_finish::Instances,
    wrappers: std::collections::HashSet<Errors>,
    pub generic_records: BTreeMap<String, generics::Template>,
    pub records: crate::adr_0021_typed_remainders::Records,
    functions: BTreeMap<String, usize>,
    names: BTreeMap<String, Alias>,
    limits: BTreeMap<String, limits::Definition>,
    enums: Vec<EnumDecl>,
    payloads: std::collections::HashMap<(Errors, usize), Payload>,
}

impl Aliases {
    pub fn permission(&self, t: &TypeName) -> Option<Ty> {
        if t.args.is_empty()
            && t.bound.is_none()
            && let Some(Alias::Permission(ty)) = self.names.get(&t.name)
        {
            return Some(*ty);
        }
        None
    }

    pub fn record(&self, name: &str) -> Option<crate::adr_0035_library_policies::Record> {
        match self.names.get(name) {
            Some(Alias::Value(Ty::Record(r))) => Some(*r),
            _ => None,
        }
    }

    pub fn declare_enum(
        &mut self,
        paired: bool,
        name: String,
        variants: Vec<crate::syntax::Variant>,
        pending: &mut Vec<(Errors, usize, Vec<TypeName>)>,
        span: crate::data::Span,
    ) -> Result<()> {
        if reserved_type(&name) {
            return Err(Error::new(span, format!("cannot redefine {name}")));
        }
        if variants.is_empty() {
            return Err(Error::new(span, "an enum needs at least one variant"));
        }
        let Some(member) = Errors::declared(self.enums.len(), paired) else {
            return Err(Error::new(
                span,
                "too many enum types for this compiler's error set",
            ));
        };
        let mut seen = BTreeSet::new();
        let mut names = vec![];
        for (index, variant) in variants.into_iter().enumerate() {
            if !seen.insert(variant.name.clone()) {
                return Err(Error::new(
                    variant.span,
                    format!("duplicate variant {name}.{}", variant.name),
                ));
            }
            if variant.payload.len() > 2 {
                return Err(Error::new(
                    variant.span,
                    "an error variant currently supports at most two payloads",
                ));
            }
            if !variant.payload.is_empty() {
                if index >= u16::MAX as usize {
                    return Err(Error::new(
                        variant.span,
                        "payload variant index exceeds the native error tag",
                    ));
                }
                self.wrappers.insert(member);
                pending.push((member, index, variant.payload));
            }
            names.push(variant.name);
        }
        self.names.insert(name.clone(), Alias::Errors(member));
        self.enums.push(EnumDecl {
            member,
            name,
            variants: names,
            span,
        });
        Ok(())
    }

    fn resolve_payloads(&mut self, pending: Vec<(Errors, usize, Vec<TypeName>)>) -> Result<()> {
        let mut causes = vec![];
        let mut cause = |ty: &TypeName, sole: bool| -> Result<Errors> {
            let group = Errors::parse(ty, self)?;
            causes.push((group, ty.span.clone(), sole));
            Ok(group)
        };
        let mut payloads = std::collections::HashMap::new();
        for (member, index, types) in pending {
            let first = match types.as_slice() {
                [ty, ..] if !self.is_error_type(ty) => {
                    let value = self.ty(ty)?;
                    if let Ty::Record(record) = value {
                        if types.len() != 1 || record.borrowed || value.owns_resource() {
                            return Err(Error::new(
                                ty.span.clone(),
                                "a struct payload must be the only field and contain no owners or borrowed views",
                            ));
                        }
                        Field::Record(record)
                    } else if let Some(set) =
                        ResultShape::from_value(value).and_then(crate::unions::Scalars::from_shape)
                    {
                        Field::Value(crate::recover::CompletedValue::Scalars(set))
                    } else {
                        return Err(Error::new(
                            ty.span.clone(),
                            "expected a scalar, a scalar union, a struct or an error as the first field",
                        ));
                    }
                }
                _ => Field::Error(cause(&types[0], types.len() == 1)?),
            };
            let second = types.get(1).map(|ty| cause(ty, false)).transpose()?;
            payloads.insert((member, index), Payload { first, second });
        }
        // An alias or a wrapper can precede the enum it contains.
        self.payloads = payloads;
        for (group, site, sole) in causes {
            self.check_payload(group, &site, sole)?;
        }
        self.finish.check_causes(self)
    }

    fn is_error_type(&self, ty: &TypeName) -> bool {
        let error = |t: &TypeName| t.name == "FinishError" || self.errors(&t.name).is_some();
        error(ty) || ty.name == "|" && ty.args.iter().any(error)
    }

    pub fn check_cause(&self, group: Errors, site: &crate::data::Span) -> Result<()> {
        self.check_payload(group, site, false)
    }

    pub fn check_error_type(&self, group: Errors, site: &crate::data::Span) -> Result<()> {
        for member in group.iter() {
            if self.wrappers.contains(&member)
                && self
                    .payloads
                    .iter()
                    .any(|(&(e, _), p)| member == e && matches!(p.first, Field::Record(_)))
            {
                return Err(Error::new(
                    site.clone(),
                    format!(
                        "{} carries a struct and can only be used as a Result success",
                        member.name(self)
                    ),
                ));
            }
        }
        Ok(())
    }

    fn check_payload(&self, group: Errors, site: &crate::data::Span, sole: bool) -> Result<()> {
        for member in group.iter() {
            if self.leaf(member) {
                continue;
            }
            if member.paired() && (!sole || !self.enums.iter().any(|e| e.member == member)) {
                return Err(Error::new(
                    site.clone(),
                    format!(
                        "cannot nest {}, only a single-field variant can wrap a declared two-field error",
                        member.name(self)
                    ),
                ));
            }
            if self.payloads.iter().any(|(&(e, _), p)| {
                member == e
                    && match p.first {
                        Field::Value(_) => false,
                        Field::Error(error) => !self.fieldless_enum(error),
                        Field::Owner(_) | Field::Record(_) => true,
                    }
            }) {
                return Err(Error::new(
                    site.clone(),
                    format!(
                        "cannot nest {}, the first field of a nested payload must be a scalar, scalar union or fieldless enum",
                        member.name(self)
                    ),
                ));
            }
            if self
                .payloads
                .keys()
                .any(|&(e, index)| e == member && index >= u8::MAX as usize)
            {
                return Err(Error::new(
                    site.clone(),
                    format!(
                        "cannot nest {}, payload variants must be among the first 255 variants",
                        member.name(self)
                    ),
                ));
            }
        }
        Ok(())
    }

    pub fn leaf(&self, member: Errors) -> bool {
        member.single() && !member.paired() && !self.wrappers.contains(&member)
    }

    pub fn fieldless_enum(&self, member: Errors) -> bool {
        self.leaf(member) && self.enums.iter().any(|e| e.member == member)
    }

    fn check_success_enum(&self, member: Errors) -> Result<()> {
        let decl = self.enums.iter().find(|e| e.member == member).unwrap();
        for (index, variant) in decl.variants.iter().enumerate() {
            let Some(payload) = self.payloads.get(&(member, index)) else {
                continue;
            };
            if payload.second.is_none()
                && match payload.first {
                    Field::Record(_) => true,
                    Field::Value(value) => matches!(value.shape(), ResultShape::Scalar(_)),
                    Field::Error(_) | Field::Owner(_) => false,
                }
            {
                continue;
            }
            return Err(Error::new(
                decl.span.clone(),
                format!(
                    "{}.{variant} can carry only one scalar or one plain struct as a Result success",
                    decl.name
                ),
            ));
        }
        Ok(())
    }

    pub fn payload(&self, member: Errors, index: usize) -> Option<Payload> {
        self.payloads
            .get(&(member, index))
            .copied()
            .or_else(|| self.finish.payload(member, index))
    }

    pub fn enums(&self) -> impl Iterator<Item = (Errors, &str, &[String])> {
        self.enums
            .iter()
            .map(|decl| (decl.member, decl.name.as_str(), decl.variants.as_slice()))
            .chain(self.finish.enums())
    }

    pub fn variant(
        &self,
        family: &str,
        variant: &str,
        site: &crate::data::Span,
    ) -> Result<(Errors, usize)> {
        let declared = self.errors(family);
        let found = self
            .enums()
            .find(|(member, _, _)| Some(*member) == declared)
            .and_then(|(member, _, variants)| {
                variants
                    .iter()
                    .position(|v| v == variant)
                    .map(|id| (member, id))
            });
        found.ok_or_else(|| Error::new(site.clone(), format!("unknown variant {family}.{variant}")))
    }

    pub fn value_enum(&self, name: &str) -> Option<EnumId> {
        let member = self.errors(name)?;
        if !self.leaf(member) {
            return None;
        }
        let (index, decl) = self
            .enums
            .iter()
            .enumerate()
            .find(|(_, decl)| decl.member == member)?;
        Some(EnumId {
            index,
            variants: decl.variants.len(),
        })
    }

    pub fn enum_decl(&self, id: EnumId) -> (&str, &[String]) {
        let decl = &self.enums[id.index];
        (&decl.name, &decl.variants)
    }

    pub fn enum_member(&self, id: EnumId) -> Errors {
        self.enums[id.index].member
    }

    pub fn enum_span(&self, id: EnumId) -> &crate::data::Span {
        &self.enums[id.index].span
    }

    pub fn errors(&self, name: &str) -> Option<Errors> {
        match self.names.get(name) {
            Some(Alias::Errors(e)) => Some(*e),
            _ => Errors::member(name),
        }
    }

    pub fn predicate(&self, t: &TypeName) -> Option<usize> {
        if t.args.is_empty()
            && t.bound.is_none()
            && let Some(Alias::Predicate(index)) = self.names.get(&t.name)
        {
            return Some(*index);
        }
        None
    }

    fn plain_predicates(&self) -> impl Iterator<Item = usize> {
        let aliases = self.names.values().filter_map(|alias| match alias {
            Alias::Predicate(i) => Some(*i),
            _ => None,
        });
        let fields = self
            .records
            .original_fields()
            .filter_map(|f| match f.requirement {
                Some(Requirement::Predicate(i)) => Some(i),
                _ => None,
            });
        aliases.chain(fields)
    }

    pub fn predicates(&self) -> impl Iterator<Item = usize> {
        self.plain_predicates().chain(self.policies.indices())
    }

    pub fn validate(&self, signatures: &[crate::data::Signature]) -> Result<()> {
        for index in self.plain_predicates() {
            let f = &signatures[index];
            if f.policy.is_some() {
                return Err(Error::new(
                    f.span.clone(),
                    "expected an effect-free predicate from Bytes to Bool, supply the policy parameter",
                ));
            }
            validate_shape(f)?;
        }
        self.policies.validate(signatures)
    }

    pub fn result_type(&self, t: &TypeName, brands: &[String]) -> Result<Ty> {
        if t.name == "(,)"
            && t.bound.is_none()
            && let [a, b] = t.args.as_slice()
        {
            let parts = [self.result_type(a, brands)?, self.result_type(b, brands)?];
            return match parts {
                [Ty::Buffer(left), Ty::Buffer(right)] => self
                    .records
                    .storage_pair([left, right], &t.span)
                    .map(Ty::Record),
                _ => crate::recover::ResultPair::new(parts, &t.span).map(Ty::ResultPair),
            };
        }
        if let Some(mut record) = self.record(&t.name)
            && record.has_storage()
            && !t.args.is_empty()
        {
            record.brands = crate::identity::record_brands(record, t, brands)?;
            return match &t.bound {
                Some(Bound::Fields(selection, names)) => self
                    .records
                    .select(record, *selection, names)
                    .map(Ty::Record),
                None => Ok(Ty::Record(record)),
                _ => Err(Error::new(
                    t.span.clone(),
                    "unexpected refinement on an owned struct",
                )),
            };
        }
        if t.name == "Never" && t.args.is_empty() && t.bound.is_none() {
            return Ok(Ty::Never);
        }
        if matches!(t.name.as_str(), "Buffer" | "String" | "Sequence") && t.bound.is_none() {
            return Ok(Ty::Buffer(crate::data::Storage::resolve(t, brands, self)?));
        }
        if t.name == "Result"
            && let [value, error] = t.args.as_slice()
            && t.bound.is_none()
            && let Some(crate::adr_0019_cleanup_ownership::Recovery {
                owner,
                reason,
                work,
            }) = crate::adr_0019_cleanup_ownership::recovery(error)
        {
            let payload = self.result_type(owner, brands)?;
            let Some(ResultShape::Record(record)) = ResultShape::from_value(payload) else {
                return Err(Error::new(
                    owner.span.clone(),
                    "a recovery handle must own storage and contain no borrowed views",
                ));
            };
            let errors = Errors::parse(reason, self)?;
            let success = self.result_type(value, brands)?;
            if !self.leaf(errors) {
                return Err(Error::new(
                    reason.span.clone(),
                    "a cleanup owner requires one error type without payloads",
                ));
            }
            let errors = if let Some((work, cause)) = work {
                let Some(work) = ResultShape::from_value(self.result_type(work, brands)?) else {
                    return Err(Error::new(
                        work.span.clone(),
                        "expected a scalar, Buffer or String work value",
                    ));
                };
                let cleanup = Ty::Result(
                    ResultShape::Recovery(record, RecoveryValue::Scalar(crate::data::Scalar::Unit)),
                    errors,
                );
                let (args, shape) = crate::adr_0018_finish::Arguments::from_results(
                    Ty::Result(work, Errors::parse(cause, self)?),
                    cleanup,
                    &error.span,
                )?;
                let member = self.finish.intern(args, self, &error.span)?;
                if matches!(work, ResultShape::Buffer(_)) {
                    if success != work.ty() {
                        return Err(Error::new(
                            value.span.clone(),
                            "the cleanup owner must match the work type and allocator identity",
                        ));
                    }
                    return Ok(Ty::Result(shape, member));
                }
                member
            } else if let Ty::Buffer(storage) = success {
                if record.single_brand() != Some(storage.brand) {
                    return Err(Error::new(
                        value.span.clone(),
                        "the returned storage and recovery owner must use the same allocator identity",
                    ));
                }
                return Ok(Ty::Result(
                    ResultShape::Recovery(record, RecoveryValue::Storage(storage.view)),
                    errors,
                ));
            } else {
                errors
            };
            let Some(ResultShape::Scalar(scalar)) = ResultShape::from_value(success) else {
                return Err(Error::new(
                    value.span.clone(),
                    "expected a scalar success value with a cleanup owner",
                ));
            };
            return Ok(Ty::Result(
                ResultShape::Recovery(record, RecoveryValue::Scalar(scalar)),
                errors,
            ));
        }
        if t.name == "Result"
            && let [value, error] = t.args.as_slice()
            && t.bound.is_none()
            && (value.name == "(,)" || self.record(&value.name).is_some_and(|r| r.has_storage()))
        {
            let payload = self.result_type(value, brands)?;
            if payload.owned_record().is_some_and(|r| r.two_brands()) {
                return Err(Error::new(
                    value.span.clone(),
                    "a Result can carry only one allocator identity",
                ));
            }
            let Some(success @ ResultShape::Record(_)) = ResultShape::from_value(payload) else {
                return Err(Error::new(
                    value.span.clone(),
                    "a struct in a Result cannot both own storage and borrow views",
                ));
            };
            return Ok(Ty::Result(
                success,
                Errors::parse_in(
                    error,
                    self,
                    Some(&crate::adr_0018_finish::Owner {
                        success: payload,
                        resolve: &|t| self.result_type(t, brands),
                    }),
                )?,
            ));
        }
        if t.name == "Result"
            && let [value, error] = t.args.as_slice()
            && matches!(value.name.as_str(), "Buffer" | "String" | "Sequence")
            && value.bound.is_none()
            && t.bound.is_none()
        {
            let storage = crate::data::Storage::resolve(value, brands, self)?;
            return Ok(Ty::Result(
                ResultShape::Buffer(storage),
                Errors::parse_in(
                    error,
                    self,
                    Some(&crate::adr_0018_finish::Owner {
                        success: Ty::Buffer(storage),
                        resolve: &|t| self.result_type(t, brands),
                    }),
                )?,
            ));
        }
        self.ty(t)
    }

    pub fn ty(&self, t: &TypeName) -> Result<Ty> {
        if self.generic_records.contains_key(&t.name) {
            let pattern = generics::Pattern::resolve(self, &[], t)?;
            return Ok(pattern.substitute(self, &[])?.unwrap());
        }
        if self.permission(t).is_some() {
            return Err(Error::new(
                t.span.clone(),
                "use a field permission on a parameter or receiver",
            ));
        }
        if let Some(Bound::Fields(selection, names)) = &t.bound {
            let source = self.record(&t.name).ok_or_else(|| {
                Error::new(
                    t.span.clone(),
                    format!(
                        "expected a struct before the field selection, found {}",
                        t.name
                    ),
                )
            })?;
            if !t.args.is_empty() {
                return Err(Error::new(
                    t.span.clone(),
                    "unexpected type arguments on a field selection",
                ));
            }
            let selected = self.records.select(source, *selection, names)?;
            if selected.has_files() {
                return Err(Error::new(
                    t.span.clone(),
                    "owned file fields require a file policy",
                ));
            }
            if selected.has_storage() {
                return Err(Error::new(
                    t.span.clone(),
                    "owned fields require an allocator identity",
                ));
            }
            return Ok(Ty::Record(selected));
        }
        if t.bound.is_some() {
            return Err(Error::new(
                t.span.clone(),
                "expected a read count refinement on the return type",
            ));
        }
        if t.args.is_empty()
            && let Some(id) = self.value_enum(&t.name)
        {
            return Ok(Ty::Enum(id));
        }
        if t.args.is_empty()
            && let Some(Alias::Value(ty)) = self.names.get(&t.name)
        {
            if matches!(ty, Ty::Record(r) if r.has_files()) {
                return Err(Error::new(
                    t.span.clone(),
                    format!("{} requires a file policy", t.name),
                ));
            }
            if let Ty::Record(r) = ty
                && r.has_storage()
            {
                crate::identity::record_brands(*r, t, &[])?;
            }
            return Ok(*ty);
        }
        match (t.name.as_str(), t.args.as_slice()) {
            ("&[]", [item]) => match self.ty(item)? {
                Ty::U8 => Ok(Ty::Bytes),
                Ty::Bytes => Ok(Ty::Arguments),
                Ty::Text => Ok(Ty::TextParts),
                Ty::Record(r) if self.records.get(r).copy => Ok(Ty::RecordSlice(r)),
                Ty::Record(_) => Err(Error::new(
                    item.span.clone(),
                    "slice elements must implement Copy",
                )),
                _ => Err(Error::new(
                    item.span.clone(),
                    "expected a slice of u8, Bytes, &str or a Copy struct",
                )),
            },
            ("|", parts) => crate::unions::Scalars::parse(parts, self),
            ("Int", []) => Ok(Ty::Int),
            ("Unit", []) => Ok(Ty::Unit),
            ("Bool", []) => Ok(Ty::Bool),
            ("Option", [item]) => crate::data::OptionItem::from_ty(self.ty(item)?)
                .map(Ty::Optional)
                .ok_or_else(|| Error::new(item.span.clone(), "Option requires u8, &str or Bytes")),
            ("&str", []) => Ok(Ty::Text),
            ("Bytes", []) => Ok(Ty::Bytes),
            ("u8", []) => Ok(Ty::U8),
            ("u32", []) => Ok(Ty::U32),
            ("u64", []) => Ok(Ty::U64),
            ("i64", []) => Ok(Ty::I64),
            ("Float", []) => Ok(Ty::Float),
            ("usize", []) => Ok(Ty::Usize),
            ("Result", [value, err]) => {
                let success = if value.args.is_empty()
                    && value.bound.is_none()
                    && let Some(member) = self.errors(&value.name)
                    && self.wrappers.contains(&member)
                {
                    self.check_success_enum(member)?;
                    ResultShape::Payload(member)
                } else {
                    ResultShape::success(self.ty(value)?).ok_or_else(|| {
                        Error::new(
                            value.span.clone(),
                            "expected a scalar, Option<u8>, scalar union, supported enum, struct or nested Result",
                        )
                    })?
                };
                Ok(Ty::Result(success, Errors::parse(err, self)?))
            }
            _ => Err(Error::new(
                t.span.clone(),
                format!("unsupported type `{}`", t.name),
            )),
        }
    }
}

pub enum Pending {
    Alias(TypeName),
    Limit(Vec<(String, String)>, TypeName, crate::data::Span),
    Policy(String, String, TypeName, crate::data::Span),
    Branded(String, TypeName),
    Struct {
        has_lifetimes: bool,
        parameters: Vec<String>,
        fields: Vec<StructField>,
        copy: bool,
        span: crate::data::Span,
    },
}

impl Pending {
    fn references(&self) -> Vec<&TypeName> {
        fn collect<'a>(ty: &'a TypeName, refs: &mut Vec<&'a TypeName>) {
            refs.push(ty);
            for arg in &ty.args {
                collect(arg, refs);
            }
        }
        let mut refs = vec![];
        match self {
            Self::Alias(ty) | Self::Policy(_, _, ty, _) => collect(ty, &mut refs),
            Self::Limit(..) => {}
            Self::Branded(_, ty) => refs.push(ty),
            Self::Struct {
                fields, parameters, ..
            } => {
                for StructField { ty, .. } in fields {
                    if parameters.contains(&ty.name)
                        || matches!(ty.name.as_str(), "String" | "Buffer" | "AppendFile")
                    {
                        continue;
                    }
                    refs.push(ty);
                    for arg in &ty.args {
                        if !parameters.contains(&arg.name) {
                            collect(arg, &mut refs);
                        }
                    }
                }
            }
        }
        refs
    }
}

fn resolve_type(aliases: &Aliases, mut t: TypeName) -> Result<Alias> {
    if let Some(Bound::BorrowFields(fields)) = &t.bound {
        let source = aliases
            .record(&t.name)
            .filter(|_| t.args.is_empty())
            .ok_or_else(|| Error::new(t.span.clone(), "expected a struct before `only`"))?;
        return crate::adr_0022_receiver_fields::parameter(aliases, source, fields)
            .map(Alias::Permission);
    }
    if let Some(ty) = aliases.permission(&t) {
        return Ok(Alias::Permission(ty));
    }
    if let Some(Bound::Predicate {
        binder,
        function,
        policy,
        argument,
    }) = &t.bound
    {
        if let Some((_, span)) = policy {
            return Err(Error::new(
                span.clone(),
                "declare a policy parameter on the refinement alias",
            ));
        }
        if binder != argument {
            return Err(Error::new(
                t.span,
                "predicate must refer to the refinement binder",
            ));
        }
        aliases.visibility.check(function, &t.span)?;
        let index = *aliases
            .functions
            .get(function)
            .ok_or_else(|| Error::new(t.span.clone(), format!("unknown predicate {function}")))?;
        t.bound = None;
        if aliases.ty(&t)? != Ty::Bytes {
            return Err(Error::new(t.span, "expected a Bytes refinement"));
        }
        Ok(Alias::Predicate(index))
    } else if let Some(index) = aliases.predicate(&t) {
        Ok(Alias::Predicate(index))
    } else if aliases.is_error_type(&t) {
        Ok(Alias::Errors(Errors::parse(&t, aliases)?))
    } else {
        Ok(Alias::Value(aliases.ty(&t)?))
    }
}

fn resolve_field(
    aliases: &Aliases,
    StructField {
        name,
        public,
        position,
        ty: t,
    }: StructField,
    parameters: &[String],
) -> Result<crate::adr_0035_library_policies::Field> {
    let site = t.span.clone();
    let nested = aliases.record(&t.name).filter(|r| r.has_files());
    let (ty, requirement) = if t.name == "AppendFile" || nested.is_some() {
        let slot = parameters.chunks(2).position(|pair| {
            t.args.len() == pair.len()
                && t.args.iter().zip(pair).all(|(arg, name)| {
                    arg.name == *name && arg.args.is_empty() && arg.bound.is_none()
                })
        });
        let Some(slot) = slot.filter(|_| t.bound.is_none()) else {
            return Err(Error::new(
                site,
                "a file field must use the struct's policy and grant parameters in order",
            ));
        };
        let ty = if let Some(record) = nested {
            if parameters.len() > 2
                || record.files[1].is_some()
                || record.files[0].unwrap().grant.is_some() != (parameters.len() == 2)
            {
                return Err(Error::new(
                    site,
                    "a nested file owner must use the struct's policy and grant parameters in order",
                ));
            }
            Ty::Record(record)
        } else {
            Ty::OwnedFile(crate::adr_0031_grant_identity::FileScope {
                read_only: false,
                policy: crate::adr_0030_generic_scopes::Policy::Parameter(2 * slot),
                grant: (t.args.len() == 2).then_some(2 * slot + 1),
            })
        };
        (ty, None)
    } else if !parameters.is_empty()
        && matches!(t.name.as_str(), "String" | "Buffer")
        && t.bound.is_none()
        || parameters.len() == 1
            && aliases
                .record(&t.name)
                .is_some_and(|r| r.has_storage() && !r.two_brands())
            && !t.args.is_empty()
    {
        (aliases.result_type(&t, parameters)?, None)
    } else if t.args.is_empty()
        && t.bound.is_none()
        && let Some(id) = aliases.value_enum(&t.name)
    {
        (Ty::Enum(id), None)
    } else if let Some(bound) = aliases.parameter_bound(&t, &name, &[])? {
        (aliases.limit_base(&t)?, Some(Requirement::Bound(bound)))
    } else {
        match resolve_type(aliases, t)? {
            Alias::Predicate(index) => (Ty::Bytes, Some(Requirement::Predicate(index))),
            Alias::Value(
                ty @ (Ty::Union(_)
                | Ty::Record(_)
                | Ty::Bool
                | Ty::U8
                | Ty::U32
                | Ty::U64
                | Ty::I64
                | Ty::Float
                | Ty::Usize
                | Ty::Int
                | Ty::Unit
                | Ty::Bytes
                | Ty::Text),
            ) => (ty, None),
            _ => {
                return Err(Error::new(
                    site,
                    "a struct field requires a scalar, union, view, struct or owned storage",
                ));
            }
        }
    };
    Ok(crate::adr_0035_library_policies::Field {
        name,
        scope: aliases.visibility.member_scope(public, position),
        ty,
        requirement,
    })
}

fn check_copy(
    aliases: &Aliases,
    copy: bool,
    f: &crate::adr_0035_library_policies::Field,
    site: &crate::data::Span,
) -> Result<()> {
    if copy && f.ty.owns_resource() {
        return Err(Error::new(
            site.clone(),
            format!("cannot implement Copy because `{}` owns storage", f.name),
        ));
    }
    if copy && let Ty::Record(inner) = f.ty {
        let nested = aliases.records.get(inner);
        if !nested.copy {
            return Err(Error::new(
                site.clone(),
                format!(
                    "cannot implement Copy because field `{}` has move-only type {}",
                    f.name, nested.name
                ),
            )
            .related(nested.span.clone(), "move-only struct declared here"));
        }
    }
    Ok(())
}

pub fn resolve(
    aliases: &mut Aliases,
    declarations: Vec<(String, Pending)>,
    functions: &[Function],
    payloads: Vec<(Errors, usize, Vec<TypeName>)>,
) -> Result<()> {
    let mut results = Vec::new();
    aliases.functions = functions
        .iter()
        .enumerate()
        .map(|(i, f)| (f.header.name.clone(), i))
        .collect();
    crate::diagnostic::resolve_aliases(
        "type",
        declarations.into_iter().collect(),
        Pending::references,
        |name, decl| {
            let (alias, span) = match decl {
                Pending::Limit(parameters, ty, span) => {
                    return aliases.declare_limit(name.to_owned(), parameters, ty, span);
                }
                Pending::Policy(parameter, contract, ty, span) => {
                    return aliases.declare_policy(name.to_owned(), parameter, contract, ty, span);
                }
                Pending::Alias(t) => {
                    let span = t.span.clone();
                    (resolve_type(aliases, t)?, span)
                }
                Pending::Branded(brand, t) => {
                    let ty = aliases.result_type(&t, &[brand])?;
                    if !matches!(ty,Ty::Record(r) if r.single_brand().is_some()) {
                        return Err(Error::new(
                            t.span,
                            "allocator alias requires a struct with one live allocator parameter",
                        ));
                    }
                    (Alias::Value(ty), t.span)
                }
                Pending::Struct {
                    has_lifetimes,
                    parameters,
                    fields,
                    copy,
                    span,
                } => {
                    let mut seen = BTreeSet::new();
                    Error::collect(fields.iter().map(|field| {
                        if field.name == "ptr" {
                            return Err(Error::new(
                                field.ty.span.clone(),
                                "ptr is reserved for byte references",
                            ));
                        }
                        if !seen.insert(field.name.clone()) {
                            return Err(Error::new(
                                field.ty.span.clone(),
                                format!("duplicate field `{}` in {name}", field.name),
                            ));
                        }
                        Ok(())
                    }))?;
                    if fields.iter().any(|field| {
                        generics::uses_parameter(&field.ty, &parameters, &|name| {
                            aliases.generic_records.contains_key(name)
                        })
                    }) {
                        if has_lifetimes {
                            return Err(Error::new(
                                span,
                                "ordinary type parameters cannot share a record with stored lifetimes",
                            ));
                        }
                        let template = generics::Template::declare(
                            aliases, name, parameters, fields, copy, span,
                        )?;
                        aliases.generic_records.insert(name.to_owned(), template);
                        return Ok(());
                    }
                    if !matches!(parameters.len(), 0..=2 | 4)
                        || parameters.iter().collect::<BTreeSet<_>>().len() != parameters.len()
                    {
                        return Err(Error::new(
                            span,
                            "expected up to two distinct allocator parameters or a policy and a distinct optional grant for each file",
                        ));
                    }
                    if parameters.len() == 4
                        && (fields.iter().filter(|f| f.ty.name == "AppendFile").count() != 2
                            || fields
                                .iter()
                                .any(|f| matches!(f.ty.name.as_str(), "String" | "Buffer")))
                    {
                        return Err(Error::new(
                            span,
                            "two grant parameters require two direct AppendFile fields and no allocator",
                        ));
                    }
                    let mut declaration = crate::adr_0035_library_policies::Declaration {
                        name: name.to_owned(),
                        positional: false,
                        fields: vec![],
                        root: 0,
                        copy,
                        span: span.clone(),
                    };
                    declaration.fields = Error::collect(fields.into_iter().map(|field| {
                        let site = field.ty.span.clone();
                        let f = resolve_field(aliases, field, &parameters)?;
                        check_copy(aliases, copy, &f, &site)?;
                        Ok(std::rc::Rc::new(f))
                    }))?;
                    let record = aliases.records.declare(declaration);
                    if parameters.len() == 4 && record.files.contains(&None) {
                        return Err(Error::new(
                            span,
                            "each struct grant parameter must name a file field",
                        ));
                    }
                    if record.has_files() && record.has_storage() {
                        return Err(Error::new(
                            span,
                            "a file policy cannot also name an allocator identity",
                        ));
                    }
                    if parameters.len() == 2 && !record.has_files() {
                        if !record.two_brands() {
                            return Err(Error::new(
                                span,
                                "each struct allocator parameter must name an owned field",
                            ));
                        }
                        let declaration = aliases.records.get(record);
                        if record.borrowed
                            || declaration
                                .fields
                                .iter()
                                .any(|f| matches!(f.ty, Ty::Record(_)))
                            || declaration
                                .fields
                                .iter()
                                .filter(|f| f.ty.holds_buffer())
                                .count()
                                != 2
                        {
                            return Err(Error::new(
                                span,
                                "a struct with two allocator parameters requires two direct storage fields and no views or nested structs",
                            ));
                        }
                    }
                    if !parameters.is_empty() && !record.has_storage() && !record.has_files() {
                        return Err(Error::new(span, "unused struct allocator identity"));
                    }
                    (Alias::Value(Ty::Record(record)), span)
                }
            };
            if reserved_type(name) && !(name == "Bytes" && matches!(alias, Alias::Value(Ty::Bytes)))
            {
                return Err(Error::new(span, format!("cannot redefine {name}")));
            }
            if let Alias::Value(Ty::Result(success, errors)) = alias {
                results.push((success, errors, span));
            }
            aliases.names.insert(name.to_owned(), alias);
            Ok(())
        },
    )?;
    // Result aliases resolve before the fields of their enums.
    aliases.resolve_payloads(payloads)?;
    for (success, errors, site) in results {
        match success {
            ResultShape::Payload(member) => aliases.check_success_enum(member)?,
            ResultShape::Nested(_, inner) => aliases.check_error_type(inner, &site)?,
            _ => {}
        }
        aliases.check_error_type(errors, &site)?;
    }
    Ok(())
}

fn validate_shape(f: &crate::data::Signature) -> Result<()> {
    if !matches!(f.params.as_slice(), [(_, Ty::Bytes)])
        || f.result != Ty::Bool
        || !f.needs.is_empty()
        || !f.callbacks.is_empty()
        || !f.predicates.is_empty()
        || !f.limits.is_empty()
    {
        return Err(Error::new(
            f.span.clone(),
            "expected an effect-free predicate from Bytes to Bool",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    #[test]
    fn aliases_apply_in_local_annotations_and_read_contracts() {
        let s = include_str!("../tests/programs/aliases.alu");
        let p = compile(s).unwrap();
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut vec![],
                &mut vec![],
                &mut System
            ),
            Some(0)
        );
        let bad = s.replace("ok: Accepted", "ok: Count");
        assert!(
            compile(&bad)
                .err()
                .unwrap()
                .message
                .contains("expected usize")
        );
        let cycle = "type First = Second; type Second = Third; type Third = Second;";
        let error = compile(cycle).err().unwrap();
        assert_eq!(error.span.start, cycle.rfind("Second").unwrap());
    }
}

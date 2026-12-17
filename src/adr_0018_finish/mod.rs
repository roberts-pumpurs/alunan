//! FinishError<T, W, C> has one nominal identity for each resolved triple.
//! The library body is ordinary Alunan and goes through the caller's checks.
use crate::{
    aliases::Aliases,
    data::{Errors, RecoveryValue, ResultShape, Span, Ty},
    diagnostic::{Error, Result},
    recover::{CleanupOwner, CompletedValue, Field, Payload},
    syntax::{self, Declaration, Function, Parameter, TypeName},
};
use std::cell::OnceCell;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Value(CompletedValue),
    // The enclosing Result supplies the allocator or file scope. Renaming
    // its parameters at a call does not change the runtime error tag.
    Owner(CleanupOwner),
}

impl Work {
    fn resolve(shape: Option<ResultShape>, site: &Span) -> Result<Self> {
        if let Some(set) = shape.and_then(CompletedValue::from_shape) {
            return Ok(Self::Value(set));
        }
        match shape {
            Some(ResultShape::Buffer(s)) => Ok(Self::Owner(CleanupOwner::Buffer(s.view))),
            Some(ResultShape::File(scope)) => Ok(Self::Owner(CleanupOwner::File {
                granted: scope.grant.is_some(),
            })),
            Some(ResultShape::Record(record)) if Ty::Record(record).owns_resource() => {
                Ok(Self::Owner(CleanupOwner::Record(record.id)))
            }
            _ => Err(Error::new(
                site.clone(),
                "finish requires a scalar, scalar union, fieldless enum, Buffer, String, AppendFile, owned pair or owned struct work value",
            )),
        }
    }

    fn field(self) -> Field {
        match self {
            Self::Value(set) => Field::Value(set),
            Self::Owner(v) => Field::Owner(v),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Arguments {
    value: Work,
    pub work: Errors,
    pub cleanup: Errors,
    // Only the record identity belongs in the nominal type. The enclosing
    // Result carries the caller's allocator parameter.
    retry: Option<usize>,
}

pub struct Owner<'a> {
    pub success: Ty,
    pub resolve: &'a dyn Fn(&TypeName) -> Result<Ty>,
}

impl Arguments {
    pub fn from_types(ty: &TypeName, aliases: &Aliases, owner: Option<&Owner<'_>>) -> Result<Self> {
        let [value, work, cleanup] = ty.args.as_slice() else {
            return Err(Error::new(ty.span.clone(), "expected FinishError<T, W, C>"));
        };
        let ty = if matches!(
            value.name.as_str(),
            "Buffer" | "String" | "AppendFile" | "(,)"
        ) || aliases
            .record(&value.name)
            .is_some_and(|r| r.has_storage() || r.has_files())
        {
            let Some(owner) = owner else {
                return Err(Error::new(
                    value.span.clone(),
                    "an owned FinishError requires the same owner in the Result success type",
                ));
            };
            let actual = (owner.resolve)(value)?;
            if actual != owner.success {
                if owner.success.owns_file() {
                    return Err(Error::new(
                        value.span.clone(),
                        "the cleanup owner must match the work file type, policy and grant",
                    ));
                }
                return Err(Error::new(
                    value.span.clone(),
                    "the cleanup owner must match the work type and allocator identity",
                ));
            }
            actual
        } else {
            aliases.ty(value)?
        };
        let value = Work::resolve(ResultShape::from_value(ty), &value.span)?;
        Ok(Self {
            value,
            work: Errors::parse(work, aliases)?,
            cleanup: Errors::parse(cleanup, aliases)?,
            retry: None,
        })
    }

    pub fn from_results(work: Ty, cleanup: Ty, span: &Span) -> Result<(Self, ResultShape)> {
        let (Ty::Result(value, work), Ty::Result(close, cleanup)) = (work, cleanup) else {
            return Err(Error::new(
                span.clone(),
                "finish expects Result<T, W> and Result<Unit, C>",
            ));
        };
        let (retry, result) = match close {
            ResultShape::UNIT => (None, value),
            ResultShape::Recovery(record, RecoveryValue::Scalar(crate::data::Scalar::Unit))
                if !cleanup.owns() =>
            {
                let success = match value {
                    ResultShape::Scalar(scalar) => RecoveryValue::Scalar(scalar),
                    ResultShape::Buffer(storage)
                        if record.single_brand() == Some(storage.brand) =>
                    {
                        RecoveryValue::Storage(storage.view)
                    }
                    ResultShape::Buffer(_) => {
                        return Err(Error::new(
                            span.clone(),
                            "the work buffer and retry handle must use the same allocator identity",
                        ));
                    }
                    _ => {
                        return Err(Error::new(
                            span.clone(),
                            "finish with a retry handle requires a scalar, Buffer or String work value",
                        ));
                    }
                };
                (Some(record.id), ResultShape::Recovery(record, success))
            }
            _ => {
                return Err(Error::new(
                    span.clone(),
                    "finish expects Result<T, W> and Result<Unit, C>",
                ));
            }
        };
        let value = Work::resolve(Some(value), span)?;
        Ok((
            Self {
                value,
                work,
                cleanup,
                retry,
            },
            result,
        ))
    }

    fn names(self, aliases: &Aliases) -> [String; 3] {
        [
            self.value.field().name(aliases),
            self.work.name(aliases),
            match self.retry {
                Some(id) => format!(
                    "({}, {})",
                    aliases.records.name(id),
                    self.cleanup.name(aliases)
                ),
                None => self.cleanup.name(aliases),
            },
        ]
    }

    pub fn function(self, aliases: &Aliases, site: &Span) -> Result<Function> {
        let mut library = syntax::parse(include_str!("finish.alu"))?;
        let Some(Declaration::Function(mut f)) = library.pop() else {
            return Err(Error::new(
                site.clone(),
                "missing finish library definition",
            ));
        };
        let names = self.names(aliases);
        let params = std::mem::take(&mut f.header.generics);
        let parameters: &[&str] = match self.value {
            Work::Value(_) if self.retry.is_some() => &["A"],
            Work::Value(_) => &[],
            Work::Owner(CleanupOwner::File { granted: true }) => &["S", "G"],
            Work::Owner(CleanupOwner::Record(id)) => {
                let record = aliases.records.by_id(id);
                let root = aliases.records.get(record).root;
                match aliases.records.by_id(root).files {
                    [_, Some(_)] => &["S", "G", "T", "H"],
                    [Some(scope), _] if scope.grant.is_some() => &["S", "G"],
                    _ => &["A"],
                }
            }
            Work::Owner(_) => &["A"],
        };
        for &name in parameters {
            f.header.generics.push(syntax::Generic {
                arguments: vec![],
                name: name.into(),
                bound: None,
            });
        }
        let simple = |name: String| TypeName {
            name,
            args: vec![],
            bound: None,
            span: site.clone(),
        };
        let replace = |ty: &mut TypeName| {
            let mut pending = vec![ty];
            while let Some(t) = pending.pop() {
                t.span = site.clone();
                if let Some(i) = params.iter().position(|p| p.name == t.name) {
                    t.name = names[i].clone();
                    let members: Vec<String> = match (i, self.value) {
                        (0, Work::Value(CompletedValue::Scalars(set)))
                            if matches!(set.shape(), ResultShape::Union(_)) =>
                        {
                            set.members().map(|m| m.ty().name(aliases)).collect()
                        }
                        (1, _) if !self.work.single() => {
                            self.work.iter().map(|m| m.name(aliases)).collect()
                        }
                        (2, _) if !self.cleanup.single() => {
                            self.cleanup.iter().map(|m| m.name(aliases)).collect()
                        }
                        _ => Vec::new(),
                    };
                    if !members.is_empty() {
                        t.name = "|".into();
                        t.args = members.into_iter().map(simple).collect();
                        continue;
                    }
                    let record = match (i, self.retry, self.value) {
                        (2, Some(id), _) => {
                            t.name = "(,)".into();
                            t.args = [aliases.records.name(id), self.cleanup.name(aliases)]
                                .map(simple)
                                .into();
                            Some(id)
                        }
                        (0, _, Work::Owner(CleanupOwner::Record(id))) => Some(id),
                        _ => None,
                    };
                    if record.is_some() || i == 0 && matches!(self.value, Work::Owner(_)) {
                        let t = if i == 2 { &mut t.args[0] } else { t };
                        if let Some(id) = record {
                            let record = aliases.records.by_id(id);
                            let decl = aliases.records.get(record);
                            if decl.positional {
                                t.name = "(,)".into();
                                t.args = decl
                                    .fields
                                    .iter()
                                    .map(|field| {
                                        let Ty::Buffer(storage) = field.ty else {
                                            unreachable!("storage pair")
                                        };
                                        let mut component = simple(storage.name().into());
                                        component.args.push(simple(parameters[0].into()));
                                        component
                                    })
                                    .collect();
                                continue;
                            }
                            if decl.root != record.id {
                                t.name = aliases.records.root_name(record);
                                t.bound = Some(syntax::Bound::Fields(
                                    crate::adr_0021_typed_remainders::Selection::Only,
                                    decl.fields
                                        .iter()
                                        // These names reconstruct the input type. The caller
                                        // only passes the remainder as a whole.
                                        .map(|f| (f.name.clone(), decl.span.clone()))
                                        .collect(),
                                ));
                            }
                        }
                        t.args
                            .extend(parameters.iter().map(|&name| simple(name.into())));
                        continue;
                    }
                }
                pending.extend(&mut t.args);
            }
        };
        for param in &mut f.header.params {
            if let Parameter::Value { ty, .. } = param {
                replace(ty);
            }
        }
        replace(&mut f.header.result);
        f.header.name = format!("finish<{}>", names.join(", "));
        f.header.span = site.clone();
        Ok(f)
    }
}

struct Instance {
    site: Span,
    member: Errors,
    args: Arguments,
    name: String,
    variants: [String; 3],
}

impl Instance {
    fn payload(&self, index: usize) -> Option<Payload> {
        let Arguments {
            value,
            work,
            cleanup,
            ..
        } = self.args;
        Some(match index {
            0 => Payload {
                first: Field::Error(work),
                second: None,
            },
            1 => Payload {
                first: value.field(),
                second: Some(cleanup),
            },
            2 => Payload {
                first: Field::Error(work),
                second: Some(cleanup),
            },
            _ => return None,
        })
    }
}

// Stable slots let patterns borrow variant names while another declaration
// requests a new instantiation. The union mask limits the number of slots.
#[derive(Default)]
pub struct Instances(OnceCell<Vec<OnceCell<Instance>>>);

impl Instances {
    fn iter(&self) -> impl Iterator<Item = &Instance> {
        self.0.get().into_iter().flatten().map_while(OnceCell::get)
    }

    pub fn enums(&self) -> impl Iterator<Item = (Errors, &str, &[String])> {
        self.iter()
            .map(|i| (i.member, i.name.as_str(), i.variants.as_slice()))
    }

    pub fn payload(&self, member: Errors, index: usize) -> Option<Payload> {
        self.iter().find(|i| i.member == member)?.payload(index)
    }

    pub fn select(&self, allowed: Errors, site: &Span) -> Result<Errors> {
        let mut choices = self.iter().filter(|i| allowed.contains(i.member));
        match (choices.next(), choices.next()) {
            (Some(i), None) => Ok(i.member),
            (None, _) => Err(Error::new(
                site.clone(),
                "the expected error set contains no FinishError",
            )),
            _ => Err(Error::new(
                site.clone(),
                "ambiguous FinishError, name a concrete type alias",
            )),
        }
    }

    // Alias resolution can intern a FinishError before payload types are known.
    pub fn check_causes(&self, aliases: &Aliases) -> Result<()> {
        for i in self.iter() {
            aliases.check_cause(i.args.work, &i.site)?;
            aliases.check_cause(i.args.cleanup, &i.site)?;
        }
        Ok(())
    }

    pub fn intern(&self, args: Arguments, aliases: &Aliases, site: &Span) -> Result<Errors> {
        if let Some(i) = self.iter().find(|i| i.args == args) {
            return Ok(i.member);
        }
        aliases.check_cause(args.work, site)?;
        aliases.check_cause(args.cleanup, site)?;
        let index = aliases.enums().count();
        let member = match args.value {
            Work::Value(_) if args.retry.is_some() => Errors::owned_pair(index),
            Work::Owner(_) => Errors::owned_pair(index),
            Work::Value(_) => Errors::declared(index, true),
        }
        .ok_or_else(|| {
            Error::new(
                site.clone(),
                "too many enum types for this compiler's error set",
            )
        })?;
        let slots = self.0.get_or_init(|| {
            (0..Errors::CAPACITY - index)
                .map(|_| OnceCell::new())
                .collect()
        });
        let next = self.iter().count();
        let name = format!("FinishError<{}>", args.names(aliases).join(", "));
        Ok(slots[next]
            .get_or_init(|| Instance {
                site: site.clone(),
                member,
                args,
                name,
                variants: ["Work".into(), "Cleanup".into(), "Both".into()],
            })
            .member)
    }
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    #[test]
    fn finish_outcomes_isolate_library_locals_and_share_concrete_types() {
        let source = r#"
            effect work { fn check() -> Bool; }
            effect c { fn count() -> usize; }
            type First = FinishError<Bool, ReadError, WriteError>;
            type Second = FinishError<usize, Overflow, WriteError>;
            fn verify() -> Result<Bool, First> {
                let read: Result<Bool, ReadError> = Ok(true);
                let closed: Result<Unit, WriteError> = Ok(());
                finish(move read, move closed)
            }
            fn number() -> Result<usize, Second> {
                let closed: Result<Unit, WriteError> = Ok(());
                finish(checkedAdd(1, 2), move closed)
            }
            fn main(args: &[Bytes]) -> Int {
                let item: Result<Bool, ReadError> = Ok(false);
                let closed: Result<Unit, WriteError> = Ok(());
                let failed = match finish(move item, move closed) {
                    Ok(n) => n,
                    Err(_) => true,
                };
                if failed { return 1; }
                let good = match verify() { Ok(b) => b, Err(_) => false };
                if !good { return 2; }
                match number() {
                    Ok(n) => match n == 3 { true => 0, false => 3 },
                    Err(_) => 4,
                }
            }
        "#;
        let p = compile(source).unwrap();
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
        assert_eq!(
            p.signatures
                .iter()
                .filter(|s| s.name.starts_with("finish<"))
                .count(),
            2
        );
    }

    #[test]
    fn finish_outcomes_require_a_unique_union_member_or_explicit_alias() {
        let source = r#"
            type A = FinishError<Bool, ReadError, WriteError>;
            type B = FinishError<Bool, WriteError, ReadError>;
            fn status(result: Result<Bool, A | B>) -> Int {
                match move result {
                    Ok(_) => 0,
                    Err(A.Both(_, _)) => 1,
                    Err(_: A) => 2,
                    Err(_: B) => 3,
                }
            }
        "#;
        compile(source).unwrap();
        let err = compile(&source.replace("A.Both", "FinishError.Both"))
            .err()
            .unwrap();
        assert!(err.message.contains("ambiguous FinishError"), "{err:?}");
    }
}

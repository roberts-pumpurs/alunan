//! rustdoc IDs are document-local. Resolve the public spelling first and
//! check the resulting item, even if a re-export crossed a private module.
use super::{
    Access, ByteInput, Dependency, Output, Owner, OwnerId, Passing, Payload, Signature,
    Specialization,
};
use serde::{Deserialize, de::IgnoredAny};
use std::collections::{BTreeMap, BTreeSet};

const SCHEMA: u32 = 61;
type Id = u32;

#[derive(Deserialize)]
struct Version {
    format_version: u32,
}

#[derive(Deserialize)]
pub struct Document {
    root: Id,
    index: BTreeMap<Id, Item>,
    paths: BTreeMap<Id, ItemPath>,
    external_crates: BTreeMap<Id, ExternalCrate>,
}

#[derive(Deserialize)]
struct ItemPath {
    crate_id: Id,
    path: Vec<String>,
    kind: String,
}

#[derive(Deserialize)]
struct ExternalCrate {
    name: String,
}

#[derive(Deserialize)]
struct Item {
    name: Option<String>,
    visibility: Visibility,
    inner: Inner,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Visibility {
    Named(String),
    Restricted(IgnoredAny),
}

#[derive(Deserialize)]
struct Inner {
    module: Option<Module>,
    function: Option<Function>,
    type_alias: Option<TypeAlias>,
    r#struct: Option<Struct>,
    r#use: Option<Export>,
}

#[derive(Deserialize)]
struct Module {
    items: Vec<Id>,
}

#[derive(Deserialize)]
struct Export {
    id: Option<Id>,
    name: String,
    is_glob: bool,
}

#[derive(Deserialize)]
struct TypeAlias {
    r#type: Type,
    generics: Generics,
}

#[derive(Deserialize)]
struct Struct {
    generics: Generics,
}

#[derive(Deserialize)]
struct Function {
    header: Header,
    sig: FunctionType,
    generics: Generics,
}

#[derive(Deserialize)]
struct Header {
    is_unsafe: bool,
    is_async: bool,
    abi: Abi,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Abi {
    Named(String),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct Generics {
    params: Vec<Parameter>,
    where_predicates: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
struct Parameter {
    name: String,
    kind: ParameterKind,
}

#[derive(Deserialize)]
struct ParameterKind {
    r#type: Option<IgnoredAny>,
    r#const: Option<Constant>,
}

#[derive(Deserialize)]
struct Constant {
    r#type: Type,
}

pub struct Resolved {
    pub item: Id,
    pub argument: Option<Specialization>,
    pub signature: Signature,
}

#[derive(Deserialize)]
struct FunctionType {
    inputs: Vec<(String, Type)>,
    output: Option<Type>,
    is_c_variadic: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Type {
    ImplTrait {
        #[serde(rename = "impl_trait")]
        _bounds: IgnoredAny,
    },
    Generic {
        generic: String,
    },
    Primitive {
        primitive: String,
    },
    Reference {
        borrowed_ref: Reference,
    },
    Slice {
        slice: Box<Type>,
    },
    Array {
        array: Array,
    },
    Named {
        resolved_path: NamedType,
    },
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct NamedType {
    id: Id,
    args: Option<Arguments>,
}

#[derive(Deserialize)]
struct Arguments {
    angle_bracketed: Parameters,
}

#[derive(Deserialize)]
struct Parameters {
    args: Vec<Argument>,
    constraints: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
struct Argument {
    r#type: Type,
}

#[derive(Deserialize)]
struct Array {
    r#type: Box<Type>,
    len: String,
}

#[derive(Deserialize)]
struct Reference {
    is_mutable: bool,
    lifetime: Option<String>,
    r#type: Box<Type>,
}

impl Type {
    fn primitive(&self, name: &str) -> bool {
        matches!(self,Self::Primitive {primitive} if primitive == name)
    }

    fn payload(&self) -> Option<Payload> {
        if self.primitive("u32") {
            return Some(Payload::U32);
        }
        match self.bytes()? {
            ByteInput::Array(n) => Some(Payload::Array(n)),
            ByteInput::Slice(_) => None,
        }
    }

    fn bytes(&self) -> Option<ByteInput> {
        if let Self::Array { array } = self {
            if !array.r#type.primitive("u8") || !array.len.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            return Some(ByteInput::Array(array.len.parse().ok()?));
        }
        let Self::Reference { borrowed_ref: r } = self else {
            return None;
        };
        if r.lifetime.is_some()
            || !matches!(&*r.r#type, Self::Slice{slice} if slice.primitive("u8"))
        {
            return None;
        }
        Some(ByteInput::Slice(if r.is_mutable {
            Access::Exclusive
        } else {
            Access::Shared
        }))
    }
}

impl Function {
    fn specialization(
        &self,
        requested: Option<Specialization>,
    ) -> Result<Option<Specialization>, String> {
        let param = match self.generics.params.as_slice() {
            [] if requested.is_some() => {
                return Err("this Rust function takes no generic arguments".into());
            }
            [] if self.generics.where_predicates.is_empty() => return Ok(None),
            [param] => param,
            _ => return Err("expected one Rust type or const parameter".into()),
        };
        let [(_, input)] = self.sig.inputs.as_slice() else {
            return Err("cannot select a Rust type from its result or bounds alone".into());
        };
        if let Type::Generic { generic } = input
            && generic == &param.name
            && param.kind.r#type.is_some()
        {
            return match requested {
                Some(Specialization::Length(_)) => Err("expected a Rust type argument".into()),
                other => Ok(Some(other.unwrap_or(Specialization::Slice(Access::Shared)))),
            };
        }
        if let Type::Array { array } = input
            && array.len == param.name
            && array.r#type.primitive("u8")
            && param
                .kind
                .r#const
                .as_ref()
                .is_some_and(|c| c.r#type.primitive("usize"))
        {
            return match requested {
                Some(Specialization::Length(_)) => Ok(requested),
                _ => Err("specify the Rust array length as ::<N> on the import".into()),
            };
        }
        Err("expected one Rust type parameter used directly as the input or a const byte array length".into())
    }
}

impl Document {
    // rustdoc item IDs are local to this document. Keep only the resolved
    // declaration path and the selected crate instance across imports.
    fn owner<'a>(
        &'a self,
        mut ty: &'a Type,
        dep: &Dependency,
        owners: &mut Vec<Owner>,
    ) -> Option<OwnerId> {
        let mut seen = BTreeSet::new();
        loop {
            let Type::Named {
                resolved_path: named,
            } = ty
            else {
                return None;
            };
            if named.args.is_some() || !seen.insert(named.id) {
                return None;
            }
            let item = self.index.get(&named.id)?;
            if !matches!(&item.visibility, Visibility::Named(s) if s == "public") {
                return None;
            }
            if let Some(alias) = &item.inner.type_alias {
                if !alias.generics.params.is_empty() {
                    return None;
                }
                ty = &alias.r#type;
                continue;
            }
            let path = self.paths.get(&named.id)?;
            if path.crate_id != self.paths.get(&self.root)?.crate_id
                || path.kind != "struct"
                || !item.inner.r#struct.as_ref()?.generics.params.is_empty()
            {
                return None;
            }
            let path = path.path.get(1..)?;
            if path.is_empty() || !path.iter().all(|n| super::identifier(n)) {
                return None;
            }
            if let Some(i) = owners
                .iter()
                .position(|o| o.instance == dep.instance && o.path == path)
            {
                return Some(OwnerId(i));
            }
            let id = OwnerId(owners.len());
            owners.push(Owner {
                instance: dep.instance,
                path: path.to_vec(),
                name: format!("rust::{}::{}", dep.alias, path.join("::")),
                release: String::new(),
            });
            return Some(id);
        }
    }

    fn output(&self, ty: &Type, dep: &Dependency, owners: &mut Vec<Owner>) -> Option<Output> {
        let mut payload = |ty: &Type| {
            ty.payload()
                .or_else(|| self.owner(ty, dep, owners).map(Payload::Owner))
        };
        if let Some(value) = payload(ty) {
            return Some(Output::Value(value));
        }
        let Type::Named { resolved_path } = ty else {
            return None;
        };
        let path = self.paths.get(&resolved_path.id)?;
        let params = &resolved_path.args.as_ref()?.angle_bracketed;
        if path.kind != "enum"
            || self.external_crates.get(&path.crate_id)?.name != "core"
            || !params.constraints.is_empty()
        {
            return None;
        }
        match params.args.as_slice() {
            [item] if path.path == ["core", "option", "Option"] && item.r#type.primitive("u8") => {
                Some(Output::OptionU8)
            }
            [ok, err]
                if path.path == ["core", "result", "Result"] && err.r#type.primitive("u32") =>
            {
                Some(Output::Result(payload(&ok.r#type)?))
            }
            _ => None,
        }
    }

    pub fn parse(json: &[u8], producer: &str) -> Result<Self, String> {
        let version: Version = serde_json::from_slice(json)
            .map_err(|e| format!("{producer}: missing rustdoc schema: {e}"))?;
        if version.format_version != SCHEMA {
            return Err(format!(
                "{producer}: rustdoc schema {}, expected {SCHEMA}",
                version.format_version
            ));
        }
        serde_json::from_slice(json)
            .map_err(|e| format!("{producer}: invalid rustdoc schema {SCHEMA}: {e}"))
    }

    fn item(&self, id: Id) -> Result<&Item, String> {
        self.index
            .get(&id)
            .ok_or_else(|| "unresolved Rust re-export origin".to_string())
    }

    fn lookup(
        &self,
        module: Id,
        name: &str,
        leaf: bool,
        visited: &mut BTreeSet<Id>,
    ) -> Result<BTreeSet<Id>, String> {
        if !visited.insert(module) {
            return Ok(BTreeSet::new());
        }
        let items = &self
            .item(module)?
            .inner
            .module
            .as_ref()
            .ok_or("expected a Rust module")?
            .items;
        let mut explicit = BTreeSet::new();
        let mut globs = Vec::new();
        for &id in items {
            let item = self.item(id)?;
            if !matches!(&item.visibility, Visibility::Named(s) if s=="public") {
                continue;
            }
            let origin = if let Some(export) = &item.inner.r#use {
                if export.is_glob {
                    globs.push(export.id);
                    continue;
                }
                if export.name != name {
                    continue;
                }
                export.id.ok_or("unknown Rust export origin")?
            } else if item.name.as_deref() == Some(name) {
                id
            } else {
                continue;
            };
            let found = &self.item(origin)?.inner;
            if leaf && found.function.is_some() || !leaf && found.module.is_some() {
                explicit.insert(origin);
            }
        }
        if explicit.is_empty() {
            for glob in globs {
                explicit.extend(self.lookup(
                    glob.ok_or("unknown Rust glob origin")?,
                    name,
                    leaf,
                    visited,
                )?);
            }
        }
        Ok(explicit)
    }

    pub fn signature(
        &self,
        path: &[String],
        requested: Option<Specialization>,
        dep: &Dependency,
        owners: &mut Vec<Owner>,
    ) -> Result<Resolved, String> {
        let mut current = self.root;
        for (i, name) in path.iter().enumerate() {
            let matches = self.lookup(current, name, i + 1 == path.len(), &mut BTreeSet::new())?;
            if matches.len() > 1 {
                return Err(format!("ambiguous Rust export {name}"));
            }
            current = matches
                .into_iter()
                .next()
                .ok_or_else(|| format!("no public Rust item {name}"))?;
        }
        let f = self
            .item(current)?
            .inner
            .function
            .as_ref()
            .ok_or("expected a Rust function")?;
        let unsupported = || {
            "expected a safe Rust fn taking an optional owner and optional byte input and returning u32, [u8; N] or a movable struct, optionally in Result<_, u32>, or returning Option<u8>"
                .to_string()
        };
        if f.header.is_unsafe
            || f.header.is_async
            || !matches!(&f.header.abi,Abi::Named(name) if name=="Rust")
            || f.sig.is_c_variadic
        {
            return Err(unsupported());
        }
        // The pinned implementation and the typed adapter check the exact
        // closure bound. Only an admitted visitor can use this shape.
        let visitor = matches!(f.sig.inputs.as_slice(),
            [(_, bytes), (_, Type::ImplTrait {..})] if bytes.bytes() == Some(ByteInput::Slice(Access::Shared)));
        let argument = if visitor {
            None
        } else {
            f.specialization(requested)?
        };
        let (owner, bytes) = if visitor {
            (None, Some(ByteInput::Slice(Access::Shared)))
        } else if let Some(arg) = argument {
            (None, Some(arg.input()))
        } else {
            match f.sig.inputs.as_slice() {
                [] => (None, None),
                [(_, arg)] if let Some(bytes) = arg.bytes() => (None, Some(bytes)),
                [(_, first), tail @ ..] => {
                    let (ty, pass) = match first {
                        Type::Reference { borrowed_ref: r } if r.lifetime.is_none() => (
                            &*r.r#type,
                            Passing::Borrow(if r.is_mutable {
                                Access::Exclusive
                            } else {
                                Access::Shared
                            }),
                        ),
                        _ => (first, Passing::Consume),
                    };
                    let id = self.owner(ty, dep, owners).ok_or_else(unsupported)?;
                    let bytes = match tail {
                        [] => None,
                        [(_, arg)] => Some(arg.bytes().ok_or_else(unsupported)?),
                        _ => return Err(unsupported()),
                    };
                    (Some((id, pass)), bytes)
                }
            }
        };
        let output = f
            .sig
            .output
            .as_ref()
            .and_then(|ty| self.output(ty, dep, owners))
            .ok_or_else(unsupported)?;
        let visitor = match (visitor, output) {
            (false, _) => None,
            (true, Output::Value(Payload::U32)) => Some(super::Visitor::Bool),
            (true, Output::Result(Payload::U32)) => Some(super::Visitor::Result),
            _ => return Err(unsupported()),
        };
        if owner.is_some() && output.owner().is_some() {
            return Err(unsupported());
        }
        Ok(Resolved {
            item: current,
            argument,
            signature: Signature {
                visitor,
                owner,
                bytes,
                output,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unknown_schema_before_decoding_items() {
        let error = Document::parse(br#"{"format_version":62,"index":null}"#, "fixture")
            .err()
            .unwrap();
        assert_eq!(error, "fixture: rustdoc schema 62, expected 61");
    }
}

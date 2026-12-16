//! rustdoc IDs are document-local. Resolve the public spelling first and
//! check the resulting item, even if a re-export crossed a private module.
use super::{Access, ByteInput, Output, Payload, Signature};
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
    params: Vec<IgnoredAny>,
    where_predicates: Vec<IgnoredAny>,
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
    Primitive { primitive: String },
    Reference { borrowed_ref: Reference },
    Slice { slice: Box<Type> },
    Array { array: Array },
    Named { resolved_path: NamedType },
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct NamedType {
    id: Id,
    args: Arguments,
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

impl Document {
    fn output(&self, ty: &Type) -> Option<Output> {
        if let Some(value) = ty.payload() {
            return Some(Output::Value(value));
        }
        let Type::Named { resolved_path } = ty else {
            return None;
        };
        let path = self.paths.get(&resolved_path.id)?;
        let params = &resolved_path.args.angle_bracketed;
        if path.kind != "enum"
            || path.path != ["core", "result", "Result"]
            || self.external_crates.get(&path.crate_id)?.name != "core"
            || !params.constraints.is_empty()
            || params.args.len() != 2
            || !params.args[1].r#type.primitive("u32")
        {
            return None;
        }
        Some(Output::Result(params.args[0].r#type.payload()?))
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

    pub fn signature(&self, path: &[String]) -> Result<Signature, String> {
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
            "expected a safe Rust fn(&[u8]), fn(&mut [u8]) or fn([u8; N]) returning u32 or [u8; N], optionally in Result<_, u32>"
                .to_string()
        };
        if f.header.is_unsafe
            || f.header.is_async
            || !matches!(&f.header.abi,Abi::Named(name) if name=="Rust")
            || f.sig.is_c_variadic
            || !f.generics.params.is_empty()
            || !f.generics.where_predicates.is_empty()
        {
            return Err(unsupported());
        }
        let [(_, arg)] = f.sig.inputs.as_slice() else {
            return Err(unsupported());
        };
        let input = arg.bytes().ok_or_else(unsupported)?;
        let output = f
            .sig
            .output
            .as_ref()
            .and_then(|ty| self.output(ty))
            .ok_or_else(unsupported)?;
        Ok(Signature { input, output })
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

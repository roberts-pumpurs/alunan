use super::{Binding, Item, Set, Space, Tree};
use crate::{explicit::sources::Sources, syntax::Declaration};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub enum Request {
    Definition(usize),
    Exports(Vec<String>),
}

pub struct Query {
    file: PathBuf,
    request: Request,
    reply: Option<Reply>,
}

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Reply {
    Definition(Option<Definition>),
    Exports(Set<String>),
}

#[derive(Serialize, PartialEq)]
struct Definition {
    path: PathBuf,
    start: usize,
    end: usize,
    sha256: String,
}

impl Query {
    pub fn new(file: &Path, request: Request) -> Result<Self, String> {
        if !file.is_absolute() || file.extension().is_none_or(|s| s != "alu") {
            return Err("expected an absolute .alu path".into());
        }
        let file = file
            .canonicalize()
            .map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(Self {
            file,
            request,
            reply: None,
        })
    }

    pub fn report(self) -> Result<String, String> {
        #[derive(Serialize)]
        struct Report {
            version: u8,
            #[serde(flatten)]
            reply: Reply,
        }
        let reply = self
            .reply
            .ok_or("file is outside the selected package roots")?;
        serde_json::to_string(&Report { version: 1, reply }).map_err(|e| e.to_string())
    }

    pub fn answer(
        &mut self,
        tree: &Tree,
        sources: &Sources,
        declarations: &[Declaration],
    ) -> Result<(), String> {
        for (id, m) in tree.modules.iter().enumerate() {
            if m.root != 0 || !m.from_disk || m.path != self.file {
                continue;
            }
            let reply = match &self.request {
                Request::Definition(byte) => {
                    let source = &sources.module_source(id).1.text;
                    if *byte >= source.len() {
                        return Err("byte is outside the selected file".into());
                    }
                    Reply::Definition(tree.definition(sources, declarations, id, *byte))
                }
                Request::Exports(path) => Reply::Exports(tree.public_names(id, path)?),
            };
            if self
                .reply
                .as_ref()
                .is_some_and(|previous| previous != &reply)
            {
                return Err("ambiguous editor query across package roots".into());
            }
            self.reply = Some(reply);
        }
        Ok(())
    }
}

impl Tree {
    fn public_names(&self, origin: usize, path: &[String]) -> Result<Set<String>, String> {
        let Some(Binding {
            item: Item::Module(id),
            ..
        }) = self.path(origin, None, path, Space::Type, &mut Set::new())?
        else {
            return Err("expected a package module".into());
        };
        Ok(self
            .spellings()
            .into_iter()
            .filter(|name| {
                [Space::Type, Space::Value].into_iter().any(|space| {
                    matches!(
                        self.lookup(id, None, name, space, &mut Set::new(), false),
                        Ok(Some(Binding { scope: None, .. }))
                    )
                })
            })
            .cloned()
            .collect())
    }

    fn definition(
        &self,
        sources: &Sources,
        declarations: &[Declaration],
        origin: usize,
        byte: usize,
    ) -> Option<Definition> {
        let (caller, symbol) = (origin..self.modules[origin].end)
            .filter(|&id| self.modules[id].path == self.modules[origin].path)
            .find_map(|id| self.reference(sources, id, byte).map(|name| (id, name)))?;
        if !declarations
            .iter()
            .any(|d| matches!(d, Declaration::Function(f) if f.header.name == symbol))
        {
            return None;
        }
        let name = super::declaration_name(symbol);
        let (id, module) = self.modules.iter().enumerate().find(|(id, m)| {
            let value = m.names.get(name).and_then(|b| b[Space::Value as usize].as_ref());
            *id != caller && matches!(value, Some(Binding { item: Item::Symbol(s), scope: None }) if s == symbol)
        })?;
        let source = &sources.module_source(id).1.text;
        let (start, end) = module.declarations.iter().find_map(|(&i, &space)| {
            let (start, end) = module.tokens[i];
            (space == Space::Value && &source[start..end] == name).then_some((start, end))
        })?;
        let disk = (0..=id)
            .rev()
            .find(|&i| self.modules[i].from_disk && self.modules[i].path == module.path)?;
        let text = &sources.module_source(disk).1.text;
        Some(Definition {
            path: module.path.clone(),
            start,
            end,
            sha256: Sha256::digest(text)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        })
    }

    fn reference<'a>(&self, sources: &'a Sources, id: usize, byte: usize) -> Option<&'a str> {
        let module = &self.modules[id];
        let (resolved, original) = sources.module_source(id);
        let (generated, source) = original
            .edits
            .iter()
            .find(|(_, span)| span.contains(&byte))?;
        let i = module.tokens.partition_point(|&(_, end)| end < source.end);
        let &(start, _) = module.tokens.get(i)?;
        (start <= byte && !module.declarations.contains_key(&i))
            .then(|| &resolved[generated.clone()])
    }
}

//! Collect modules before resolving paths. A binding names its original
//! declaration, including through aliases and dependency diamonds.
mod contracts;
pub use contracts::check_exports;

use crate::{
    adr_0068_packages::{Graph, Root},
    adr_0070_core_by_default as prelude,
    syntax::lexer,
};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Item {
    Module(usize),
    Symbol(String),
}
#[derive(Clone, Debug)]
struct Binding {
    item: Item,
    scope: Option<usize>,
}
struct Import {
    path: Vec<String>,
    alias: String,
    scope: Option<usize>,
}
#[derive(Default)]
struct Module {
    path: PathBuf,
    text: String,
    tokens: Vec<(usize, usize)>,
    skip: Map<usize, usize>,
    restricted: Map<usize, usize>,
    root: usize,
    parent: Option<usize>,
    end: usize,
    names: Map<String, Binding>,
    traits: Set<String>,
    members: Set<usize>,
    imports: Vec<Import>,
    deps: Map<String, usize>,
}
impl Module {
    fn at(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |&(a, b)| &self.text[a..b])
    }
    fn fail(&self, i: usize, msg: impl std::fmt::Display) -> String {
        let pos = self.tokens.get(i).map_or(self.text.len(), |t| t.0);
        format!(
            "{}:{}: {msg}",
            self.path.display(),
            self.text[..pos].matches('\n').count() + 1
        )
    }
    fn close(&self, i: usize, left: &str, right: &str) -> Result<usize> {
        let mut depth = 0;
        for j in i..self.tokens.len() {
            if self.at(j) == left {
                depth += 1;
            }
            if self.at(j) == right {
                depth -= 1;
                if depth == 0 {
                    return Ok(j);
                }
            }
        }
        Err(self.fail(i, format!("unclosed {left}")))
    }
    fn declare(&mut self, name: String, b: Binding) -> Result<()> {
        if self.names.insert(name.clone(), b).is_some() {
            return Err(self.fail(0, format!("duplicate declaration {name}")));
        }
        Ok(())
    }
    fn use_tree(
        &self,
        mut path: Vec<String>,
        i: &mut usize,
        scope: Option<usize>,
        out: &mut Vec<Import>,
    ) -> Result<()> {
        loop {
            if self.at(*i) == "{" {
                *i += 1;
                while self.at(*i) != "}" {
                    self.use_tree(path.clone(), i, scope, out)?;
                    if self.at(*i) == "," {
                        *i += 1;
                    } else if self.at(*i) != "}" {
                        return Err(self.fail(*i, "expected , or }"));
                    }
                }
                *i += 1;
                return Ok(());
            }
            let word = self.at(*i);
            if word.is_empty() || word == ";" {
                return Err(self.fail(*i, "expected import path"));
            }
            if word != "self" || path.is_empty() {
                path.push(word.into());
            }
            *i += 1;
            if self.at(*i) == ":" && self.at(*i + 1) == ":" {
                *i += 2;
                continue;
            }
            let alias = if self.at(*i) == "as" {
                *i += 2;
                self.at(*i - 1).into()
            } else {
                path.last().unwrap().clone()
            };
            out.push(Import { path, alias, scope });
            return Ok(());
        }
    }
}

#[derive(Default)]
struct Tree {
    modules: Vec<Module>,
    libraries: Map<PathBuf, usize>,
    stack: Set<PathBuf>,
    facilities: Set<String>,
}
pub struct Crate {
    pub exports: Set<String>,
    pub trusted: Option<usize>,
    pub files: Vec<ResolvedFile>,
}

pub struct ResolvedFile {
    pub visible_traits: Set<String>,
    pub restricted: Map<usize, usize>,
    pub root: usize,
    pub path: PathBuf,
    pub text: String,
    pub end: usize,
    pub original: Option<Original>,
}

use crate::data::Span;
pub struct Original {
    pub text: String,
    edits: Vec<(Span, Span)>,
}

impl Original {
    pub fn location(&self, span: Span) -> Span {
        let map = |offset, end| {
            let i = self
                .edits
                .partition_point(|(generated, _)| generated.start < offset);
            if i == 0 {
                return offset;
            }
            let (generated, source) = &self.edits[i - 1];
            if offset >= generated.end {
                source.end + (offset - generated.end)
            } else if end {
                source.end
            } else {
                source.start
            }
        };
        map(span.start, false)..map(span.end, true)
    }
}

impl Tree {
    fn library(&mut self, graph: &Graph, dir: &Path) -> Result<usize> {
        if let Some(i) = self.libraries.get(dir) {
            return Ok(*i);
        }
        let node = &graph.nodes[dir];
        let root = self.load(node.lib.as_ref().unwrap(), None)?;
        self.libraries.insert(dir.into(), root);
        self.dependencies(graph, dir, root)?;
        Ok(root)
    }
    fn dependencies(&mut self, graph: &Graph, dir: &Path, root: usize) -> Result<()> {
        for (alias, p) in &graph.nodes[dir].deps {
            let dep = self.library(graph, p)?;
            self.modules[root].deps.insert(alias.clone(), dep);
        }
        Ok(())
    }
    fn load(&mut self, path: &Path, parent: Option<(usize, &Path)>) -> Result<usize> {
        let real = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if !self.stack.insert(real.clone()) {
            return Err(format!("recursive inclusion of {}", path.display()));
        }
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = parent.map_or_else(|| path.parent().unwrap(), |(_, dir)| dir);
        let id = self.collect(path, text, parent.map(|p| p.0), dir)?;
        self.stack.remove(&real);
        Ok(id)
    }
    fn scope(&self, id: usize, m: &Module, i: &mut usize) -> Result<Option<usize>> {
        if m.at(*i) != "pub" {
            return Ok(Some(id));
        }
        *i += 1;
        if m.at(*i) != "(" {
            return Ok(None);
        }
        *i += 1;
        let scope = match m.at(*i) {
            "crate" => m.root,
            "super" => m.parent.ok_or_else(|| m.fail(*i, "super above root"))?,
            "in" if m.at(*i + 1) == "crate" => {
                *i += 1;
                let mut ancestor = m.root;
                while m.at(*i + 1) == ":" && m.at(*i + 2) == ":" {
                    *i += 3;
                    let Some(Binding {
                        item: Item::Module(child),
                        ..
                    }) = self.modules[ancestor].names.get(m.at(*i))
                    else {
                        return Err(m.fail(*i, "expected ancestor module"));
                    };
                    ancestor = *child;
                }
                if !self.inside(id, Some(ancestor)) {
                    return Err(m.fail(*i, "visibility must name an ancestor"));
                }
                ancestor
            }
            _ => return Err(m.fail(*i, "invalid visibility")),
        };
        *i += 1;
        if m.at(*i) != ")" {
            return Err(m.fail(*i, "expected )"));
        }
        *i += 1;
        Ok(Some(scope))
    }
    fn collect(
        &mut self,
        path: &Path,
        text: String,
        parent: Option<usize>,
        dir: &Path,
    ) -> Result<usize> {
        let id = self.modules.len();
        let root = parent.map_or(id, |i| self.modules[i].root);
        let mut errors = vec![];
        let mut constructors = Set::new();
        let tokens = lexer::lex(&text, &mut errors)
            .into_iter()
            .enumerate()
            .map(|(i, (a, token, b))| {
                if matches!(token, lexer::Token::Constructor(_)) {
                    constructors.insert(i + 1);
                }
                (a, b)
            })
            .collect();
        if let Some(e) = errors.first() {
            return Err(format!("{}: {}", path.display(), e.message));
        }
        let mut m = Module {
            path: path.into(),
            text,
            tokens,
            root,
            parent,
            ..Default::default()
        };
        self.modules.push(Module {
            parent,
            root,
            ..Default::default()
        });
        let mut i = 0;
        let mut fields = Vec::new();
        let mut record = false;
        while i < m.tokens.len() {
            let start = i;
            let name = m.at(i);
            if name.starts_with("zzAlu") {
                return Err(m.fail(i, "reserved compiler identifier"));
            }
            if name == "{" {
                fields.push(record || constructors.contains(&i));
                record = false;
                i += 1;
                continue;
            }
            if name == "}" {
                fields.pop().ok_or_else(|| m.fail(i, "unexpected }"))?;
                i += 1;
                continue;
            }
            if let Some(&in_fields) = fields.last() {
                if fields.len() == 1 && name == "pub" && m.at(i + 1) == "(" {
                    let scope = self.scope(id, &m, &mut i)?.unwrap();
                    // Keep pub for the grammar. The next token starts the field or method.
                    m.skip.insert(start + 1, i);
                    m.restricted.insert(i, scope);
                    continue;
                }
                // Member declarations and field labels do not resolve in the module.
                if (fields.len() == 1 && matches!(m.at(i - 1), "fn" | "const"))
                    || (in_fields && m.at(i + 1) == ":" && m.at(i + 2) != ":")
                {
                    m.members.insert(i);
                }
                i += 1;
                continue;
            }
            let scope = self.scope(id, &m, &mut i)?;
            let kind = m.at(i);
            let name = m.at(i + 1).to_owned();
            match kind {
                "mod" => {
                    let child_dir = dir.join(&name);
                    let child = self.modules.len();
                    m.declare(
                        name.clone(),
                        Binding {
                            item: Item::Module(child),
                            scope,
                        },
                    )?;
                    self.modules[id].names = m.names.clone();
                    match m.at(i + 2) {
                        ";" => {
                            let a = dir.join(format!("{name}.alu"));
                            let b = child_dir.join("mod.alu");
                            if a.is_file() == b.is_file() {
                                return Err(m.fail(
                                    i,
                                    format!(
                                        "expected exactly one of {} and {}",
                                        a.display(),
                                        b.display()
                                    ),
                                ));
                            }
                            self.load(if a.is_file() { &a } else { &b }, Some((id, &child_dir)))?;
                            i += 3;
                        }
                        "{" => {
                            let end = m.close(i + 2, "{", "}")?;
                            let offset = m.tokens[i + 2].1;
                            let prefix = &m.text[..offset];
                            let mut body = "\n".repeat(prefix.matches('\n').count());
                            body.push_str(&" ".repeat(prefix.rsplit('\n').next().unwrap().len()));
                            body.push_str(&m.text[offset..m.tokens[end].0]);
                            self.collect(path, body, Some(id), &child_dir)?;
                            i = end + 1;
                        }
                        _ => return Err(m.fail(i, "expected ; or inline module")),
                    }
                    m.skip.insert(start, i);
                }
                "use" => {
                    i += 1;
                    let mut imports = vec![];
                    m.use_tree(vec![], &mut i, scope, &mut imports)?;
                    if m.at(i) != ";" {
                        return Err(m.fail(i, "expected ; after use"));
                    }
                    m.imports.extend(imports);
                    i += 1;
                    m.skip.insert(start, i);
                }
                "import" => return Err(m.fail(i, "use mod and use in a package")),
                "fn" if matches!(name.as_str(), "(" | "<") => {
                    i += 1;
                }
                "fn" | "trait" | "struct" | "enum" | "effect" | "effects" | "handler" | "type" => {
                    if name.is_empty()
                        || name.starts_with("zzAlu")
                        || matches!(name.as_str(), "std" | "core" | "alloc")
                    {
                        return Err(m.fail(i, "missing or reserved declaration name"));
                    }
                    let symbol = if id == 0 && name == "main" && kind == "fn" {
                        name.clone()
                    } else {
                        format!("zzAlu{id}_{name}")
                    };
                    record = kind == "struct";
                    if kind == "trait" {
                        m.traits.insert(name.clone());
                    }
                    m.declare(
                        name,
                        Binding {
                            item: Item::Symbol(symbol),
                            scope,
                        },
                    )?;
                    if start < i {
                        m.skip.insert(start, i);
                    }
                    i += 2;
                }
                _ => {
                    i += 1;
                }
            }
        }
        m.end = self.modules.len();
        self.modules[id] = m;
        Ok(id)
    }
    fn inside(&self, mut id: usize, scope: Option<usize>) -> bool {
        let Some(scope) = scope else { return true };
        while id != scope {
            let Some(p) = self.modules[id].parent else {
                return false;
            };
            id = p;
        }
        true
    }
    fn path(
        &self,
        origin: usize,
        path: &[String],
        active: &mut Set<(usize, String)>,
    ) -> Result<Binding> {
        let mut b = Binding {
            item: Item::Module(origin),
            scope: None,
        };
        let mut index = 0;
        while index < path.len() {
            let Item::Module(id) = b.item else {
                return Err(format!("expected module before {}", path[index]));
            };
            let part = &path[index];
            let m = &self.modules[id];
            b = match part.as_str() {
                "crate" if index == 0 => Binding {
                    item: Item::Module(m.root),
                    scope: None,
                },
                "self" if index == 0 => b,
                "super" if path[..index].iter().all(|p| p == "super") => Binding {
                    item: Item::Module(m.parent.ok_or("super above root")?),
                    scope: None,
                },
                "super" => return Err("super must start a path".into()),
                "core" | "alloc" | "std" if index == 0 && path.len() > 1 => {
                    return Ok(Binding {
                        item: Item::Symbol(prelude::resolve(&path.join("::"))?),
                        scope: None,
                    });
                }
                _ => self.lookup(id, part, active, index == 0)?,
            };
            if !self.inside(origin, b.scope) {
                return Err(format!("private item {part} in {}", m.path.display()));
            }
            index += 1;
        }
        Ok(b)
    }
    fn lookup(
        &self,
        id: usize,
        name: &str,
        active: &mut Set<(usize, String)>,
        first: bool,
    ) -> Result<Binding> {
        let m = &self.modules[id];
        if let Some(b) = m.names.get(name) {
            return Ok(b.clone());
        }
        let key = (id, name.to_owned());
        if !active.insert(key.clone()) {
            return Err(format!("cyclic import {name}"));
        }
        let result = (|| {
            if let Some(u) = m.imports.iter().find(|u| u.alias == name) {
                let b = self.path(id, &u.path, active)?;
                if b.scope.is_some() && u.scope.is_none_or(|s| !self.inside(s, b.scope)) {
                    return Err(format!("cannot widen visibility of {name}"));
                }
                return Ok(Binding {
                    item: b.item,
                    scope: u.scope,
                });
            }
            let mut candidates = Map::new();
            for u in m.imports.iter().filter(|u| u.alias == "*") {
                let mut path = u.path.clone();
                *path.last_mut().unwrap() = name.into();
                if let Ok(b) = self.path(id, &path, active)
                    && (b.scope.is_none() || u.scope.is_some_and(|s| self.inside(s, b.scope)))
                {
                    // Two globs may expose the same item. Keep the wider path.
                    let (scope, _) = candidates
                        .entry(b.item)
                        .or_insert_with(|| (u.scope, path.join("::")));
                    if scope.is_some_and(|s| self.inside(s, u.scope)) {
                        *scope = u.scope;
                    }
                }
            }
            if candidates.len() > 1 {
                return Err(format!(
                    "ambiguous {name}: {:?}",
                    candidates.values().map(|p| &p.1).collect::<Vec<_>>()
                ));
            }
            if let Some((item, (scope, _))) = candidates.into_iter().next() {
                return Ok(Binding { item, scope });
            }
            if first && let Some(dep) = self.modules[m.root].deps.get(name) {
                return Ok(Binding {
                    item: Item::Module(*dep),
                    scope: Some(m.root),
                });
            }
            Err(format!("unresolved name {name}"))
        })();
        active.remove(&key);
        result
    }
    // A public path can cross a private module through a re-export.
    // Ask the normal lookup for each spelling so shadowed and ambiguous
    // globs do not become paths that no caller could actually write.
    fn paths(&self, files: &mut [ResolvedFile]) -> Set<String> {
        let mut spellings = Set::new();
        let mut traits = Set::new();
        for m in &self.modules {
            spellings.extend(m.names.keys());
            spellings.extend(m.imports.iter().map(|u| &u.alias).filter(|s| *s != "*"));
            for name in &m.traits {
                if let Item::Symbol(symbol) = &m.names[name].item {
                    traits.insert(symbol.clone());
                }
            }
        }
        let edges = self
            .modules
            .iter()
            .enumerate()
            .map(|(id, m)| {
                let mut bindings = m.names.values().cloned().collect::<Vec<_>>();
                if m.imports.iter().any(|u| u.alias == "*") {
                    for name in &spellings {
                        if !m.names.contains_key(*name)
                            && let Ok(b) = self.lookup(id, name, &mut Set::new(), false)
                        {
                            bindings.push(b);
                        }
                    }
                } else {
                    for u in &m.imports {
                        // resolve has already checked each explicit import.
                        bindings.push(self.lookup(id, &u.alias, &mut Set::new(), false).unwrap());
                    }
                }
                bindings
            })
            .collect::<Vec<_>>();
        let mut exports = Set::new();
        for (root, m) in self.modules.iter().enumerate() {
            if m.parent.is_none() {
                self.walk(&edges, None, vec![root], |s| {
                    exports.insert(s.to_owned());
                });
            }
        }
        if !traits.is_empty() {
            for (id, file) in files.iter_mut().enumerate() {
                let mut roots = vec![file.root];
                roots.extend(self.modules[file.root].deps.values().copied());
                self.walk(&edges, Some(id), roots, |s| {
                    if traits.contains(s) {
                        file.visible_traits.insert(s.to_owned());
                    }
                });
            }
        }
        exports
    }

    fn walk(
        &self,
        edges: &[Vec<Binding>],
        caller: Option<usize>,
        mut pending: Vec<usize>,
        mut visit: impl FnMut(&str),
    ) {
        let mut seen = Set::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            for b in &edges[id] {
                if b.scope.is_some() && !caller.is_some_and(|i| self.inside(i, b.scope)) {
                    continue;
                }
                match &b.item {
                    Item::Symbol(name) => visit(name),
                    Item::Module(child) => pending.push(*child),
                }
            }
        }
    }

    fn resolve(&mut self, id: usize) -> Result<ResolvedFile> {
        let mut edits = Vec::new();
        let mut restricted = Map::new();
        let m = &self.modules[id];
        let mut aliases = Set::new();
        for u in &m.imports {
            if u.alias == "*" {
                let base = &u.path[..u.path.len() - 1];
                if !prelude::module(&base.join("::"))
                    && !matches!(self.path(id, base, &mut Set::new())?.item, Item::Module(_))
                {
                    return Err(m.fail(0, "glob requires a module"));
                }
            } else {
                if !aliases.insert(&u.alias) || m.names.contains_key(&u.alias) {
                    return Err(m.fail(0, format!("conflicting import {}", u.alias)));
                }
                self.lookup(id, &u.alias, &mut Set::new(), true)
                    .map_err(|e| m.fail(0, e))?;
            }
        }
        let mut text = String::new();
        let mut start = 0;
        let mut i = 0;
        while i < m.tokens.len() {
            let (a, b) = m.tokens[i];
            if let Some(&scope) = m.restricted.get(&i) {
                restricted.insert(text.len() + (a - start), scope);
            }
            if let Some(&next) = m.skip.get(&i) {
                text.push_str(&m.text[start..a]);
                start = m.tokens[next - 1].1;
                text.extend(
                    m.text[a..start]
                        .bytes()
                        .map(|b| if b == b'\n' { '\n' } else { ' ' }),
                );
                i = next;
                continue;
            }
            let word = m.at(i);
            if !word.as_bytes()[0].is_ascii_alphabetic() && !word.starts_with('_')
                || m.members.contains(&i)
                || i > 0 && m.at(i - 1) == "."
            {
                i += 1;
                continue;
            }
            let mut path = vec![word.to_owned()];
            let mut last = i;
            while m.at(last + 1) == ":" && m.at(last + 2) == ":" {
                last += 3;
                if m.at(last).is_empty() {
                    return Err(m.fail(i, "missing path component"));
                }
                path.push(m.at(last).into());
            }
            let item = match self.path(id, &path, &mut Set::new()) {
                Ok(b) => b.item,
                Err(e) if last == i && e.starts_with("unresolved name") => {
                    if prelude::optional(word) {
                        return Err(m.fail(
                            i,
                            format!(
                                "{word} requires an explicit use of {}",
                                prelude::origin(word)
                            ),
                        ));
                    }
                    i += 1;
                    continue;
                }
                Err(e) => return Err(m.fail(i, e)),
            };
            if let Item::Symbol(s) = item {
                if s.starts_with("zzAluHost")
                    || s.starts_with("zzAluLib_")
                    || matches!(
                        s.as_str(),
                        "OpenError"
                            | "CloseError"
                            | "SyncError"
                            | "FsSync"
                            | "PathPolicy"
                            | "ReadDir"
                            | "AppendDir"
                    )
                {
                    self.facilities.insert(s.clone());
                }
                text.push_str(&m.text[start..a]);
                start = m.tokens[last].1;
                if m.text[a..start] != s {
                    edits.push((text.len()..text.len() + s.len(), a..start));
                }
                text.push_str(&s);
            } else if last > i {
                return Err(m.fail(i, "expected a declaration, found a module"));
            }
            i = last + 1;
            let _ = b;
        }
        text.push_str(&m.text[start..]);
        let m = &mut self.modules[id];
        Ok(ResolvedFile {
            visible_traits: Set::new(),
            restricted,
            root: m.root,
            path: m.path.clone(),
            text,
            end: m.end,
            original: Some(Original {
                text: std::mem::take(&mut m.text),
                edits,
            }),
        })
    }
}

pub fn load(root: &Root, graph: Option<&Graph>) -> Result<Crate> {
    let mut tree = Tree::default();
    tree.load(&root.file, None)?;
    if let Some(g) = graph {
        let node = &g.nodes[&root.package];
        if root.binary.is_some() && node.lib.is_some() {
            let lib = tree.library(g, &root.package)?;
            tree.modules[0]
                .deps
                .insert(crate::adr_0068_packages::ident(&node.name)?, lib);
        }
        tree.dependencies(g, &root.package, 0)?;
    }
    let mut files = vec![];
    let mut available = prelude::SOURCES.iter().collect::<Vec<_>>();
    while files.len() < tree.modules.len() {
        let id = files.len();
        let file = tree.resolve(id).map_err(|mut error| {
            if graph.is_none()
                && let Some(hint) = crate::adr_0068_packages::package_hint(&root.file)
            {
                error.push('\n');
                error.push_str(&hint);
            }
            error
        })?;
        files.push(file);
        while let Some(index) = available.iter().position(|src| {
            src.exports
                .iter()
                .any(|name| tree.facilities.contains(&src.symbol(name)))
        }) {
            let src = available.remove(index);
            let path = Path::new(src.path);
            let i = tree.collect(path, src.text.to_owned(), None, path.parent().unwrap())?;
            for &name in src.exports {
                let binding = tree.modules[i]
                    .names
                    .get_mut(name)
                    .ok_or_else(|| format!("{} missing {name}", src.path))?;
                if binding.scope.is_some() {
                    return Err(format!("{} has private export {name}", src.path));
                }
                binding.item = Item::Symbol(src.symbol(name));
            }
        }
    }
    let exports = tree.paths(&mut files);
    let trusted = (!tree.facilities.is_empty()).then_some(files.len());
    if trusted.is_some() {
        files.push(ResolvedFile {
            visible_traits: Set::new(),
            restricted: Map::new(),
            root: files.len(),
            path: "std".into(),
            text: prelude::declarations(&tree.facilities)?,
            end: files.len() + 1,
            original: None,
        });
    }
    Ok(Crate {
        files,
        trusted,
        exports,
    })
}

pub fn uses_modules(path: &Path) -> Result<bool> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut tokens = lexer::lex(&text, &mut vec![]);
    let globs = prelude::flat_imports(&mut tokens);
    if !globs.is_empty() {
        let words = tokens
            .iter()
            .map(|(a, _, b)| &text[*a..*b])
            .collect::<Vec<_>>();
        if globs.contains("std::io") && words.windows(3).any(|p| p == ["Stdout", ".", "write"]) {
            return Ok(true);
        }
        // Keep local declarations ahead of globs, just as in the
        // full resolver. A method such as file.append is not a free call.
        for source in prelude::SOURCES.iter().filter(|s| globs.contains(s.module)) {
            for &name in source.exports {
                if words.windows(2).any(|p| p == ["fn", name]) {
                    continue;
                }
                if words
                    .windows(3)
                    .any(|p| p[0] != "." && p[1] == name && p[2] == "(")
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(tokens.windows(2).any(|p| {
        let first = &text[p[0].0..p[0].2];
        let second = &text[p[1].0..p[1].2];
        matches!(first, "mod" | "use") && second.starts_with(|c: char| c.is_ascii_alphabetic())
            || first == ":" && second == ":"
    }))
}

pub fn readable(message: &str) -> String {
    let mut out = String::new();
    let mut rest = message;
    while let Some((before, after)) = rest.split_once("zzAlu") {
        out.push_str(before);
        rest = if after.starts_with("Lib_")
            && let Some(word) = prelude::SOURCES
                .iter()
                .filter_map(|src| after.strip_prefix(&src.prefix()))
                .min_by_key(|word| word.len())
        {
            word
        } else if let Some(word) = after.strip_prefix("Host") {
            if ["Parallel", "WithLine", "WithConnection", "Serve"]
                .iter()
                .any(|name| word.starts_with(name))
            {
                out.push(word.as_bytes()[0].to_ascii_lowercase() as char);
                &word[1..]
            } else {
                word
            }
        } else if let Some((number, word)) = after.split_once('_')
            && number.parse::<usize>().is_ok()
        {
            word
        } else {
            out.push_str("zzAlu");
            after
        };
    }
    out.push_str(rest);
    out
}

//! Collect modules before resolving paths. A binding names its original
//! declaration, including through aliases and dependency diamonds.
mod contracts;
mod lookup;
pub use contracts::check_exports;

use crate::{
    adr_0068_packages::{Graph, Root, Source},
    adr_0070_core_by_default as prelude, adr_0092_binding_generation as rust,
    diagnostic::{Failure, SourceDiagnostic, SourceLabel},
    syntax::{lexer, names::Space},
};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Failure>;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Item {
    Toolchain(String),
    Module(usize),
    Symbol(String),
}
#[derive(Clone, Debug)]
struct Binding {
    item: Item,
    scope: Option<usize>,
}
#[derive(Default)]
struct Block {
    parent: Option<usize>,
    imports: Vec<Import>,
}
struct Import {
    site: usize,
    rust_argument: Option<rust::Specialization>,
    path: Vec<String>,
    alias: String,
    scope: Option<usize>,
}
#[derive(Default)]
struct Module {
    from_disk: bool,
    path: PathBuf,
    text: String,
    tokens: Vec<(usize, usize)>,
    skip: Map<usize, usize>,
    permissions: Map<usize, String>,
    restricted: Map<usize, usize>,
    root: usize,
    parent: Option<usize>,
    end: usize,
    names: Map<String, [Option<Binding>; 2]>,
    declarations: Map<usize, Space>,
    blocks: Map<usize, Block>,
    traits: Set<String>,
    imports: Vec<Import>,
    deps: Map<String, usize>,
}
impl Module {
    fn at(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |&(a, b)| &self.text[a..b])
    }
    fn site(&self, i: usize, msg: &str) -> String {
        let pos = self.tokens.get(i).map_or(self.text.len(), |t| t.0);
        format!(
            "{}:{}: {msg}",
            self.path.display(),
            self.text[..pos].matches('\n').count() + 1
        )
    }
    fn fail(&self, i: usize, msg: impl Into<String>) -> Failure {
        self.fail_at(i, i, msg.into())
    }
    fn fail_at(&self, line_site: usize, token: usize, message: String) -> Failure {
        let (start, end) = self
            .tokens
            .get(token)
            .copied()
            .unwrap_or((self.text.len(), self.text.len()));
        Failure::Source {
            text: self.site(line_site, &message),
            diagnostics: vec![SourceDiagnostic {
                primary: SourceLabel {
                    path: self.path.display().to_string(),
                    span: start..end,
                    message: readable(&message),
                },
                related: vec![],
            }],
        }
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
    fn declare(&mut self, site: usize, name: String, space: Space, b: Binding) -> Result<()> {
        if self.names.entry(name.clone()).or_default()[space as usize]
            .replace(b)
            .is_some()
        {
            return Err(self.fail_at(0, site, format!("duplicate declaration {name}")));
        }
        Ok(())
    }
    fn rust_argument(&self, i: &mut usize) -> Result<rust::Specialization> {
        use crate::ownership::Access;
        use rust::Specialization;
        let start = *i;
        let end = self.close(start, "<", ">")?;
        let parts = (start + 1..end).map(|p| self.at(p)).collect::<Vec<_>>();
        let arg = match parts.as_slice() {
            ["Bytes"] => Specialization::Slice(Access::Shared),
            ["&", "mut", "[", "u8", "]"] => Specialization::Slice(Access::Exclusive),
            [n] if n.bytes().all(|b| b.is_ascii_digit()) => Specialization::Length(
                n.parse()
                    .map_err(|_| self.fail(start, "Rust array length is too large"))?,
            ),
            _ => {
                return Err(self.fail(
                    start,
                    "expected Bytes, &mut [u8] or a decimal Rust array length",
                ));
            }
        };
        *i = end + 1;
        Ok(arg)
    }

    fn use_tree<const RUST: bool>(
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
                    self.use_tree::<RUST>(path.clone(), i, scope, out)?;
                    if self.at(*i) == "," {
                        *i += 1;
                    } else if self.at(*i) != "}" {
                        return Err(self.fail(*i, "expected , or }"));
                    }
                }
                *i += 1;
                return Ok(());
            }
            let site = *i;
            let word = self.at(*i);
            if word.is_empty() || word == ";" {
                return Err(self.fail(*i, "expected import path"));
            }
            if word != "self" || path.is_empty() {
                path.push(word.into());
            }
            *i += 1;
            let mut rust_argument = None;
            if self.at(*i) == ":" && self.at(*i + 1) == ":" {
                *i += 2;
                if RUST && self.at(*i) == "<" {
                    rust_argument = Some(self.rust_argument(i)?);
                } else {
                    continue;
                }
            }
            let alias = if self.at(*i) == "as" {
                *i += 2;
                self.at(*i - 1).into()
            } else {
                path.last().unwrap().clone()
            };
            out.push(Import {
                site,
                path,
                alias,
                scope,
                rust_argument,
            });
            return Ok(());
        }
    }
}

#[derive(Default)]
struct Tree {
    binary: bool,
    modules: Vec<Module>,
    libraries: Map<PathBuf, usize>,
    rust: rust::Bindings,
    rust_aliases: Map<usize, Map<String, usize>>,
    stack: Set<PathBuf>,
    facilities: Set<String>,
}
pub struct Crate {
    pub bridge: Option<crate::adr_0091_cargo_integration::Bridge>,
    pub rust: rust::Bindings,
    pub exports: Set<String>,
    pub trusted: Set<usize>,
    pub package_modules: usize,
    pub facilities: Set<String>,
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
    pub from_disk: bool,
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

fn padding(source: &str) -> impl Iterator<Item = char> {
    source.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' })
}

impl Tree {
    fn rust_dependency(&self, m: &Module, position: usize) -> Result<usize> {
        let Some(aliases) = self.rust_aliases.get(&m.root) else {
            return Err(m.fail(position, "Rust imports require a package. Run alunan check in the directory containing alunan.toml without a file argument"));
        };
        let alias = m.at(position);
        aliases.get(alias).copied().ok_or_else(|| {
            m.fail(
                position,
                format!("declare rust.dependencies.{alias} in this package's alunan.toml"),
            )
        })
    }

    fn package_root(&mut self, graph: &Graph, dir: &Path, path: &Path) -> Result<usize> {
        let owner = crate::adr_0068_packages::relative(&graph.root, dir);
        self.rust_aliases.insert(
            self.modules.len(),
            self.rust
                .dependencies
                .iter()
                .enumerate()
                .filter(|(_, dep)| dep.owner == owner)
                .map(|(index, dep)| (dep.alias.clone(), index))
                .collect(),
        );
        self.load(path, None, &graph.nodes[dir].source)
    }

    fn library(&mut self, graph: &Graph, dir: &Path) -> Result<usize> {
        if let Some(i) = self.libraries.get(dir) {
            return Ok(*i);
        }
        let node = &graph.nodes[dir];
        let root = self.package_root(graph, dir, node.lib.as_ref().unwrap())?;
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
    fn load(
        &mut self,
        path: &Path,
        parent: Option<(usize, &Path)>,
        source: &Source,
    ) -> Result<usize> {
        let real = match source {
            Source::Editable => path
                .canonicalize()
                .map_err(|e| format!("{}: {e}", path.display()))?,
            Source::Vendored { .. } => path.to_owned(),
        };
        if !self.stack.insert(real.clone()) {
            return Err(format!("recursive inclusion of {}", path.display()).into());
        }
        let text = source.read(path)?;
        let dir = parent.map_or_else(|| path.parent().unwrap(), |(_, dir)| dir);
        let id = self.collect(path, text, parent.map(|p| p.0), dir, source)?;
        self.modules[id].from_disk = true;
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
                    }) = self.modules[ancestor]
                        .names
                        .get(m.at(*i))
                        .and_then(|b| b[Space::Type as usize].as_ref())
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
        source: &Source,
    ) -> Result<usize> {
        let id = self.modules.len();
        let root = parent.map_or(id, |i| self.modules[i].root);
        let mut errors = vec![];
        let tokens = lexer::lex(&text, &mut errors)
            .into_iter()
            .map(|(a, _, b)| (a, b))
            .collect();
        if let Some(e) = errors.into_iter().next() {
            return Err(e.for_source(&path.to_string_lossy(), &text));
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
        let mut braces = Vec::new();
        while i < m.tokens.len() {
            let start = i;
            let name = m.at(i);
            if matches!(name, "Foreign" | "Alloc" | "Free")
                && m.at(i + 1) == "<"
                && m.at(i + 2) == "rust"
                && m.at(i + 3) == ":"
                && m.at(i + 4) == ":"
                && m.at(i + 6) == ">"
            {
                let symbol = match (name, m.at(i + 5)) {
                    ("Foreign", _) => format!("zzAluForeign{}", self.rust_dependency(&m, i + 5)?),
                    ("Alloc", "system") => "zzAluRustAlloc".into(),
                    ("Free", "system") => "zzAluRustFree".into(),
                    _ => return Err(m.fail(i, "expected rust::system as the Rust allocator")),
                };
                m.permissions.insert(i, symbol);
                i += 7;
                continue;
            }
            if name == "use"
                && matches!(m.at(i + 1), "foreign" | "reviewed")
                && m.at(i + 2) == "rust"
                && !braces.is_empty()
            {
                return Err(m.fail(i, "place the Rust import at module scope"));
            }
            if name.starts_with("zzAlu") {
                return Err(m.fail(i, "reserved compiler identifier"));
            }
            if name == "{" {
                braces.push(i);
                i += 1;
                continue;
            }
            if name == "}" {
                braces.pop().ok_or_else(|| m.fail(i, "unexpected }"))?;
                i += 1;
                continue;
            }
            if let Some(&open) = braces.last() {
                if name == "use" && matches!(m.at(i - 1), "{" | ";" | "}") {
                    i += 1;
                    let mut imports = vec![];
                    m.use_tree::<false>(vec![], &mut i, Some(id), &mut imports)?;
                    if m.at(i) != ";" {
                        return Err(m.fail(i, "expected ; after use"));
                    }
                    m.blocks.entry(open).or_default().imports.extend(imports);
                    i += 1;
                    m.skip.insert(start, i);
                    continue;
                }
                if braces.len() == 1 && name == "pub" && m.at(i + 1) == "(" {
                    let scope = self.scope(id, &m, &mut i)?.unwrap();
                    // Keep pub for the grammar. The next token starts the field or method.
                    m.skip.insert(start + 1, i);
                    m.restricted.insert(i, scope);
                    continue;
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
                        i + 1,
                        name.clone(),
                        Space::Type,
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
                            let flat = source.is_file(&a);
                            if flat == source.is_file(&b) {
                                return Err(m.fail(
                                    i,
                                    format!(
                                        "expected exactly one of {} and {}",
                                        a.display(),
                                        b.display()
                                    ),
                                ));
                            }
                            self.load(if flat { &a } else { &b }, Some((id, &child_dir)), source)?;
                            i += 3;
                        }
                        "{" => {
                            let end = m.close(i + 2, "{", "}")?;
                            let offset = m.tokens[i + 2].1;
                            let mut body: String = padding(&m.text[..offset]).collect();
                            body.push_str(&m.text[offset..m.tokens[end].0]);
                            self.collect(path, body, Some(id), &child_dir, source)?;
                            i = end + 1;
                        }
                        _ => return Err(m.fail(i, "expected ; or inline module")),
                    }
                    m.skip.insert(start, i);
                }
                "use" if matches!(m.at(i + 1), "foreign" | "reviewed") && m.at(i + 2) == "rust" => {
                    let site = i;
                    let reviewed = m.at(i + 1) == "reviewed";
                    if m.at(i + 3) != ":" || m.at(i + 4) != ":" {
                        return Err(m.fail(i, "expected rust::dependency::item"));
                    }
                    let dependency = self.rust_dependency(&m, i + 5)?;
                    if m.at(i + 6) != ":" || m.at(i + 7) != ":" {
                        return Err(m.fail(i, "expected an item after the Rust dependency"));
                    }
                    i += 8;
                    let mut imports = vec![];
                    m.use_tree::<true>(vec![], &mut i, scope, &mut imports)?;
                    if m.at(i) != ";" || imports.is_empty() {
                        return Err(m.fail(i, "expected a named Rust import followed by ;"));
                    }
                    for import in imports {
                        if !rust::identifier(&import.alias)
                            || import.alias.starts_with("zzAlu")
                            || !import.path.iter().all(|s| rust::identifier(s))
                        {
                            return Err(
                                m.fail(site, "expected a public Rust item path and a named alias")
                            );
                        }
                        let symbol = format!("zzAluRustCall{}", self.rust.calls.len());
                        self.rust.calls.push(rust::Import {
                            argument: import.rust_argument,
                            mode: if reviewed {
                                rust::Mode::Reviewed
                            } else {
                                rust::Mode::Foreign
                            },
                            dependency,
                            native: None,
                            path: import.path,
                            site: m.site(site, "Rust import"),
                        });
                        m.declare(
                            import.site,
                            import.alias,
                            Space::Value,
                            Binding {
                                item: Item::Symbol(symbol),
                                scope,
                            },
                        )?;
                    }
                    i += 1;
                    m.skip.insert(start, i);
                }
                "use" => {
                    i += 1;
                    let mut imports = vec![];
                    m.use_tree::<false>(vec![], &mut i, scope, &mut imports)?;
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
                    let space = if matches!(kind, "fn" | "handler") {
                        Space::Value
                    } else {
                        Space::Type
                    };
                    let symbol = if self.binary && id == 0 && name == "main" && kind == "fn" {
                        name.clone()
                    } else {
                        format!("zzAlu{}_{name}", 2 * id + space as usize)
                    };
                    if kind == "trait" {
                        m.traits.insert(name.clone());
                    }
                    m.declarations.insert(i + 1, space);
                    m.declare(
                        i + 1,
                        name,
                        space,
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
                if let Some(Binding {
                    item: Item::Symbol(symbol),
                    ..
                }) = &m.names[name][Space::Type as usize]
                {
                    traits.insert(symbol.clone());
                }
            }
        }
        let edges = self
            .modules
            .iter()
            .enumerate()
            .map(|(id, m)| {
                let mut bindings = m
                    .names
                    .values()
                    .flatten()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>();
                let names = if m.imports.iter().any(|u| u.alias == "*") {
                    spellings.clone()
                } else {
                    m.imports.iter().map(|u| &u.alias).collect()
                };
                for name in names {
                    for space in [Space::Type, Space::Value] {
                        if !m
                            .names
                            .get(name)
                            .is_some_and(|b| b[space as usize].is_some())
                            && let Ok(Some(b)) =
                                self.lookup(id, None, name, space, &mut Set::new(), false)
                        {
                            bindings.push(b);
                        }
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
                    Item::Toolchain(_) => {}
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
        self.validate_imports(id, None)?;
        let positions = m.positions()?;
        // A parent can declare an import after the child that uses it.
        // Link only scopes that contain imports.
        let m = &mut self.modules[id];
        let mut stack = Vec::<(usize, usize)>::new();
        for (&open, block) in &mut m.blocks {
            let start = m.tokens[open].0;
            let Some(&end) = positions.blocks.get(&start) else {
                return Err(m.fail(open, "use requires a statement block"));
            };
            while stack.last().is_some_and(|&(_, end)| end <= start) {
                stack.pop();
            }
            block.parent = stack.last().map(|&(i, _)| i);
            stack.push((open, end));
        }
        let m = &self.modules[id];
        for &open in m.blocks.keys() {
            self.validate_imports(id, Some(open))?;
        }
        let mut block = None;
        let mut text = String::new();
        let mut start = 0;
        let mut i = 0;
        while i < m.tokens.len() {
            let (a, _) = m.tokens[i];
            if let Some(&scope) = m.restricted.get(&i) {
                restricted.insert(text.len() + (a - start), scope);
            }
            if let Some(symbol) = m.permissions.get(&i) {
                text.push_str(&m.text[start..a]);
                start = m.tokens[i + 6].1;
                edits.push((text.len()..text.len() + symbol.len(), a..start));
                text.push_str(symbol);
                i += 7;
                continue;
            }
            if let Some(&next) = m.skip.get(&i) {
                text.push_str(&m.text[start..a]);
                start = m.tokens[next - 1].1;
                text.extend(padding(&m.text[a..start]));
                i = next;
                continue;
            }
            let word = m.at(i);
            if m.blocks.contains_key(&i) {
                block = Some(i);
            }
            while let Some(open) = block {
                if a < positions.blocks[&m.tokens[open].0] {
                    break;
                }
                block = m.blocks[&open].parent;
            }
            if !word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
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
            let pos = m.tokens[last].0;
            let declaration = m.declarations.get(&i);
            let Some(mut space) = declaration
                .or_else(|| positions.references.get(&pos))
                .copied()
            else {
                if last > i {
                    return Err(m.fail(i, "a path cannot declare a local name"));
                }
                i += 1;
                continue;
            };
            if declaration.is_none() {
                if last == i && positions.local(word, space, pos) {
                    i += 1;
                    continue;
                }
                if positions.receivers.contains(&pos) {
                    space = Space::Type;
                    if last == i && positions.local(word, space, pos) {
                        i += 1;
                        continue;
                    }
                }
            }
            let item = match self.path(id, block, &path, space, &mut Set::new()) {
                Ok(Some(b)) => b.item,
                Ok(None) if last == i => {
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
                Ok(None) => {
                    return Err(m.fail_at(
                        i,
                        last,
                        format!("unresolved name {}", path.last().unwrap()),
                    ));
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
                from_disk: m.from_disk,
                text: std::mem::take(&mut m.text),
                edits,
            }),
        })
    }
}

/// Follow mod declarations within one crate, without loading its dependencies.
pub(crate) fn module_sources(
    graph: &Graph,
    root: &Root,
) -> Result<impl Iterator<Item = (PathBuf, String)>> {
    let node = &graph.nodes[&root.package];
    let mut tree = Tree::default();
    // Collecting imports needs only the local names, before Cargo resolution.
    let aliases = node.rust.dependencies.keys().cloned().zip(0..).collect();
    tree.rust_aliases.insert(0, aliases);
    tree.load(&root.file, None, &node.source)?;
    Ok(tree
        .modules
        .into_iter()
        .filter(|m| m.from_disk)
        .map(|m| (m.path, m.text)))
}

pub fn load(
    root: &Root,
    graph: Option<&Graph>,
    selection: Option<&crate::adr_0091_cargo_integration::Selection>,
) -> Result<Crate> {
    let mut tree = Tree {
        binary: root.binary.is_some(),
        ..Tree::default()
    };
    if let Some(g) = graph {
        if let Some(selection) = selection {
            tree.rust = selection.bindings(&g.root)?;
        }
        tree.package_root(g, &root.package, &root.file)?;
        let node = &g.nodes[&root.package];
        if root.binary.is_some() && node.lib.is_some() {
            let lib = tree.library(g, &root.package)?;
            tree.modules[0]
                .deps
                .insert(crate::adr_0068_packages::ident(&node.name)?, lib);
        }
        tree.dependencies(g, &root.package, 0)?;
    } else {
        tree.load(&root.file, None, &Source::Editable)?;
    }
    // All application and dependency modules precede bundled library files.
    let package_modules = tree.modules.len();
    let bridge = if tree.rust.calls.is_empty() {
        None
    } else {
        let bridge = crate::adr_0091_cargo_integration::Bridge::check(
            graph.ok_or_else(|| "Rust imports need a package".to_owned())?,
            root,
            selection.ok_or_else(|| "Rust imports need a resolved package".to_owned())?,
            &mut tree.rust,
        )?;
        // Err(_) still needs the return type even if the caller never names it.
        if tree.rust.calls.iter().any(|call| {
            call.native
                .as_ref()
                .is_some_and(|n| matches!(n.signature.output, rust::Output::Result(_)))
        }) {
            tree.facilities.insert(rust::RUST_ERROR.into());
        }
        Some(bridge)
    };
    let mut files = vec![];
    let mut trusted = Set::new();
    let mut available = prelude::SOURCES.iter().collect::<Vec<_>>();
    while files.len() < tree.modules.len() {
        let id = files.len();
        let file = tree.resolve(id).map_err(|mut error| {
            if graph.is_none()
                && let Some(hint) = crate::adr_0068_packages::package_hint(&root.file)
            {
                let (Failure::Source { text, .. } | Failure::Other(text)) = &mut error;
                text.push('\n');
                text.push_str(&hint);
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
            let i = tree.collect(
                path,
                src.text.to_owned(),
                None,
                path.parent().unwrap(),
                &Source::Editable,
            )?;
            if src.provider {
                trusted.insert(i);
            }
            for &name in src.exports {
                let binding = tree.modules[i]
                    .names
                    .get_mut(name)
                    .and_then(|b| b[src.space(name) as usize].as_mut())
                    .ok_or_else(|| format!("{} missing {name}", src.path))?;
                if binding.scope.is_some() {
                    return Err(format!("{} has private export {name}", src.path).into());
                }
                binding.item = Item::Symbol(src.symbol(name));
            }
        }
    }
    let exports = tree.paths(&mut files);
    for (index, call) in tree.rust.calls.iter().enumerate() {
        if let Some(visitor) = call.visitor() {
            let id = files.len();
            tree.facilities.insert(format!("zzAluRustCall{index}"));
            trusted.insert(id);
            files.push(ResolvedFile {
                visible_traits: Set::new(),
                restricted: Map::new(),
                root: id,
                path: format!("<Rust visitor at {}>", call.site).into(),
                text: match visitor {
                    rust::Visitor::Bool => {
                        include_str!("adr_0091_cargo_integration/bridge/visitor.alu")
                    }
                    rust::Visitor::Result => {
                        include_str!("adr_0091_cargo_integration/bridge/try_visitor.alu")
                    }
                }
                .replace("INDEX", &index.to_string()),
                end: id + 1,
                original: None,
            });
        }
    }
    let providers = crate::host::files(&tree.facilities);
    let provider_root = files.len();
    let end = provider_root + providers.len();
    for (path, text) in providers {
        trusted.insert(files.len());
        files.push(ResolvedFile {
            visible_traits: Set::new(),
            restricted: Map::new(),
            root: provider_root,
            path: path.into(),
            text: text.into(),
            end,
            original: None,
        });
    }
    Ok(Crate {
        bridge,
        rust: tree.rust,
        files,
        trusted,
        package_modules,
        facilities: tree.facilities,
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
        if globs.contains("std::io")
            && words
                .windows(3)
                .any(|p| matches!(p, ["Stdout" | "Stderr", ".", "write" | "writeWhenReady"]))
        {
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

fn without_module_number(s: &str) -> Option<&str> {
    let (number, name) = s.split_once('_')?;
    number.parse::<usize>().ok().map(|_| name)
}

// Unlike a whole diagnostic, a declaration has at most one module prefix.
pub fn declaration_name(symbol: &str) -> &str {
    symbol
        .strip_prefix("zzAlu")
        .and_then(without_module_number)
        .unwrap_or(symbol)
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
            if [
                "Parallel",
                "SplitOnWorkers",
                "PartitionOnWorkers",
                "CutOnWorkers",
                "WithLine",
                "WithConnection",
                "Serve",
            ]
            .iter()
            .any(|name| word.starts_with(name))
            {
                out.push(word.as_bytes()[0].to_ascii_lowercase() as char);
                &word[1..]
            } else {
                word
            }
        } else if let Some(word) = without_module_number(after) {
            word
        } else {
            out.push_str("zzAlu");
            after
        };
    }
    out.push_str(rest);
    out
}

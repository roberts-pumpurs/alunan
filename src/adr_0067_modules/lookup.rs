use super::{Binding, Import, Item, Map, Module, Result, Set, Space, Tree, prelude};
use crate::syntax;

type Lookup = std::result::Result<Option<Binding>, String>;
type Active = Set<(usize, Option<usize>, Space, String)>;

impl Module {
    // The grammar can classify an unqualified name before we know which
    // declaration it denotes. Preserve byte offsets for the final rewrite.
    pub(super) fn positions(&self) -> Result<syntax::names::Names> {
        let mut bytes = self.text.as_bytes().to_vec();
        let mut i = 0;
        while i < self.tokens.len() {
            let start = self.tokens[i].0;
            if let Some(&next) = self.skip.get(&i) {
                bytes[start..self.tokens[next - 1].1].fill(b' ');
                i = next;
                continue;
            }
            if self.at(i + 1) == ":" && self.at(i + 2) == ":" {
                bytes[start..self.tokens[i + 2].1].fill(b' ');
                i += 3;
                continue;
            }
            i += 1;
        }
        let source = String::from_utf8(bytes).unwrap();
        if source
            .lines()
            .all(|l| l.split("//").next().unwrap().trim().is_empty())
        {
            return Ok(Default::default());
        }
        syntax::name_positions(&source)
            .map_err(|e| e.for_source(&self.path.to_string_lossy(), &self.text))
    }
}

fn toolchain(path: String, space: Space) -> Lookup {
    let item = if prelude::module(&path) {
        if space != Space::Type {
            return Ok(None);
        }
        Item::Toolchain(path)
    } else {
        let (ns, name) = prelude::resolve(&path)?;
        if ns != space {
            return Ok(None);
        }
        Item::Symbol(name)
    };
    Ok(Some(Binding { item, scope: None }))
}

impl Tree {
    pub(super) fn path(
        &self,
        origin: usize,
        block: Option<usize>,
        path: &[String],
        space: Space,
        active: &mut Active,
    ) -> Lookup {
        let mut b = Binding {
            item: Item::Module(origin),
            scope: None,
        };
        for (index, part) in path.iter().enumerate() {
            if let Item::Toolchain(prefix) = b.item {
                return toolchain(format!("{prefix}::{}", path[index..].join("::")), space);
            }
            let Item::Module(id) = b.item else {
                return Err(format!("expected module before {part}"));
            };
            let m = &self.modules[id];
            let first = index == 0;
            let last = index + 1 == path.len();
            b = match part.as_str() {
                "crate" if first => Binding {
                    item: Item::Module(m.root),
                    scope: None,
                },
                "self" if first => b,
                "super" if path[..index].iter().all(|p| p == "super") => Binding {
                    item: Item::Module(m.parent.ok_or("super above root")?),
                    scope: None,
                },
                "super" => return Err("super must start a path".into()),
                "core" | "alloc" | "std" if first => return toolchain(path.join("::"), space),
                _ => {
                    let ns = if last { space } else { Space::Type };
                    let at = if first { block } else { None };
                    match self.lookup(id, at, part, ns, active, first)? {
                        Some(b) => b,
                        None if last => return Ok(None),
                        None => return Err(format!("unresolved name {part}")),
                    }
                }
            };
            if !self.inside(origin, b.scope) {
                return Err(format!("private item {part} in {}", m.path.display()));
            }
        }
        if space == Space::Value && matches!(b.item, Item::Module(_)) {
            return Ok(None);
        }
        Ok(Some(b))
    }

    fn imports(&self, id: usize, block: Option<usize>) -> &[Import] {
        let m = &self.modules[id];
        block.map_or(&m.imports, |i| &m.blocks[&i].imports)
    }

    fn imported(
        &self,
        id: usize,
        block: Option<usize>,
        u: &Import,
        space: Space,
        active: &mut Active,
    ) -> Lookup {
        let Some(mut b) = self.path(id, block, &u.path, space, active)? else {
            return Ok(None);
        };
        if b.scope.is_some() && u.scope.is_none_or(|s| !self.inside(s, b.scope)) {
            return Err(format!("cannot widen visibility of {}", u.alias));
        }
        b.scope = u.scope;
        Ok(Some(b))
    }

    pub(super) fn lookup(
        &self,
        id: usize,
        block: Option<usize>,
        name: &str,
        space: Space,
        active: &mut Active,
        first: bool,
    ) -> Lookup {
        let m = &self.modules[id];
        if block.is_none()
            && let Some(b) = m.names.get(name).and_then(|b| b[space as usize].as_ref())
        {
            return Ok(Some(b.clone()));
        }
        let key = (id, block, space, name.to_owned());
        if !active.insert(key.clone()) {
            return Err(format!("cyclic import {name}"));
        }
        let result = (|| {
            let imports = self.imports(id, block);
            let mut import_error = None;
            for u in imports.iter().filter(|u| u.alias == name) {
                // A public type and a private value can share a spelling.
                // Only an accessible binding participates in this namespace.
                match self.imported(id, block, u, space, active) {
                    Ok(Some(b)) => return Ok(Some(b)),
                    Ok(None) => {}
                    Err(e) => {
                        import_error = Some(e);
                    }
                }
            }
            if let Some(e) = import_error {
                return Err(e);
            }
            let mut candidates = Map::new();
            for u in imports.iter().filter(|u| u.alias == "*") {
                let mut path = u.path.clone();
                *path.last_mut().unwrap() = name.into();
                if let Ok(Some(b)) = self.path(id, block, &path, space, active)
                    && (b.scope.is_none() || u.scope.is_some_and(|s| self.inside(s, b.scope)))
                {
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
                return Ok(Some(Binding { item, scope }));
            }
            if let Some(open) = block {
                return self.lookup(id, m.blocks[&open].parent, name, space, active, first);
            }
            if first
                && space == Space::Type
                && let Some(dep) = self.modules[m.root].deps.get(name)
            {
                return Ok(Some(Binding {
                    item: Item::Module(*dep),
                    scope: Some(m.root),
                }));
            }
            Ok(None)
        })();
        active.remove(&key);
        result
    }

    pub(super) fn validate_imports(&self, id: usize, block: Option<usize>) -> Result<()> {
        let m = &self.modules[id];
        let mut aliases = Set::new();
        for u in self.imports(id, block) {
            let fail = |msg| m.fail_at(block.unwrap_or(0), u.site, msg);
            if u.alias == "*" {
                let base = &u.path[..u.path.len() - 1];
                if base.is_empty()
                    || !matches!(
                        self.path(id, block, base, Space::Type, &mut Set::new())
                            .map_err(fail)?,
                        Some(Binding {
                            item: Item::Module(_) | Item::Toolchain(_),
                            ..
                        })
                    )
                {
                    return Err(fail("glob requires a module".into()));
                }
                continue;
            }
            let mut found = false;
            let mut error = None;
            for space in [Space::Type, Space::Value] {
                match self.imported(id, block, u, space, &mut Set::new()) {
                    Err(e) => {
                        error = Some(e);
                        continue;
                    }
                    Ok(None) => continue,
                    Ok(Some(_)) => {
                        if !aliases.insert((&u.alias, space))
                            || block.is_none()
                                && m.names
                                    .get(&u.alias)
                                    .is_some_and(|b| b[space as usize].is_some())
                        {
                            return Err(fail(format!("conflicting import {}", u.alias)));
                        }
                        found = true;
                    }
                }
            }
            if !found {
                return Err(fail(error.unwrap_or_else(|| {
                    format!("unresolved name {}", u.path.last().unwrap())
                })));
            }
        }
        Ok(())
    }
}

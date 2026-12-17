use super::{Binding, Item, Map, Set, Space, Tree};
use crate::{adr_0068_packages, adr_0704_api_docs as docs, explicit::sources::Sources};

impl Tree {
    pub(crate) fn public_api(
        &self,
        sources: &Sources,
        package: &str,
        path: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let package = adr_0068_packages::ident(package)?;
        let mut parts = path.split("::").peekable();
        if parts.next() != Some(&package) {
            return Err(format!("expected a public path in {package}, got {path}"));
        }

        let mut sites = Map::new();
        for (id, m) in self.modules.iter().enumerate() {
            if !self.modules[m.root].from_disk {
                continue;
            }
            let source = &sources.module_source(id).1.text;
            for (&token, &space) in &m.declarations {
                let (start, end) = m.tokens[token];
                let binding = m.names[&source[start..end]][space as usize]
                    .as_ref()
                    .unwrap();
                sites.insert(&binding.item, (id, start));
            }
        }

        let mut spellings: Set<_> = self.spellings().into_iter().map(String::as_str).collect();
        if self
            .modules
            .iter()
            .flat_map(|m| &m.imports)
            .any(|u| u.scope.is_none() && u.alias == "*")
        {
            for name in docs::spellings() {
                spellings.insert(name);
            }
        }
        let mut items = Vec::new();
        let mut pending = vec![(0, package, parts, vec![0])];
        while let Some((id, prefix, mut parts, ancestors)) = pending.pop() {
            let selected = parts.next();
            for &name in &spellings {
                if selected.is_some_and(|part| part != name) {
                    continue;
                }
                for space in [Space::Type, Space::Value] {
                    let Ok(Some(Binding { item, scope: None })) =
                        self.lookup(id, None, name, space, &mut Set::new(), false)
                    else {
                        continue;
                    };
                    let path = format!("{prefix}::{name}");
                    let signature = match &item {
                        Item::Module(child) => {
                            if selected.is_some() || !ancestors.contains(child) {
                                let mut next = ancestors.clone();
                                next.push(*child);
                                pending.push((*child, path, parts.clone(), next));
                            }
                            continue;
                        }
                        Item::Toolchain(module) if selected.is_some() => {
                            let suffix = parts
                                .clone()
                                .map(|part| format!("::{part}"))
                                .collect::<String>();
                            for (name, value) in
                                docs::library_entries(&format!("{module}{suffix}"))?
                            {
                                items.push((format!("{path}{}", &name[module.len()..]), value));
                            }
                            continue;
                        }
                        _ if parts.peek().is_some() => continue,
                        Item::Symbol(symbol) => match sites.get(&item) {
                            Some(&(module, start)) => {
                                docs::signature(&sources.module_source(module).1.text, start)?
                            }
                            None => docs::reexport(symbol)?,
                        },
                        Item::Toolchain(module) => format!("module {module}"),
                    };
                    items.push((path, signature));
                }
            }
        }
        if items.is_empty() {
            return Err(format!("no public declarations found for {path}"));
        }
        items.sort();
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn public_aliases_point_to_the_original_name_and_skip_ambiguous_globs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::write(
            dir.join("alunan.toml"),
            "[package]\nname='my-api'\nversion='1.0.0'",
        )
        .unwrap();
        fs::create_dir(dir.join("src")).unwrap();
        let source = "// café
mod a {
    pub fn same() -> Bool { true }
    pub fn original() -> Bool { true }
    pub(crate) fn restricted() -> Bool { false }
}
mod b { pub fn same() -> Bool { false } }
pub mod api {
    pub use crate::a::*;
    pub use crate::b::*;
    pub use crate::a::original as alias;
}
pub use crate::api as another;";
        fs::write(dir.join("src/lib.alu"), source).unwrap();
        let graph = adr_0068_packages::Graph::at(dir).unwrap();
        let roots = graph.select(false, None, None, false).unwrap();
        let loaded = Sources::load_root(&roots[0], Some(&graph), None).unwrap();
        let tree = loaded.tree.unwrap();
        let items = tree
            .public_api(&loaded.sources, "my-api", "my_api")
            .unwrap();
        assert_eq!(
            items
                .iter()
                .map(|(path, _)| path.as_str())
                .collect::<Vec<_>>(),
            [
                "my_api::another::alias",
                "my_api::another::original",
                "my_api::api::alias",
                "my_api::api::original"
            ]
        );
        for (_, signature) in items {
            assert_eq!(signature, "pub fn original() -> Bool");
        }
    }
}

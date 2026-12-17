use crate::{
    data::Span,
    diagnostic::{Error, Failure, Result},
    syntax::{Declaration, parse_at},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

struct File {
    original: Option<crate::adr_0067_modules::Original>,
    path: PathBuf,
    range: Span,
}

pub struct Sources {
    pub text: String,
    files: Vec<File>,
    by_path: BTreeMap<PathBuf, usize>,
}

#[derive(Clone)]
struct Module {
    root: usize,
    start: usize,
    preceding_lines: usize,
    end: usize,
    name: String,
    visible_traits: BTreeSet<String>,
    imports: BTreeSet<usize>,
}

#[derive(Default, Clone)]
pub struct Visibility {
    pub modular: bool,
    pub rust: crate::adr_0092_binding_generation::Bindings,
    package_modules: usize,
    restricted: BTreeMap<usize, usize>,
    modules: Vec<Module>,
    trusted: Vec<Span>,
    functions: BTreeMap<String, (Span, bool)>,
}

impl Visibility {
    pub fn package_source(&self, span: &Span) -> bool {
        !self.modular || self.module(span) < self.package_modules
    }

    pub fn toolchain(&self, span: &Span) -> bool {
        self.trusted.iter().any(|s| s.contains(&span.start))
    }

    fn module(&self, site: &Span) -> usize {
        self.modules.partition_point(|m| m.start <= site.start) - 1
    }

    pub fn root_source(&self, span: &Span) -> bool {
        !self.modular || self.modules[self.module(span)].root == 0
    }

    pub fn same_crate(&self, a: &Span, b: &Span) -> bool {
        !self.modular || self.modules[self.module(a)].root == self.modules[self.module(b)].root
    }

    pub fn trait_visible(&self, name: &str, site: &Span) -> bool {
        !self.modular
            || self.modules[self.module(site)]
                .visible_traits
                .contains(name)
    }

    pub fn exported_member(&self, public: bool, position: usize) -> bool {
        public && !self.restricted.contains_key(&position)
    }

    pub fn member_scope(&self, public: bool, position: usize) -> Span {
        let id = if let Some(&scope) = self.restricted.get(&position) {
            scope
        } else if public || self.modules.len() < 2 {
            return 0..usize::MAX;
        } else {
            self.module(&(position..position))
        };
        self.modules[id].start
            ..self
                .modules
                .get(self.modules[id].end)
                .map_or(usize::MAX, |m| m.start)
    }

    pub fn check(&self, name: &str, site: &Span) -> Result<()> {
        let Some((decl, public)) = self.functions.get(name) else {
            return Ok(());
        };
        let caller = self.module(site);
        let target = self.module(decl);
        if caller == target || *public && self.modules[caller].imports.contains(&target) {
            return Ok(());
        }
        let message = if *public {
            format!(
                "import {} directly to use `{name}`",
                self.modules[target].name
            )
        } else {
            format!(
                "function `{name}` is private to {}",
                self.modules[target].name
            )
        };
        Err(Error::new(site.clone(), message).related(decl.clone(), "function declared here"))
    }

    pub fn location(&self, span: &Span, line: usize) -> String {
        if self.modules.len() < 2 {
            return line.to_string();
        }
        let module = &self.modules[self.module(span)];
        format!("{}:{}", module.name, line - module.preceding_lines)
    }
}

pub struct LoadedRoot {
    pub sources: Sources,
    pub declarations: Vec<Declaration>,
    pub visibility: Visibility,
    pub bridge: Option<crate::adr_0091_cargo_integration::Bridge>,
}

impl Sources {
    pub fn load_root(
        root: &crate::adr_0068_packages::Root,
        graph: Option<&crate::adr_0068_packages::Graph>,
        rust: Option<&crate::adr_0091_cargo_integration::Selection>,
    ) -> std::result::Result<LoadedRoot, Failure> {
        if graph.is_none() && !crate::adr_0067_modules::uses_modules(&root.file)? {
            let (sources, declarations, visibility) = Self::load(&root.file)?;
            return Ok(LoadedRoot {
                sources,
                declarations,
                visibility,
                bridge: None,
            });
        }
        let krate = crate::adr_0067_modules::load(root, graph, rust)?;
        let mut sources = Self {
            text: String::new(),
            files: vec![],
            by_path: Default::default(),
        };
        let mut visibility = Visibility::default();
        let mut declarations = vec![];
        let mut preceding_lines = 0;
        visibility.modular = true;
        visibility.rust = krate.rust;
        visibility.package_modules = krate.package_modules;
        for (i, file) in krate.files.into_iter().enumerate() {
            let crate::adr_0067_modules::ResolvedFile {
                visible_traits,
                restricted,
                root,
                path,
                text,
                end,
                original,
            } = file;
            let start = sources.text.len();
            visibility.restricted.extend(
                restricted
                    .into_iter()
                    .map(|(pos, scope)| (start + pos, scope)),
            );
            if krate.trusted.contains(&i) {
                visibility.trusted.push(start..start + text.len());
            }
            visibility.modules.push(Module {
                root,
                start,
                preceding_lines,
                end,
                name: path.display().to_string(),
                visible_traits,
                imports: Default::default(),
            });
            preceding_lines += text.matches('\n').count() + 1;
            sources.text.push_str(&text);
            let provider = krate.trusted.contains(&i) && original.is_none();
            sources.files.push(File {
                original,
                path,
                range: start..sources.text.len(),
            });
            sources.text.push('\n');
            if !text
                .lines()
                .all(|l| l.split("//").next().unwrap().trim().is_empty())
            {
                let mut parsed = parse_at(&text, start).map_err(|e| e.for_files(&sources))?;
                if provider {
                    parsed.retain(|d| crate::host::selected(&krate.facilities, d));
                }
                declarations.extend(parsed);
            }
        }
        crate::adr_0067_modules::check_exports(&declarations, &visibility, &krate.exports)
            .map_err(|e| e.for_files(&sources))?;
        Ok(LoadedRoot {
            sources,
            declarations,
            visibility,
            bridge: krate.bridge,
        })
    }

    pub fn load(root: &Path) -> std::result::Result<(Self, Vec<Declaration>, Visibility), Failure> {
        let text = fs::read_to_string(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let mut sources = Self {
            files: vec![File {
                original: None,
                path: root.to_owned(),
                range: 0..text.len(),
            }],
            text,
            by_path: BTreeMap::new(),
        };
        let (declarations, visibility) = sources.resolve().map_err(|e| e.for_files(&sources))?;
        Ok((sources, declarations, visibility))
    }

    pub fn files(&self) -> impl Iterator<Item = (&Path, &str, usize)> {
        self.files
            .iter()
            .map(|f| (f.path.as_path(), &self.text[f.range.clone()], f.range.start))
    }

    pub fn diagnostic_sources(&self) -> impl Iterator<Item = (&Path, &str, usize)> {
        self.files.iter().map(|file| {
            let text = file
                .original
                .as_ref()
                .map_or_else(|| &self.text[file.range.clone()], |o| o.text.as_str());
            (file.path.as_path(), text, file.range.start)
        })
    }

    pub fn original_span(&self, index: usize, span: Span) -> Span {
        if let Some(original) = &self.files[index].original {
            original.location(span)
        } else {
            span
        }
    }

    pub fn package_unchanged(&self) -> bool {
        // Inline modules keep a padded view of their enclosing source.
        // Only the file that supplied that view can be compared with disk.
        self.files.iter().all(|file| {
            let Some(original) = &file.original else {
                return true;
            };
            !original.from_disk
                || fs::read_to_string(&file.path).is_ok_and(|text| text == original.text)
        })
    }

    fn import(&mut self, from: usize, path: &str, site: Span) -> Result<usize> {
        if !path.ends_with(".alu")
            || path.split('/').any(|part| {
                matches!(part, "" | "." | "..")
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return Err(Error::new(
                site,
                "expected a relative .alu path with no parent components",
            ));
        }
        let path = self.files[from].path.with_file_name(path);
        let failure = |e| {
            Error::new(
                site.clone(),
                format!("cannot import {}: {e}", path.display()),
            )
        };
        if self.by_path.is_empty() {
            self.by_path
                .insert(fs::canonicalize(&self.files[0].path).map_err(failure)?, 0);
        }
        let resolved = fs::canonicalize(&path).map_err(failure)?;
        if let Some(&id) = self.by_path.get(&resolved) {
            return Ok(id);
        }
        let text = fs::read_to_string(&path).map_err(failure)?;
        // One unused byte makes the end of one file distinct from the
        // beginning of the next even when both spans are empty.
        self.text.push('\n');
        let start = self.text.len();
        self.text.push_str(&text);
        self.by_path.insert(resolved, self.files.len());
        self.files.push(File {
            original: None,
            path,
            range: start..self.text.len(),
        });
        Ok(self.files.len() - 1)
    }

    fn resolve(&mut self) -> Result<(Vec<Declaration>, Visibility)> {
        let mut visibility = Visibility::default();
        let mut declarations = Vec::new();
        let mut preceding_lines = 0;
        // Discover the closure iteratively. Each file supplies exactly one
        // set of declarations even when two import paths reach it.
        while visibility.modules.len() < self.files.len() {
            let id = visibility.modules.len();
            let file = &self.files[id];
            let source = &self.text[file.range.clone()];
            let mut module = Module {
                root: 0,
                start: file.range.start,
                preceding_lines,
                end: id + 1,
                name: file
                    .path
                    .strip_prefix(self.files[0].path.parent().unwrap())
                    .unwrap()
                    .to_string_lossy()
                    .escape_default()
                    .to_string(),
                visible_traits: BTreeSet::new(),
                imports: BTreeSet::new(),
            };
            let items = parse_at(source, module.start)?;
            preceding_lines += source.matches('\n').count() + 1;
            for item in items {
                match item {
                    Declaration::Import { path, span } => {
                        module.imports.insert(self.import(id, &path, span)?);
                    }
                    Declaration::Function(ref f) => {
                        if id != 0 && f.header.name == "main" {
                            return Err(Error::new(
                                f.header.span.clone(),
                                "only the root file can declare main",
                            ));
                        }
                        declarations.push(item);
                    }
                    _ => declarations.push(item),
                }
            }
            visibility.modules.push(module);
        }
        if self.files.len() > 1 {
            for item in &declarations {
                if let Declaration::Function(f) = item {
                    visibility
                        .functions
                        .insert(f.header.name.clone(), (f.header.span.clone(), f.public));
                }
            }
        }
        Ok((declarations, visibility))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adr_0068_packages::Root;

    fn root(dir: &Path, text: &str) -> Root {
        let file = dir.join("main.alu");
        fs::write(&file, text).unwrap();
        Root {
            file,
            package: dir.into(),
            binary: None,
        }
    }

    #[test]
    fn diagnostics_restore_qualified_paths_across_files_and_inline_modules() {
        let dir = tempfile::tempdir().unwrap();
        let main = "pub mod child; pub type First = child::Second; type Alone = Alone;";
        let child = "// λ\npub type Second = inner::Third;\npub mod inner { pub type Third = crate::First; }";
        let root = root(dir.path(), main);
        let path = dir.path().join("child.alu");
        fs::write(&path, child).unwrap();
        let unit = Sources::load_root(&root, None, None).unwrap();
        let error = crate::compiler::compile_saved(unit.declarations, unit.visibility, false, None)
            .err()
            .unwrap();
        let Failure::Source { text, diagnostics } = error.for_files(&unit.sources) else {
            panic!("expected source diagnostics")
        };
        assert!(text.contains("cyclic type alias through First"), "{text}");
        assert!(!text.contains("zzAlu"));
        let alone = main.rfind("Alone").unwrap();
        let first = child.find("crate::First").unwrap();
        let second = main.find("child::Second").unwrap();
        let third = child.find("inner::Third").unwrap();
        assert_eq!(
            serde_json::to_value(diagnostics).unwrap(),
            serde_json::json!([
                {
                    "path": root.file, "start": alone, "end": alone + "Alone".len(),
                    "message": "cyclic type alias through Alone", "related": []
                },
                {
                    "path": path, "start": first, "end": first + "crate::First".len(),
                    "message": "cyclic type alias through First",
                    "related": [
                        {
                            "path": root.file, "start": second, "end": second + "child::Second".len(),
                            "message": "First depends on Second"
                        },
                        {
                            "path": path, "start": third, "end": third + "inner::Third".len(),
                            "message": "Second depends on Third"
                        }
                    ]
                }
            ])
        );
    }

    #[test]
    fn diagnostics_keep_loader_token_ranges() {
        let dir = tempfile::tempdir().unwrap();
        for (source, token) in [
            ("// λ\nfn f() -> Bool { ☃ }", "☃"),
            ("// λ\nmod child { fn f() -> Bool { ☃ } }", "☃"),
            ("// λ\nmod child { fn f() -> Bool { let x = ; true } }", ";"),
            (
                "// λ\nmod child { pub(bad) fn f() -> Bool { true } }",
                "bad",
            ),
            ("mod child {}\nuse child::", ""),
            (
                "mod child {}\nfn f() -> Bool { child::unknown() }",
                "unknown",
            ),
        ] {
            let root = root(dir.path(), source);
            let failure = Sources::load_root(&root, None, None).err().unwrap();
            let Failure::Source { text, diagnostics } = &failure else {
                panic!("{failure:?}")
            };
            assert_eq!(diagnostics.len(), 1, "{text}");
            let label = &diagnostics[0].primary;
            assert_eq!(label.path, root.file.to_string_lossy());
            let start = source.rfind(token).unwrap();
            assert_eq!(label.span, start..start + token.len(), "{text}");
        }
    }

    #[test]
    fn import_diagnostic_preserves_the_terminal_line_and_points_to_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let source = "mod child {}\nuse child::missing;";
        let root = root(dir.path(), source);
        let failure = Sources::load_root(&root, None, None).err().unwrap();
        let Failure::Source { diagnostics, .. } = &failure else {
            panic!("{failure:?}")
        };
        assert_eq!(&source[diagnostics[0].primary.span.clone()], "missing");
        assert_eq!(
            String::from(failure),
            format!("{}:1: unresolved name missing", root.file.display())
        );
    }

    #[test]
    fn missing_root_has_no_source_diagnostic() {
        let dir = tempfile::tempdir().unwrap();
        let root = Root {
            file: dir.path().join("missing.alu"),
            package: dir.path().into(),
            binary: None,
        };
        let failure = Sources::load_root(&root, None, None).err().unwrap();
        assert!(matches!(failure, Failure::Other(_)));
        assert!(String::from(failure).contains("missing.alu"));
    }
}

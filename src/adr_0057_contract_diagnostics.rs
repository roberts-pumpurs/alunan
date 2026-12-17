use crate::{adr_0067_modules::readable, data::Span, explicit::sources::Sources};
use codespan_reporting::{
    diagnostic::{Diagnostic, Label},
    files::SimpleFiles,
    term,
};
use serde::Serialize;

#[derive(Debug)]
pub enum Failure {
    Source {
        text: String,
        diagnostics: Vec<SourceDiagnostic>,
    },
    Other(String),
}

impl Failure {
    pub fn at(path: &std::path::Path, span: Span, message: String, line: Option<usize>) -> Self {
        let path = path.display().to_string();
        let text = match line {
            Some(line) => format!("{path}:{line}: {message}"),
            None => format!("{path}: {message}"),
        };
        Self::Source {
            text,
            diagnostics: vec![SourceDiagnostic {
                primary: SourceLabel {
                    path,
                    span,
                    message: readable(&message),
                },
                related: vec![],
            }],
        }
    }
}

impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self::Other(text)
    }
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Source { text, .. } | Failure::Other(text) => text,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SourceDiagnostic {
    #[serde(flatten)]
    pub primary: SourceLabel,
    pub related: Vec<SourceLabel>,
}

#[derive(Debug, Serialize)]
pub struct SourceLabel {
    pub path: String,
    #[serde(flatten)]
    pub span: Span,
    pub message: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    pub span: Span,
    pub message: String,
    related: Vec<(Span, String)>,
    additional: Vec<Error>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    #[cfg(test)]
    pub(crate) fn labels(&self) -> &[(Span, String)] {
        &self.related
    }

    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            related: Vec::new(),
            additional: Vec::new(),
        }
    }

    pub fn related(mut self, span: Span, message: impl Into<String>) -> Self {
        self.related.push((span, message.into()));
        self
    }

    // Finish independent checks even after one fails. A failed stage
    // never passes an incomplete list of functions to the next stage.
    pub fn collect<T>(items: impl IntoIterator<Item = Result<T>>) -> Result<Vec<T>> {
        let mut values = Vec::new();
        let mut errors = Vec::new();
        for item in items {
            match item {
                Ok(value) => values.push(value),
                Err(error) => errors.push(error),
            }
        }
        Self::combine(errors).map_or(Ok(values), Err)
    }

    pub fn combine(mut errors: Vec<Error>) -> Option<Self> {
        let mut more = Vec::new();
        for error in &mut errors {
            more.append(&mut error.additional);
        }
        errors.append(&mut more);
        errors.sort_by(|a, b| {
            (a.span.start, a.span.end, &a.message).cmp(&(b.span.start, b.span.end, &b.message))
        });
        errors.dedup();
        let mut errors = errors.into_iter();
        let mut first = errors.next()?;
        first.additional = errors.collect();
        Some(first)
    }

    pub fn render(self, path: &str, source: &str) -> String {
        self.for_source(path, source).into()
    }

    pub fn for_source(self, path: &str, source: &str) -> Failure {
        self.render_sources([(path.into(), source, 0)], |_, span| span)
    }

    pub fn render_files(self, files: &Sources) -> String {
        self.for_files(files).into()
    }

    pub fn for_files(self, files: &Sources) -> Failure {
        self.render_sources(
            files
                .diagnostic_sources()
                .map(|(path, text, base)| (path.to_string_lossy(), text, base)),
            |id, span| files.original_span(id, span),
        )
    }

    fn render_sources<'a>(
        self,
        sources: impl IntoIterator<Item = (std::borrow::Cow<'a, str>, &'a str, usize)>,
        original: impl Fn(usize, Span) -> Span,
    ) -> Failure {
        let mut files = SimpleFiles::new();
        let mut offsets = Vec::new();
        for (path, text, base) in sources {
            files.add(path, text);
            offsets.push(base);
        }
        let location = |span: &Span, message: &str| {
            let id = offsets.partition_point(|&offset| offset <= span.start) - 1;
            let span = original(id, span.start - offsets[id]..span.end - offsets[id]);
            let label = SourceLabel {
                path: files.get(id).unwrap().name().to_string(),
                span,
                message: readable(message),
            };
            (id, label)
        };
        let mut text = String::new();
        let mut diagnostics = Vec::new();
        let config = term::Config::default();
        for error in std::iter::once(&self).chain(&self.additional) {
            let (id, primary) = location(&error.span, &error.message);
            let mut diag = Diagnostic::error()
                .with_message(primary.message.clone())
                .with_label(Label::primary(id, primary.span.clone()));
            let mut related = Vec::new();
            for (span, note) in &error.related {
                let (id, site) = location(span, note);
                diag = diag.with_label(
                    Label::secondary(id, site.span.clone()).with_message(site.message.clone()),
                );
                related.push(site);
            }
            diagnostics.push(SourceDiagnostic { primary, related });
            match term::emit_into_string(&config, &files, &diag) {
                Ok(rendered) => text.push_str(&rendered),
                Err(_) => {
                    text.push_str(&error.message);
                    text.push('\n');
                }
            }
        }
        Failure::Source { text, diagnostics }
    }
}

// Edges point from a declaration to its prerequisites. Check each group
// after its dependencies, suppressing errors caused by an earlier failure.
pub fn resolve_aliases<T>(
    kind: &str,
    mut declarations: std::collections::BTreeMap<String, T>,
    references: impl Fn(&T) -> Vec<&crate::syntax::TypeName>,
    mut resolve: impl FnMut(&str, T) -> Result<()>,
) -> Result<()> {
    use petgraph::{algo::kosaraju_scc, graph::DiGraph, visit::EdgeRef};
    let mut graph = DiGraph::new();
    let nodes = declarations
        .keys()
        .map(|name| (name, graph.add_node(name.clone())))
        .collect::<std::collections::HashMap<_, _>>();
    for (name, decl) in &declarations {
        for reference in references(decl) {
            if let Some(&next) = nodes.get(&reference.name) {
                graph.add_edge(nodes[name], next, reference.span.clone());
            }
        }
    }
    let mut ready = vec![false; graph.node_count()];
    let mut errors = vec![];
    for mut group in kosaraju_scc(&graph) {
        let id = group[0];
        if group.len() > 1 || graph.contains_edge(id, id) {
            group.sort_unstable();
            let mut edges = group
                .iter()
                .flat_map(|&node| graph.edges(node))
                .filter(|e| group.binary_search(&e.target()).is_ok())
                .collect::<Vec<_>>();
            edges.sort_by_key(|e| (e.target(), e.weight().start));
            let (first, rest) = edges.split_first().unwrap();
            let name = &graph[first.target()];
            let mut err = Error::new(
                first.weight().clone(),
                format!("cyclic {kind} alias through {name}"),
            );
            for edge in rest {
                err = err.related(
                    edge.weight().clone(),
                    format!(
                        "{} depends on {}",
                        graph[edge.source()],
                        graph[edge.target()]
                    ),
                );
            }
            errors.push(err);
        } else if graph.neighbors(id).all(|dep| ready[dep.index()]) {
            let name = &graph[id];
            match resolve(name, declarations.remove(name).unwrap()) {
                Ok(()) => ready[id.index()] = true,
                Err(err) => errors.push(err),
            }
        }
    }
    Error::combine(errors).map_or(Ok(()), Err)
}

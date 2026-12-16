use crate::data::Span;
use codespan_reporting::{
    diagnostic::{Diagnostic, Label},
    files::SimpleFile,
    term,
};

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
        let file = SimpleFile::new(path, source);
        let mut text = String::new();
        let config = term::Config::default();
        for error in std::iter::once(&self).chain(&self.additional) {
            let mut diag = Diagnostic::error()
                .with_message(&error.message)
                .with_label(Label::primary((), error.span.clone()));
            for (span, note) in &error.related {
                diag = diag.with_label(Label::secondary((), span.clone()).with_message(note));
            }
            match term::emit_into_string(&config, &file, &diag) {
                Ok(rendered) => text.push_str(&rendered),
                Err(_) => {
                    text.push_str(&error.message);
                    text.push('\n');
                }
            }
        }
        text
    }
}

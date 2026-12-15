use crate::data::Span;
use codespan_reporting::{
    diagnostic::{Diagnostic, Label},
    files::SimpleFile,
    term,
};

#[derive(Debug)]
pub struct Error {
    pub span: Span,
    pub message: String,
    related: Option<(Span, String)>,
    additional: Vec<Error>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            related: None,
            additional: Vec::new(),
        }
    }

    pub fn related(mut self, span: Span, message: impl Into<String>) -> Self {
        self.related = Some((span, message.into()));
        self
    }

    pub fn combine(mut errors: Vec<Error>) -> Option<Self> {
        errors.sort_by_key(|e| e.span.start);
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
            if let Some((span, note)) = &error.related {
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

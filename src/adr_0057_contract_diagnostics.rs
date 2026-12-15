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
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            related: None,
        }
    }

    pub fn related(mut self, span: Span, message: impl Into<String>) -> Self {
        self.related = Some((span, message.into()));
        self
    }

    pub fn render(self, path: &str, source: &str) -> String {
        let file = SimpleFile::new(path, source);
        let mut diag = Diagnostic::error()
            .with_message(&self.message)
            .with_label(Label::primary((), self.span));
        if let Some((span, note)) = self.related {
            diag = diag.with_label(Label::secondary((), span).with_message(note));
        }
        term::emit_into_string(&term::Config::default(), &file, &diag).unwrap_or(self.message)
    }
}

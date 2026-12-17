use crate::{
    adr_0058_tooling_defaults::Checked,
    adr_0068_packages::Graph,
    data::{Binary, LocalId, Span, Ty},
    syntax::{Expr, Kind},
};
use codespan_reporting::{
    diagnostic::{Diagnostic, Label},
    files::{Files, SimpleFile},
    term,
};
use policy::{
    DISCARDED_RESULT, Level, OVERWRITTEN_BYTE, REDUNDANT_DISCARD, SELF_ASSIGNMENT, SELF_COMPARISON,
};
use std::collections::{BTreeMap, HashMap};

mod policy;

pub struct Operand {
    pub id: LocalId,
    pub span: Span,
}

impl Operand {
    pub fn read(expr: &Expr, names: &HashMap<String, (LocalId, bool)>) -> Option<Self> {
        let Kind::Name(name) = &expr.kind else {
            return None;
        };
        if expr.span.len() != name.len() {
            return None;
        }
        let &(id, _) = names.get(name)?;
        Some(Self {
            id,
            span: expr.span.clone(),
        })
    }
}

#[derive(Clone)]
pub struct ByteStore {
    pub array: LocalId,
    pub index: usize,
    pub span: Span,
}

pub enum Fact {
    Binary {
        statement: usize,
        op: Binary,
        ty: Ty,
        left: Operand,
        right: Operand,
    },
    Assignment {
        ty: Ty,
        destination: Operand,
        source: Operand,
    },
    Stores(ByteStore, ByteStore),
    Discard {
        ty: Ty,
        keyword: Span,
        call: Option<Span>,
    },
}

struct Finding {
    id: &'static str,
    statement: usize,
    primary: Span,
    related: Option<(Span, &'static str)>,
    message: String,
    call: Option<Span>,
}

fn scalar(ty: Ty) -> bool {
    ty.is_counter() || matches!(ty, Ty::Int | Ty::I64 | Ty::Bool | Ty::U8)
}

impl Fact {
    fn finding(&self, text: &str) -> Option<Finding> {
        Some(match self {
            Self::Binary {
                statement,
                op,
                ty,
                left,
                right,
            } if scalar(*ty) && left.id == right.id => {
                let value = match op {
                    Binary::Eq | Binary::Le | Binary::Ge => true,
                    Binary::Ne | Binary::Lt | Binary::Gt => false,
                    _ => return None,
                };
                let name = &text[right.span.clone()];
                Finding {
                    id: SELF_COMPARISON,
                    statement: *statement,
                    primary: right.span.clone(),
                    related: Some((left.span.clone(), "first read of this binding")),
                    message: format!(
                        "`{name} {} {name}` is always {value}. Which value should `{name}` be compared with?",
                        op.symbol()
                    ),
                    call: None,
                }
            }
            Self::Assignment {
                ty,
                destination,
                source,
            } if scalar(*ty) && destination.id == source.id => Finding {
                id: SELF_ASSIGNMENT,
                statement: destination.span.start,
                message: format!("`{}` keeps its old value", &text[source.span.clone()]),
                primary: source.span.clone(),
                related: Some((destination.span.clone(), "assignment destination")),
                call: None,
            },
            Self::Stores(first, second)
                if first.array == second.array && first.index == second.index =>
            {
                Finding {
                    id: OVERWRITTEN_BYTE,
                    statement: second.span.start,
                    primary: second.span.clone(),
                    related: Some((first.span.clone(), "previous write")),
                    message: format!(
                        "this write replaces byte {} before any read. Check the second index",
                        second.index
                    ),
                    call: None,
                }
            }
            Self::Discard {
                ty: Ty::Unit,
                keyword,
                call,
            } => Finding {
                id: REDUNDANT_DISCARD,
                statement: keyword.start,
                primary: keyword.clone(),
                related: None,
                message: "this expression returns Unit. Keep the expression and remove `discard`"
                    .into(),
                call: call.clone(),
            },
            Self::Discard {
                ty: Ty::Result(..),
                keyword,
                ..
            } => Finding {
                id: DISCARDED_RESULT,
                statement: keyword.start,
                primary: keyword.clone(),
                related: None,
                message: "this discard ignores a Result. Handle the error or explain why it can be ignored"
                    .into(),
                call: None,
            },
            _ => return None,
        })
    }
}

impl Finding {
    fn diagnostic(
        &self,
        text: &str,
        span: &Span,
        original: impl Fn(Span) -> Span,
    ) -> Diagnostic<()> {
        let mut diag = Diagnostic::warning()
            .with_code(self.id)
            .with_message(&self.message)
            .with_label(Label::primary((), span.clone()));
        if let Some((other, label)) = &self.related {
            diag =
                diag.with_label(Label::secondary((), original(other.clone())).with_message(*label));
        }
        if let Some(call) = &self.call {
            let call = original(call.clone());
            if text[span.end..call.start]
                .chars()
                .all(|c| matches!(c, ' ' | '\t'))
                && !text[call.clone()].contains(char::is_control)
            {
                diag = diag.with_note(format!("suggestion: `{};`", &text[call]));
            }
        }
        diag
    }
}

pub fn report(graph: Option<&Graph>, units: &[Checked]) -> Result<u8, String> {
    let levels = policy::levels(graph)?;
    let mut reports = BTreeMap::new();
    let mut originals = BTreeMap::new();
    for unit in units {
        let files = unit
            .sources
            .diagnostic_sources()
            .map(|(path, text, base)| {
                let path = graph
                    .and_then(|g| path.strip_prefix(&g.root).ok())
                    .unwrap_or(path);
                (path, text, base)
            })
            .collect::<Vec<_>>();
        let visibility = &unit.program.aliases.visibility;
        for &(path, text, base) in &files {
            if visibility.root_source(&(base..base)) {
                originals.entry(path).or_insert(text);
            }
        }
        let mut rendered_files = BTreeMap::new();
        for finding in unit
            .lints
            .iter()
            .filter_map(|fact| fact.finding(&unit.sources.text))
        {
            let level = levels[finding.id];
            if level == Level::Off {
                continue;
            }
            let i = files.partition_point(|&(_, _, start)| start <= finding.primary.start) - 1;
            let (path, text, base) = files[i];
            let original = |s: Span| unit.sources.original_span(i, s.start - base..s.end - base);
            let span = original(finding.primary.clone());
            let diag = finding.diagnostic(text, &span, original);
            let file = rendered_files
                .entry(i)
                .or_insert_with(|| SimpleFile::new(path.to_string_lossy(), text));
            let rendered = term::emit_into_string(&term::Config::default(), file, &diag)
                .map_err(|e| format!("cannot report {}: {e}", finding.id))?;
            let rendered = if level == Level::Deny {
                rendered.replacen("warning[", "deny[", 1)
            } else {
                rendered
            };
            let statement = original(finding.statement..finding.statement).start;
            let position = |offset| {
                let line = file.line_index((), offset).unwrap();
                let start = file.line_range((), line).unwrap().start;
                (line, &text[start..offset])
            };
            let (line, prefix) = position(statement);
            let statement_line = prefix.trim_start().is_empty().then_some(line);
            let (line, prefix) = position(span.start);
            let location = (line, prefix.len(), span.len());
            reports.insert(
                (path, location, finding.id, finding.message),
                (statement_line, level, rendered),
            );
        }
    }
    let mut expected = BTreeMap::new();
    for (path, text) in originals {
        for (index, line) in text.lines().enumerate() {
            if let Some(id) = policy::expectation(line, &levels, graph.is_none())
                .map_err(|e| format!("{}:{}: {e}", path.display(), index + 1))?
            {
                expected.insert((path, index + 1, id), 0);
            }
        }
    }
    reports.retain(|&(path, _, id, _), (statement_line, _, _)| {
        if let Some(line) = *statement_line
            && let Some(matches) = expected.get_mut(&(path, line, id))
        {
            *matches += 1;
            return false;
        }
        true
    });
    if let Some(((path, line, id), count)) = expected.into_iter().find(|(_, count)| *count != 1) {
        let problem = if count == 0 { "unused" } else { "ambiguous" };
        return Err(format!(
            "{}:{line}: {problem} lint-expect `{id}` matched {count} findings",
            path.display()
        ));
    }
    let mut denied = false;
    for (_, level, rendered) in reports.into_values() {
        denied |= level == Level::Deny;
        eprint!("{rendered}");
    }
    Ok(u8::from(denied))
}

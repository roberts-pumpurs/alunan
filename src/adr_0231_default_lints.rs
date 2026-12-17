use crate::{
    adr_0058_tooling_defaults::Checked,
    adr_0068_packages::Graph,
    data::{Binary, LocalId, Span, Ty},
    syntax::{Expr, Kind},
};
use codespan_reporting::{
    diagnostic::{Diagnostic, Label},
    files::SimpleFile,
    term,
};
use std::{
    collections::{BTreeMap, HashMap},
    env, fs, io,
};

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
                    id: "alunan/self_comparison",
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
                id: "alunan/self_assignment",
                message: format!("`{}` keeps its old value", &text[source.span.clone()]),
                primary: source.span.clone(),
                related: Some((destination.span.clone(), "assignment destination")),
                call: None,
            },
            Self::Stores(first, second)
                if first.array == second.array && first.index == second.index =>
            {
                Finding {
                    id: "alunan/overwritten_byte",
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
                id: "alunan/redundant_discard",
                primary: keyword.clone(),
                related: None,
                message: "this expression returns Unit. Keep the expression and remove `discard`"
                    .into(),
                call: call.clone(),
            },
            _ => return None,
        })
    }
}

fn check_policy(graph: Option<&Graph>) -> Result<(), String> {
    if env::var_os("ALUNAN_LINT_TRUST").is_some() {
        return Err("lint does not support ALUNAN_LINT_TRUST yet".into());
    }
    if let Some(graph) = graph {
        let path = graph.root.join("lints/policy.toml");
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(format!(
                    "{}: lint policies are not supported yet",
                    path.display()
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(())
}

pub fn report(graph: Option<&Graph>, units: &[Checked]) -> Result<(), String> {
    check_policy(graph)?;
    let mut warnings = BTreeMap::new();
    for unit in units {
        let files = unit.sources.diagnostic_sources().collect::<Vec<_>>();
        let visibility = &unit.program.aliases.visibility;
        for &(path, text, base) in &files {
            if visibility.root_source(&(base..base))
                && let Some(line) = text.lines().position(|line| {
                    line.trim_start().strip_prefix("//").is_some_and(|comment| {
                        comment.split_whitespace().next() == Some("lint-expect")
                    })
                })
            {
                return Err(format!(
                    "{}:{}: lint-expect is not supported yet",
                    path.display(),
                    line + 1
                ));
            }
        }
        let mut rendered_files = BTreeMap::new();
        for finding in unit
            .lints
            .iter()
            .filter_map(|fact| fact.finding(&unit.sources.text))
        {
            let i = files.partition_point(|&(_, _, start)| start <= finding.primary.start) - 1;
            let (path, text, base) = files[i];
            let path = graph
                .and_then(|g| path.strip_prefix(&g.root).ok())
                .unwrap_or(path);
            let original = |s: Span| unit.sources.original_span(i, s.start - base..s.end - base);
            let span = original(finding.primary);
            let mut diag = Diagnostic::warning()
                .with_code(finding.id)
                .with_message(&finding.message)
                .with_label(Label::primary((), span.clone()));
            if let Some((other, label)) = finding.related {
                diag = diag.with_label(Label::secondary((), original(other)).with_message(label));
            }
            if let Some(call) = finding.call {
                let call = original(call);
                if text[span.end..call.start]
                    .chars()
                    .all(|c| matches!(c, ' ' | '\t'))
                    && !text[call.clone()].contains(char::is_control)
                {
                    diag = diag.with_note(format!("suggestion: `{};`", &text[call]));
                }
            }
            let file = rendered_files
                .entry(i)
                .or_insert_with(|| SimpleFile::new(path.to_string_lossy(), text));
            let rendered = term::emit_into_string(&term::Config::default(), file, &diag)
                .map_err(|e| format!("cannot report {}: {e}", finding.id))?;
            warnings.insert(
                (path, span.start, span.end, finding.id, finding.message),
                rendered,
            );
        }
    }
    for rendered in warnings.into_values() {
        eprint!("{rendered}");
    }
    Ok(())
}

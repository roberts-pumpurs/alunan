//! Name positions in the original file. Only a module parse requests
//! this information. Field names and local bindings are never imports.
use super::{Declaration, Expr, Header, Kind, Parameter, Pattern, Span, Statement, Stmt};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Space {
    Type,
    Value,
}

#[derive(Default)]
pub struct Names {
    pub references: BTreeMap<usize, Space>,
    pub receivers: BTreeSet<usize>,
    pub blocks: BTreeMap<usize, usize>,
    locals: BTreeMap<String, Vec<(Space, Span)>>,
}

impl Names {
    pub fn local(&self, name: &str, space: Space, pos: usize) -> bool {
        self.locals.get(name).is_some_and(|ranges| {
            ranges
                .iter()
                .any(|(s, range)| *s == space && range.contains(&pos))
        })
    }

    pub fn bind(&mut self, name: &str, space: Space, range: Span) {
        self.locals
            .entry(name.to_owned())
            .or_default()
            .push((space, range));
    }

    // A name before a dot can denote a local or a type, including an
    // effect. Grouping parentheses are part of the expression span.
    pub fn receiver(&mut self, expr: &Expr) {
        if matches!(expr.kind, Kind::Name(_))
            && let Some((&pos, _)) = self.references.range(expr.span.clone()).next()
        {
            self.receivers.insert(pos);
        }
    }

    pub fn block(&mut self, range: Span, body: &[Stmt]) {
        self.blocks.insert(range.start, range.end);
        for stmt in body {
            let mut bind = |name: &str| self.bind(name, Space::Value, stmt.span.end..range.end);
            match &stmt.kind {
                Statement::LetElse(binding) => bind(binding.name()),
                Statement::Let((name, _), ..) => bind(name),
                Statement::Unpack(names, _) => names.iter().for_each(|(n, _)| bind(n)),
                Statement::Split(fields, rest, _) => {
                    for (n, _) in fields.iter().chain(rest) {
                        bind(n);
                    }
                }
                _ => {}
            }
        }
    }

    pub fn arm(&mut self, pattern: &Pattern, range: Span) {
        let mut bind = |name: &str| self.bind(name, Space::Value, range.clone());
        match pattern {
            Pattern::Binding((n, _), _) => bind(n),
            Pattern::Pair(pair) => pair.iter().for_each(|(n, _)| bind(n)),
            Pattern::Variant(_, _, args) => args.iter().for_each(|(n, _)| bind(n)),
            Pattern::Empty | Pattern::Bool(_) | Pattern::Integer(_) => {}
        }
    }

    pub fn function(&mut self, header: &Header, end: usize) {
        for p in &header.params {
            let (Parameter::Value { name, .. } | Parameter::Callback { name, .. }) = p;
            self.bind(name, Space::Value, header.span.end..end);
        }
        for g in &header.generics {
            self.bind(&g.name, Space::Type, header.span.start..end);
        }
    }

    pub fn declaration(&mut self, d: &Declaration, range: Span) {
        let mut parameter = |n: &str| self.bind(n, Space::Type, range.clone());
        match d {
            Declaration::Struct { parameters, .. }
            | Declaration::Effects { parameters, .. }
            | Declaration::Trait {
                parameter: parameters,
                ..
            } => {
                for n in parameters {
                    parameter(n);
                }
            }
            Declaration::Effect {
                parameter: Some(g), ..
            } => parameter(&g.name),
            Declaration::Alias { brand: Some(n), .. }
            | Declaration::PolicyAlias { parameter: n, .. }
            | Declaration::Impl {
                brand: Some((n, _)),
                ..
            } => parameter(n),
            Declaration::Handler {
                brands, captures, ..
            } => {
                for n in brands {
                    parameter(n);
                }
                for param in captures {
                    self.bind(&param.name, Space::Value, range.clone());
                }
            }
            _ => {}
        }
    }
}

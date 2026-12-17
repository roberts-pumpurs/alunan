use crate::{
    data::{Body, Signature, Span},
    effects::{Call, Effect, Provider},
    explicit::sources::Sources,
};
use codespan_reporting::files::line_starts;
use std::collections::BTreeSet;

impl Body {
    pub fn bound_suspends(&self, signatures: &[Signature], call: &Call) -> bool {
        signatures[call.function].needs.contains(&Effect::Suspend)
            || self.providers_suspend(signatures, &call.providers)
    }

    // Each callback or handler can bind only earlier installations in this body.
    pub fn providers_suspend(&self, signatures: &[Signature], providers: &[Provider]) -> bool {
        providers.iter().any(|provider| match *provider {
            Provider::Parameter(_) => false,
            Provider::Local(i) => self.installations[i]
                .methods
                .iter()
                .any(|call| self.bound_suspends(signatures, call)),
        })
    }
}

pub fn report(sources: &Sources, sites: Vec<Span>) -> String {
    let files = sources.diagnostic_sources().collect::<Vec<_>>();
    let (root, text, _) = files[0];
    let lines = line_starts(text).collect::<Vec<_>>();
    let position = |offset| {
        let line = lines.partition_point(|&start| start <= offset);
        (line, offset - lines[line - 1] + 1)
    };
    let mut calls = BTreeSet::new();
    for site in sites {
        let i = files.partition_point(|&(_, _, base)| base <= site.start) - 1;
        let (path, _, base) = files[i];
        if path == root {
            let span = sources.original_span(i, site.start - base..site.end - base);
            let (line, col) = position(span.start);
            let (end_line, end_col) = position(span.end);
            calls.insert([line, col, end_line, end_col]);
        }
    }
    format!("{}\n", serde_json::json!({"version": 1, "calls": calls}))
}

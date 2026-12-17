//! Check Veil's temporal verdict against the complete labelled action table.
//! A violation stays pending forever. A fair cycle either takes each required
//! action or visits a state where that action is disabled.
use super::{Graph, Set, Trace};
use petgraph::{algo::kosaraju_scc, graph::DiGraph};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Progress {
    pub predicate: String,
    formula: Formula,
    safety: Safety,
    pub weak_fair: Vec<String>,
    result: Search,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
enum Formula {
    #[serde(rename = "always eventually not pending")]
    AlwaysEventuallyClear,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
enum Safety {
    #[serde(rename = "established")]
    Established,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
enum Search {
    Exhausted { product_states: usize },
    Violation,
}

impl Progress {
    pub fn describe(&self) -> String {
        let result = match self.result {
            Search::Exhausted { product_states } => {
                format!("established ({product_states} product states)")
            }
            Search::Violation => "violated".into(),
        };
        format!(
            "always eventually not {}: {result}. Weak fairness: {:?}",
            self.predicate, self.weak_fair
        )
    }
}

impl Graph {
    pub(super) fn check_progress(&self, name: &str) -> Result<Option<Trace>, String> {
        let p = self.progress.as_ref().ok_or("missing progress search")?;
        if p.predicate != name || self.nodes.iter().any(|n| n.pending.is_none()) {
            return Err("wrong progress predicate or missing state labels".into());
        }
        let fair = p.weak_fair.iter().collect::<Set<_>>();
        let labels = self
            .nodes
            .iter()
            .flat_map(|n| n.edges.iter().map(|e| &e.label))
            .collect::<Set<_>>();
        if fair.len() != p.weak_fair.len() || !fair.is_subset(&labels) {
            return Err("duplicate or unreachable fair action".into());
        }
        let cycle = self.pending_cycle(&p.weak_fair)?;
        match (&p.result, cycle) {
            (
                Search::Exhausted {
                    product_states: 1..,
                },
                None,
            ) => Ok(None),
            (Search::Violation, Some(trace)) => Ok(Some(trace)),
            _ => Err(
                "Veil progress verdict disagrees with fair cycles in the reachable graph".into(),
            ),
        }
    }

    fn pending_cycle(&self, fair: &[String]) -> Result<Option<Trace>, String> {
        let mut graph = DiGraph::<(), ()>::new();
        let indices = self
            .nodes
            .iter()
            .map(|_| graph.add_node(()))
            .collect::<Vec<_>>();
        for (src, node) in self.nodes.iter().enumerate() {
            if node.pending == Some(true) {
                for edge in &node.edges {
                    if self.nodes[edge.destination].pending == Some(true) {
                        graph.add_edge(indices[src], indices[edge.destination], ());
                    }
                }
            }
        }
        let mut groups = kosaraju_scc(&graph)
            .into_iter()
            .map(|group| group.into_iter().map(|n| n.index()).collect::<Set<_>>())
            .collect::<Vec<_>>();
        groups.sort_by_key(|g| *g.first().unwrap());
        for group in groups {
            let start = *group.first().unwrap();
            let first = &self.nodes[start];
            if first.pending != Some(true) {
                continue;
            }
            // Only declared terminal states can have no successors. Veil
            // repeats that state forever without a model action.
            let terminal = first.edges.is_empty();
            if !terminal && group.len() == 1 && !first.edges.iter().any(|e| e.destination == start)
            {
                continue;
            }
            let Some(stops) = self.fair_stops(&group, fair) else {
                continue;
            };
            let mut labels = self.route(0, start, None)?;
            let cycle_start = labels.len();
            let mut current = start;
            for (state, edge) in stops {
                labels.extend(self.route(current, state, Some(&group))?);
                current = state;
                if let Some(i) = edge {
                    let step = &self.nodes[state].edges[i];
                    labels.push(&step.label);
                    current = step.destination;
                }
            }
            if !terminal && labels.len() == cycle_start {
                let edge = first
                    .edges
                    .iter()
                    .find(|e| group.contains(&e.destination))
                    .ok_or("missing cycle edge")?;
                labels.push(&edge.label);
                current = edge.destination;
            }
            labels.extend(self.route(current, start, Some(&group))?);
            let mut trace = self.follow(labels, None)?;
            trace.cycle_start = Some(cycle_start);
            self.validate_cycle(&trace, fair)?;
            return Ok(Some(trace));
        }
        Ok(None)
    }

    // Within a strongly connected component any finite choice of witnesses
    // can be joined into one closed walk. Enabledness uses ALL outgoing edges.
    fn fair_stops(
        &self,
        group: &Set<usize>,
        fair: &[String],
    ) -> Option<Vec<(usize, Option<usize>)>> {
        fair.iter()
            .map(|label| {
                group.iter().find_map(|&src| {
                    match self.nodes[src]
                        .edges
                        .iter()
                        .enumerate()
                        .find(|(_, e)| e.label == *label)
                    {
                        None => Some((src, None)),
                        Some((i, edge)) if group.contains(&edge.destination) => {
                            Some((src, Some(i)))
                        }
                        _ => None,
                    }
                })
            })
            .collect()
    }

    fn route(
        &self,
        from: usize,
        to: usize,
        within: Option<&Set<usize>>,
    ) -> Result<Vec<&String>, String> {
        if from == to {
            return Ok(vec![]);
        }
        let mut prev = vec![None; self.nodes.len()];
        let mut queue = VecDeque::from([from]);
        while let Some(src) = queue.pop_front() {
            for edge in &self.nodes[src].edges {
                let dest = edge.destination;
                if dest == from
                    || prev[dest].is_some()
                    || within.is_some_and(|group| !group.contains(&dest))
                {
                    continue;
                }
                prev[dest] = Some((src, &edge.label));
                if dest == to {
                    let mut path = vec![];
                    let mut current = to;
                    while let Some((parent, label)) = prev[current] {
                        path.push(label);
                        current = parent;
                    }
                    path.reverse();
                    return Ok(path);
                }
                queue.push_back(dest);
            }
        }
        Err("cannot connect progress witnesses".into())
    }

    pub(super) fn validate_cycle(&self, trace: &Trace, fair: &[String]) -> Result<(), String> {
        let start = trace.cycle_start.ok_or("missing cycle entry")?;
        let cycle = trace.steps.get(start..).ok_or("invalid cycle entry")?;
        let last = &self.nodes[trace.final_state];
        if last.pending != Some(true)
            || cycle
                .first()
                .is_some_and(|step| step.source != trace.final_state)
            || cycle.is_empty() && !last.edges.is_empty()
            || cycle
                .iter()
                .any(|s| self.nodes[s.source].pending != Some(true))
        {
            return Err("cycle must close and remain pending".into());
        }
        for label in fair {
            let enabled = |state: usize| self.nodes[state].edges.iter().any(|e| e.label == *label);
            if enabled(trace.final_state)
                && cycle
                    .iter()
                    .all(|s| enabled(s.source) && s.edge.label != *label)
            {
                return Err(format!("cycle postpones continuously enabled {label}"));
            }
        }
        Ok(())
    }
}

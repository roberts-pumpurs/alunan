//! Replay the selected trace first. For an established safety claim, also
//! exercise each reachable (source state, action) on a path to termination.
use super::{Checked, Exchange, Graph, Kind, Outcome, Report, Run, Set, StreamPlan, Trace};
use serde::Serialize;

const MAX_JOB_RUNS: usize = 512;

#[derive(Serialize, PartialEq)]
pub(super) struct PathReplay {
    trace: Trace,
    concrete: Vec<Run>,
}

impl Trace {
    pub(super) fn phases<'a>(
        &'a self,
        stream: &'a StreamPlan,
    ) -> Result<Vec<&'a Exchange>, String> {
        let mut phases = vec![&stream.setup];
        for step in &self.steps {
            phases.push(step.edge.wire.as_ref().ok_or("missing stream exchange")?);
        }
        phases.push(&stream.finish);
        Ok(phases)
    }

    fn transitions(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.steps.iter().map(|s| (s.source, s.edge.label.clone()))
    }
}

impl Graph {
    fn cover(&self, first: &Trace, stream: &StreamPlan) -> Result<Vec<Trace>, String> {
        let mut runs = stream.validate_path(&first.phases(stream)?)?;
        let mut seen: Set<_> = first.transitions().collect();
        let mut paths = Vec::new();
        // Shortest routes never include a self-loop. Target those first
        // so their prefixes and suffixes can cover other transitions.
        let edges = self
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(i, node)| node.edges.iter().map(move |edge| (i, edge)));
        let (loops, others): (Vec<_>, Vec<_>) = edges.partition(|(i, e)| *i == e.destination);
        for (src, edge) in loops.into_iter().chain(others) {
            if seen.contains(&(src, edge.label.clone())) {
                continue;
            }
            let mut labels = self.route(0, |i| i == src, None)?;
            labels.push(&edge.label);
            let finish = self
                .route(edge.destination, |i| self.nodes[i].edges.is_empty(), None)
                .map_err(|_| {
                    format!(
                        "TCP action {} at state {src} has no path to a terminal state",
                        edge.label
                    )
                })?;
            labels.extend(finish);
            let path = self.follow(labels, None)?;
            runs += stream.validate_path(&path.phases(stream)?)?;
            if runs > MAX_JOB_RUNS {
                return Err(format!(
                    "TCP transition coverage exceeds {MAX_JOB_RUNS} runs"
                ));
            }
            seen.extend(path.transitions());
            paths.push(path);
        }
        Ok(paths)
    }
}

impl Report {
    pub fn replay_tcp(&mut self, graph: &Graph, unit: &Checked, entry: usize) {
        self.evidence = Kind::Replay;
        self.replay_diagnostic = self.run_paths(graph, unit, entry).err();
    }

    fn run_paths(&mut self, graph: &Graph, unit: &Checked, entry: usize) -> Result<(), String> {
        let stream = self.stream.as_ref().ok_or("missing stream plan")?;
        let first = self.trace.as_ref().ok_or("missing replay trace")?;
        let mut requests = 0;
        let mut replay = |path: &Trace| {
            unit.program.replay_tcp(
                entry,
                &unit.sources,
                &path.phases(stream)?,
                stream,
                &mut requests,
            )
        };
        self.concrete = replay(first)?;
        if self.outcome == Outcome::Established {
            for trace in graph.cover(first, stream)? {
                let concrete = replay(&trace)?;
                self.additional_paths.push(PathReplay { trace, concrete });
            }
        }
        Ok(())
    }

    pub(super) fn runs(&self) -> impl Iterator<Item = &Run> {
        self.concrete
            .iter()
            .chain(self.additional_paths.iter().flat_map(|p| &p.concrete))
    }

    pub(super) fn emit_replays(&self) {
        if let Some(reason) = &self.replay_diagnostic {
            eprintln!("Incomplete TCP replay: {reason}");
        }
        if self.concrete.is_empty() {
            return;
        }
        let matched = self.runs().filter(|r| r.status() == 0).count();
        eprintln!(
            "TCP replay matched {matched} of {} runs across {} paths",
            self.runs().count(),
            1 + self.additional_paths.len()
        );
        let Some(first) = &self.trace else { return };
        for (path, runs) in std::iter::once((first, &self.concrete)).chain(
            self.additional_paths
                .iter()
                .map(|p| (&p.trace, &p.concrete)),
        ) {
            let mut failures = runs.iter().filter(|r| r.status() != 0).peekable();
            if failures.peek().is_some() {
                eprintln!(
                    "TCP path: {}",
                    path.steps
                        .iter()
                        .map(|s| s.edge.event.action.as_str())
                        .collect::<Vec<_>>()
                        .join(" -> ")
                );
                for run in failures {
                    run.emit();
                }
            }
        }
    }
}

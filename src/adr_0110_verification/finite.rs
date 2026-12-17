//! Replay deterministic actions against the generated Veil graph. Rebuild the
//! graph on every invocation, including when a report supplies the input path.
mod coverage;
mod progress;
mod view;
use super::{Checked, Command, Pin, Set, key, targets};
use crate::compiler::replay::{Exchange, Run, StreamPlan};
use progress::Progress;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
pub use view::Level;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    version: u8,
    property: String,
    assumptions: Vec<String>,
    bounds: Vec<String>,
    initial: String,
    nodes: Vec<Node>,
    witness: Vec<String>,
    search: Search,
    progress: Option<Progress>,
    stream: Option<StreamPlan>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
enum Search {
    Exhausted { states: usize },
    Violation { path: Vec<String> },
    Unknown,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    summary: String,
    safe: bool,
    pending: Option<bool>,
    accepted: bool,
    edges: Vec<Edge>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Edge {
    label: String,
    event: Event,
    destination: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    wire: Option<Exchange>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Event {
    actor: String,
    action: String,
    input: String,
    effect: String,
    site: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Step {
    occurrence: usize,
    source: usize,
    edge: Edge,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Trace {
    initial: String,
    steps: Vec<Step>,
    final_state: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    cycle_start: Option<usize>,
}

#[derive(Deserialize, Serialize, PartialEq, Copy, Clone)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Established,
    Violated,
    Open,
    Unknown,
    Error,
}

impl Outcome {
    fn status(self) -> (u8, &'static str) {
        match self {
            Self::Established => (0, "established"),
            Self::Violated => (1, "violated"),
            Self::Open => (1, "open"),
            Self::Unknown => (2, "unknown"),
            Self::Error => (2, "error"),
        }
    }
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Finite,
    Replay,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Report {
    version: u8,
    pub package: String,
    pub claim: String,
    subject: String,
    subject_digest: String,
    property: String,
    property_digest: String,
    dependencies: Pin,
    target: String,
    evidence: Kind,
    coverage_intent: Option<String>,
    assumptions: Vec<String>,
    bounds: Vec<String>,
    sites: Set<String>,
    outcome: Outcome,
    completed: bool,
    states: usize,
    transitions: usize,
    trace: Option<Trace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<Progress>,
    diagnostic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<StreamPlan>,
    #[serde(skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    concrete: Vec<Run>,
    #[serde(skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    additional_paths: Vec<coverage::PathReplay>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    replay_diagnostic: Option<String>,
}

impl Graph {
    fn validate(&self) -> Result<Set<String>, String> {
        if self.initial.is_empty() || self.nodes.is_empty() || self.bounds.is_empty() {
            return Err("missing initial state or model bounds".into());
        }
        let mut sites = Set::new();
        let mut seen = Set::from([0]);
        let mut work = VecDeque::from([0]);
        while let Some(index) = work.pop_front() {
            let node = &self.nodes[index];
            let mut labels = Set::new();
            for edge in &node.edges {
                let e = &edge.event;
                if edge.destination >= self.nodes.len()
                    || edge.wire.is_some() != self.stream.is_some()
                    || edge.label.is_empty()
                    || !labels.insert(&edge.label)
                    || e.actor.is_empty()
                    || e.action.is_empty()
                    || e.site.is_empty()
                    || e.effect.is_empty()
                {
                    return Err(format!("invalid or ambiguous transition at state {index}"));
                }
                if let Some(wire) = &edge.wire {
                    wire.validate()?;
                }
                sites.insert(e.site.clone());
                if seen.insert(edge.destination) {
                    work.push_back(edge.destination);
                }
            }
        }
        if seen.len() != self.nodes.len() {
            return Err("unreachable states in model record".into());
        }
        Ok(sites)
    }

    fn route(
        &self,
        from: usize,
        goal: impl Fn(usize) -> bool,
        within: Option<&Set<usize>>,
    ) -> Result<Vec<&String>, String> {
        if goal(from) {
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
                if goal(dest) {
                    let mut path = vec![];
                    let mut current = dest;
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
        Err("no path between model states".into())
    }

    fn follow<'a>(
        &self,
        labels: impl IntoIterator<Item = &'a String>,
        replay: Option<&Trace>,
    ) -> Result<Trace, String> {
        let mut state = 0;
        let mut steps = vec![];
        if replay.is_some_and(|t| t.initial != self.initial) {
            return Err("stale initial state".into());
        }
        for (index, label) in labels.into_iter().enumerate() {
            let occurrence = index + 1;
            let edge = self.nodes[state]
                .edges
                .iter()
                .find(|e| e.label == *label)
                .ok_or_else(|| format!("step {occurrence}: {label:?} disabled at state {state}"))?;
            let step = Step {
                occurrence,
                source: state,
                edge: edge.clone(),
            };
            if replay.is_some_and(|t| t.steps.get(index) != Some(&step)) {
                return Err(format!(
                    "step {occurrence}: observation mismatch for {label:?} at state {state}"
                ));
            }
            steps.push(step);
            state = edge.destination;
        }
        if replay.is_some_and(|t| t.final_state != state) {
            return Err("mismatched final state".into());
        }
        Ok(Trace {
            initial: self.initial.clone(),
            steps,
            final_state: state,
            cycle_start: None,
        })
    }
}

impl Report {
    pub fn read(path: &str) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let report: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("invalid model trace: {e}"))?;
        if report.version != 1
            || report.evidence != Kind::Finite
            || !report.completed
            || !matches!(report.outcome, Outcome::Established | Outcome::Violated)
            || report.trace.is_none()
            || report.diagnostic.is_some()
        {
            return Err("expected version 1 finite evidence with a complete trace".into());
        }
        Ok(report)
    }

    pub fn new(
        package: &str,
        claim: &str,
        pin: &Pin,
        model: &str,
        check: &str,
        program: &str,
    ) -> Self {
        let target = targets::current().name;
        let subject = format!("{model}.{check}");
        let property = pin.job.spec();
        let inputs = serde_json::to_vec(&pin.inputs).unwrap();
        Self {
            version: 1,
            package: package.into(),
            claim: claim.into(),
            subject_digest: key(&[
                subject.as_bytes(),
                pin.semantics.as_bytes(),
                target.as_bytes(),
                &inputs,
                program.as_bytes(),
            ]),
            subject,
            property: property.into(),
            property_digest: key(&[
                property.as_bytes(),
                pin.job.progress().unwrap_or("").as_bytes(),
                &inputs,
            ]),
            dependencies: pin.clone(),
            target: target.into(),
            evidence: Kind::Finite,
            coverage_intent: pin.job.root().map(str::to_owned),
            assumptions: vec![],
            bounds: vec![],
            sites: Set::new(),
            outcome: Outcome::Error,
            completed: false,
            states: 0,
            transitions: 0,
            trace: None,
            progress: None,
            diagnostic: None,
            stream: None,
            concrete: vec![],
            additional_paths: vec![],
            replay_diagnostic: None,
        }
    }

    pub fn matches(&self, prior: &Self) -> bool {
        self.package == prior.package
            && self.claim == prior.claim
            && self.target == prior.target
            && self.subject == prior.subject
            && self.subject_digest == prior.subject_digest
            && self.property == prior.property
            && self.property_digest == prior.property_digest
            && self.dependencies == prior.dependencies
            && self.coverage_intent == prior.coverage_intent
    }

    pub fn failed(&mut self, message: String) {
        self.diagnostic = Some(message);
        self.outcome = Outcome::Error;
        self.completed = false;
        self.trace = None;
    }

    pub fn check(&mut self, graph: &Graph, prior: Option<&Self>) -> Result<(), String> {
        if graph.version != 1 || graph.property != self.property {
            return Err("wrong model property or schema".into());
        }
        if self.dependencies.job.tcp() != graph.stream.is_some() {
            return Err("model stream plan and manifest TCP replay must agree".into());
        }
        if let Some(plan) = &graph.stream {
            plan.validate()?;
            self.stream = Some(plan.clone());
        }
        self.assumptions = graph.assumptions.clone();
        self.bounds = graph.bounds.clone();
        if matches!(&graph.search, Search::Unknown) {
            self.outcome = Outcome::Unknown;
            self.diagnostic = Some("Veil stopped before completing the search".into());
            return Ok(());
        }
        let progress = self.dependencies.job.progress();
        if graph.progress.is_some()
            != (progress.is_some() && matches!(graph.search, Search::Exhausted { .. }))
            || graph
                .nodes
                .iter()
                .any(|n| n.pending.is_some() != progress.is_some())
        {
            return Err("model progress search and declaration disagree".into());
        }
        self.sites = graph.validate()?;
        self.states = graph.nodes.len();
        self.transitions = graph.nodes.iter().map(|n| n.edges.len()).sum();
        let witness = graph.follow(&graph.witness, None)?;
        let (outcome, trace) = match &graph.search {
            Search::Exhausted { states } => {
                if *states != self.states || graph.nodes.iter().any(|n| !n.safe) {
                    return Err("Veil completion disagrees with the reachable graph".into());
                }
                let cycle = if let Some(predicate) = progress {
                    let cycle = graph.check_progress(predicate)?;
                    self.progress = graph.progress.clone();
                    cycle
                } else {
                    None
                };
                if let Some(cycle) = cycle {
                    (Outcome::Violated, cycle)
                } else if progress.is_some()
                    && (graph.nodes[witness.final_state].pending != Some(false)
                        || !witness
                            .steps
                            .iter()
                            .any(|s| graph.nodes[s.source].pending == Some(true)))
                {
                    self.diagnostic =
                        Some("progress requires a witness that enters and clears pending".into());
                    (Outcome::Open, witness)
                } else if graph.nodes[witness.final_state].accepted {
                    (Outcome::Established, witness)
                } else {
                    self.diagnostic = Some("safety holds but the required witness failed".into());
                    (Outcome::Open, witness)
                }
            }
            Search::Violation { path } => {
                let found = graph.follow(path, None)?;
                if graph.nodes[found.final_state].safe {
                    return Err("Veil counterexample ends in a safe state".into());
                }
                // Prefer a failing recovery scenario over a shorter violation
                // when it explains the user-visible consequence.
                (
                    Outcome::Violated,
                    if graph.nodes[witness.final_state].safe {
                        found
                    } else {
                        witness
                    },
                )
            }
            Search::Unknown => unreachable!(),
        };
        self.outcome = outcome;
        self.completed = true;
        self.trace = Some(trace);
        if let Some(old) = prior {
            let original = old.trace.as_ref().ok_or("missing replay trace")?;
            let mut path =
                graph.follow(original.steps.iter().map(|s| &s.edge.label), Some(original))?;
            path.cycle_start = original.cycle_start;
            if let Some(p) = &self.progress
                && outcome == Outcome::Violated
            {
                graph.validate_cycle(&path, &p.weak_fair)?;
            } else if path.cycle_start.is_some() {
                return Err("unexpected cycle on a finite trace".into());
            }
            if !self.matches(old)
                || old.progress != self.progress
                || old.stream != self.stream
                || old.assumptions != self.assumptions
                || old.bounds != self.bounds
                || old.sites != self.sites
                || old.states != self.states
                || old.transitions != self.transitions
                || old.outcome != outcome
                || (outcome == Outcome::Violated
                    && self.progress.is_none()
                    && graph.nodes[path.final_state].safe)
                || (outcome == Outcome::Established && self.trace.as_ref() != Some(&path))
            {
                return Err("trace does not reproduce the recorded model result".into());
            }
            self.evidence = Kind::Replay;
            self.trace = Some(path);
        }
        if let Some(stream) = &self.stream {
            stream.validate_path(&self.trace.as_ref().unwrap().phases(stream)?)?;
        }
        Ok(())
    }

    pub fn completed(&self) -> bool {
        self.completed
    }
    pub fn status(&self) -> u8 {
        if self.replay_diagnostic.is_some() {
            return 2;
        }
        self.runs()
            .map(Run::status)
            .fold(self.outcome.status().0, u8::max)
    }

    pub fn emit(&self, command: Command<'_>, json: bool) -> Result<u8, String> {
        let (_, outcome) = self.outcome.status();
        let code = self.status();
        if json {
            println!(
                "{}",
                serde_json::to_string(self).map_err(|e| e.to_string())?
            );
        } else if command != Command::Required || code != 0 {
            let task = if matches!(command, Command::Replay(_)) && self.evidence == Kind::Replay {
                "replayed"
            } else {
                "finite model"
            };
            eprintln!(
                "{}::{} {outcome} on {task} {} for {} ({} states, {} transitions)",
                self.package,
                self.claim,
                self.subject,
                self.dependencies
                    .job
                    .progress()
                    .filter(|_| self.progress.is_some())
                    .unwrap_or(&self.property),
                self.states,
                self.transitions
            );
            if let Some(progress) = &self.progress {
                eprintln!(
                    "Safety {} established. Progress {}",
                    self.property,
                    progress.describe()
                );
            }
            if let Some(msg) = &self.diagnostic {
                eprintln!("{msg}");
            }
            if let Some(root) = &self.coverage_intent {
                eprintln!("Coverage intent {root}. No implementation proof.");
            }
            self.emit_replays();
            if matches!(command, Command::Explain(_)) {
                println!(
                    "model {}\nproperty {}\nbounds {}\nassumptions {}",
                    self.subject_digest,
                    self.property_digest,
                    self.bounds.join(", "),
                    self.assumptions.join(", ")
                );
            }
            if command != Command::Required
                && let Some(trace) = &self.trace
            {
                if let Some(start) = trace.cycle_start {
                    println!("Repeat from state after {start} steps");
                }
                for step in &trace.steps {
                    let e = &step.edge.event;
                    println!(
                        "{}  {} {} {} -> {}  [{}]",
                        step.occurrence, e.actor, e.action, e.input, e.effect, e.site
                    );
                }
            }
        }
        Ok(code)
    }
}

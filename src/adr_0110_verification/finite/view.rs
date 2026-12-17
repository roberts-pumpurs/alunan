use super::{Edge, Graph, Report};
use serde::Serialize;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Protocol,
    Trace,
}

#[derive(Serialize)]
struct State<'a> {
    id: usize,
    state: usize,
    summary: &'a str,
    safe: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending: Option<bool>,
    terminal: bool,
    accepted: bool,
}

#[derive(Serialize)]
struct Transition<'a> {
    from: usize,
    to: usize,
    occurrence: Option<usize>,
    link: &'static str,
    #[serde(flatten)]
    edge: &'a Edge,
}

#[derive(Serialize)]
struct View<'a> {
    version: u8,
    level: Level,
    evidence: &'a Report,
    truncated: bool,
    nodes: Vec<State<'a>>,
    edges: Vec<Transition<'a>>,
}

// Mermaid treats punctuation inside labels as syntax in several contexts.
// Keep only a small readable alphabet and encode the remaining characters.
fn label(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || " ._:/,-".contains(c) {
            result.push(c);
        } else if c.is_control() {
            result.push(' ');
        } else {
            write!(result, "#{};", c as u32).unwrap();
        }
    }
    result
}

impl View<'_> {
    fn mermaid(&self) -> String {
        let r = self.evidence;
        let scope = match self.level {
            Level::Protocol => "all reachable transitions",
            Level::Trace => "one model trace",
        };
        let mut text = String::from("flowchart TD\n");
        writeln!(
            text,
            "  scope[\"{}\"]",
            label(&format!(
                "{}::{} / {} / {} / {} / {} / complete, unlinked to implementation",
                r.package,
                r.claim,
                r.subject,
                r.progress.as_ref().map_or(&r.property, |p| &p.predicate),
                r.outcome.status().1,
                scope
            ))
        )
        .unwrap();
        writeln!(
            text,
            "  bounds[\"{}\"]",
            label(&format!("Bounds: {}", r.bounds.join(", ")))
        )
        .unwrap();
        writeln!(
            text,
            "  assumptions[\"{}\"]",
            label(&format!("Assumptions: {}", r.assumptions.join(", ")))
        )
        .unwrap();
        if let Some(progress) = &r.progress {
            writeln!(text, "  progress[\"{}\"]", label(&progress.describe())).unwrap();
        }
        for n in &self.nodes {
            let mut tags = vec![];
            if n.id == 0 {
                tags.push("initial");
            }
            if n.terminal {
                tags.push("terminal");
            }
            if !n.safe {
                tags.push("violation");
            }
            if n.pending == Some(true) {
                tags.push("pending");
            }
            if n.accepted {
                tags.push("witness accepted");
            }
            let name = format!("state {} {}", n.state, tags.join(", "));
            writeln!(text, "  n{}[\"{}\"]", n.id, name.trim()).unwrap();
        }
        for t in &self.edges {
            let e = &t.edge.event;
            let number = t.occurrence.map_or(String::new(), |n| format!("{n}. "));
            let detail = format!(
                "{number}{} {} {} / {} / {}",
                e.actor, e.action, e.input, e.effect, e.site
            );
            writeln!(text, "  n{} -->|\"{}\"| n{}", t.from, label(&detail), t.to).unwrap();
        }
        if self.level == Level::Trace
            && let Some(trace) = &r.trace
            && let Some(start) = trace.cycle_start
        {
            writeln!(text, "  n{} -. repeat .-> n{start}", trace.steps.len()).unwrap();
        }
        text
    }
}

impl Graph {
    pub fn render(&self, report: &Report, level: Level, json: bool) -> Result<String, String> {
        let mut view = View {
            version: 1,
            level,
            evidence: report,
            truncated: false,
            nodes: vec![],
            edges: vec![],
        };
        let state = |id: usize, index: usize| {
            let n = &self.nodes[index];
            State {
                id,
                state: index,
                summary: &n.summary,
                safe: n.safe,
                pending: n.pending,
                terminal: n.edges.is_empty(),
                accepted: n.accepted,
            }
        };
        match level {
            Level::Protocol => {
                for (id, n) in self.nodes.iter().enumerate() {
                    view.nodes.push(state(id, id));
                    for edge in &n.edges {
                        view.edges.push(Transition {
                            from: id,
                            to: edge.destination,
                            occurrence: None,
                            link: "unlinked",
                            edge,
                        });
                    }
                }
            }
            Level::Trace => {
                let trace = report.trace.as_ref().ok_or("no trace for this model")?;
                view.nodes.push(state(0, 0));
                for s in &trace.steps {
                    let id = s.occurrence;
                    view.nodes.push(state(id, s.edge.destination));
                    view.edges.push(Transition {
                        from: id - 1,
                        to: id,
                        occurrence: Some(id),
                        link: "unlinked",
                        edge: &s.edge,
                    });
                }
            }
        }
        if json {
            serde_json::to_string(&view).map_err(|e| e.to_string())
        } else {
            Ok(view.mermaid())
        }
    }
}

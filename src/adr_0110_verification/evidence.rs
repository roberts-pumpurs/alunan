use super::{Evidence, Job, Map, Outcome, Set, runner::Kind};
use serde::Serialize;
use std::fmt::Write;

// Mermaid treats punctuation inside labels as syntax in several contexts.
// Keep only a small readable alphabet and encode the remaining characters.
pub(super) fn label(text: &str) -> String {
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

#[derive(Serialize)]
struct Node {
    id: String,
    kind: String,
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    statement: Option<String>,
}

#[derive(Clone, Copy, Serialize, Ord, PartialOrd, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Link {
    Proved,
    Conditional,
    Unlinked,
}

use Link::*;

impl Link {
    fn label(self) -> &'static str {
        match self {
            Proved => "proved",
            Conditional => "conditional",
            Unlinked => "unlinked",
        }
    }
}

#[derive(Serialize, Ord, PartialOrd, Eq, PartialEq)]
struct Relation {
    from: String,
    to: String,
    relation: &'static str,
    link: Link,
}

#[derive(Default)]
pub(super) struct Diagram {
    nodes: Map<String, Node>,
    edges: Map<Relation, Set<(String, String)>>,
}

#[derive(Serialize)]
struct Edge<'a> {
    #[serde(flatten)]
    relation: &'a Relation,
    #[serde(skip_serializing_if = "Set::is_empty")]
    references: &'a Set<(String, String)>,
}

#[derive(Serialize)]
struct View<'a, T> {
    version: u8,
    level: &'static str,
    evidence: &'a T,
    truncated: bool,
    nodes: Vec<&'a Node>,
    edges: Vec<Edge<'a>>,
}

impl Diagram {
    pub(super) fn node(&mut self, kind: &str, id: &str, label: &str) -> String {
        let id = format!("{kind}:{id}");
        self.nodes.entry(id.clone()).or_insert_with(|| Node {
            id: id.clone(),
            kind: kind.into(),
            label: label.into(),
            module: None,
            statement: None,
        });
        id
    }

    pub(super) fn edge(
        &mut self,
        from: &str,
        to: &str,
        relation: &'static str,
        link: Link,
    ) -> &mut Set<(String, String)> {
        self.edges
            .entry(Relation {
                from: from.into(),
                to: to.into(),
                relation,
                link,
            })
            .or_default()
    }

    pub(super) fn emit<T: Serialize>(&self, evidence: &T, json: bool) -> Result<(), String> {
        if json {
            let view = View {
                version: 1,
                level: "evidence",
                evidence,
                truncated: false,
                nodes: self.nodes.values().collect(),
                edges: self
                    .edges
                    .iter()
                    .map(|(relation, references)| Edge {
                        relation,
                        references,
                    })
                    .collect(),
            };
            println!(
                "{}",
                serde_json::to_string(&view).map_err(|e| e.to_string())?
            );
        } else {
            print!("{}", self.mermaid());
        }
        Ok(())
    }

    pub(super) fn mermaid(&self) -> String {
        let mut text = String::from("flowchart TD\n");
        let mut ids = Map::new();
        for (i, n) in self.nodes.values().enumerate() {
            ids.insert(&n.id, i);
            writeln!(text, "  n{i}[\"{}: {}\"]", label(&n.kind), label(&n.label)).unwrap();
        }
        for edge in self.edges.keys() {
            writeln!(
                text,
                "  n{} -->|\"{} / {}\"| n{}",
                ids[&edge.from],
                edge.relation,
                edge.link.label(),
                ids[&edge.to]
            )
            .unwrap();
        }
        text
    }
}

impl Evidence<'_> {
    pub(super) fn graph(&self, outcome: &str) -> Diagram {
        let mut g = Diagram::default();
        let name = format!("{}::{}", self.package, self.claim);
        let claim = g.node(
            "claim",
            &name,
            &format!("{name} / {outcome} / checked IR only / {}", self.target),
        );
        let subject = g.node("subject", &self.subject_digest, self.subject);
        let Outcome::Established { audit } = &self.outcome else {
            let Job::Lean { proof, .. } = &self.dependencies.job else {
                unreachable!()
            };
            let spec = g.node("specification", self.property, self.property);
            let missing = g.node("missing proof", proof, proof);
            g.edge(&claim, &subject, "subject", Unlinked);
            g.edge(&claim, &spec, "specification", Unlinked);
            g.edge(&claim, &missing, "requires", Unlinked);
            return g;
        };

        let mut local = Map::new();
        for d in &audit.declarations {
            let id = g.node(d.kind.label(), &d.name, &d.name);
            let n = g.nodes.get_mut(&id).unwrap();
            n.module = Some(d.module.clone());
            n.statement = Some(d.statement.clone());
            local.insert(d.name.as_str(), id);
        }
        g.edge(&claim, &subject, "subject", Proved);
        g.edge(&claim, &local[self.property], "specification", Proved);
        g.edge(&claim, &local[audit.theorem.as_str()], "proof", Proved);
        for d in &audit.declarations {
            let from = &local[d.name.as_str()];
            for ax in &d.axioms {
                let to = g.node("axiom", ax, ax);
                g.edge(from, &to, "transitive axiom", Conditional);
            }
            let body = match d.kind {
                Kind::Theorem => "proof",
                Kind::Inductive => "constructor",
                Kind::Recursor => "inductive",
                Kind::Definition | Kind::Constructor => "definition",
            };
            for (relation, refs) in [("signature", &d.signature), (body, &d.body)] {
                for (name, module) in refs {
                    if let Some(to) = local.get(name.as_str()) {
                        g.edge(from, to, relation, Proved);
                    } else {
                        let to = match module.as_str() {
                            "Subject" => subject.clone(),
                            "Alunan" => g.node("boundary", "Alunan", "Alunan semantics"),
                            _ => g.node("boundary", "Lean", "Lean library"),
                        };
                        g.edge(from, &to, relation, Proved)
                            .insert((name.clone(), module.clone()));
                    }
                }
            }
        }
        g
    }
}

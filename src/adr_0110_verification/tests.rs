use super::*;

const GRAPH: &str = r#"{
    "version": 1,
    "property": "Fragments.sameType",
    "assumptions": ["valid frames"],
    "bounds": ["one message"],
    "initial": "idle",
    "nodes": [
        {"summary":"idle", "safe":true, "accepted":false, "edges":[
            {"label":"text", "event":{"actor":"peer", "action":"StartText", "input":"",
            "effect":"start text", "site":"Fragments.lean::action StartText"}, "destination":1}
        ]},
        {"summary":"text", "safe":true, "accepted":true, "edges":[]}
    ],
    "witness":["text"],
    "search":{"kind":"exhausted", "states":2}
}"#;

fn record(graph: &str, prior: Option<&finite::Report>) -> Result<finite::Report, String> {
    let mut job: Job = toml::from_str("kind='veil'\nmodel='FragmentCases'\ncheck='interleaved'\nproject='model'\nspec='Fragments.sameType'").unwrap();
    if let Job::Veil { progress, .. } = &mut job
        && graph.contains("\"progress\"")
    {
        *progress = Some("Fragments.pending".into());
    }
    let pin = Project {
        files: Map::new(),
        libraries: Default::default(),
    }
    .pin(
        &job,
        &Tools {
            root: PathBuf::new(),
            digest: "tools".into(),
        },
    );
    let mut report = finite::Report::new(
        "websocket",
        "fragments",
        &pin,
        "FragmentCases",
        "interleaved",
        "",
    );
    report.check(
        &serde_json::from_str(graph).map_err(|e| e.to_string())?,
        prior,
    )?;
    Ok(report)
}

#[test]
fn an_exhausted_search_must_agree_with_the_transition_table() {
    for data in [
        GRAPH.replace("\"states\":2", "\"states\":3"),
        GRAPH.replace("\"safe\":true", "\"safe\":false"),
        GRAPH.replace("\"destination\":1", "\"destination\":0"),
        GRAPH.replace("\"destination\":1", "\"destination\":2"),
        GRAPH.replace("Fragments.sameType", "Fragments.finished"),
        GRAPH.replace("\"version\": 1", "\"version\": 2"),
        GRAPH.replace("exhausted", "unrecognized"),
    ] {
        assert!(record(&data, None).is_err(), "{data}");
    }
}

#[test]
fn replay_compares_observations_even_if_the_state_sequence_matches() {
    let old = record(GRAPH, None).unwrap();
    assert_eq!(record(GRAPH, Some(&old)).unwrap().status(), 0);
    for changed in ["peer", "start text", "Fragments.lean::action StartText"] {
        let error = record(&GRAPH.replace(changed, "different"), Some(&old))
            .err()
            .unwrap();
        assert!(error.contains("step 1: observation mismatch"), "{error}");
    }
}

#[test]
fn stream_faults_require_an_operation_and_an_unambiguous_reply() {
    use crate::compiler::replay::Exchange;

    let validate = |faults: &str| {
        let wire: Exchange = serde_json::from_str(&format!(
            r#"{{"input":[1,2],"output":[3],"interruptions":[{faults}]}}"#
        ))
        .unwrap();
        wire.validate()
    };
    let cancel = r#"{"stop":"cancelRead","after":1,"reply":[5]}"#;
    assert!(validate(cancel).is_ok());
    for invalid in [
        cancel.replace("after\":1", "after\":2"),
        format!("{cancel},{}", cancel.replace("[5]", "[]")),
        r#"{"stop":"timeoutWrite","after":0,"reply":[6]}"#.into(),
        r#"{"stop":"writeZero","after":1,"reply":[]}"#.into(),
    ] {
        assert!(validate(&invalid).is_err(), "{invalid}");
    }
}

#[test]
fn stream_budget_counts_every_occurrence_and_schedule() {
    use crate::compiler::replay::{Exchange, StreamPlan};

    let plan: StreamPlan = serde_json::from_str(
        r#"{
        "setup":{"input":[],"output":[],"interruptions":[]},
        "finish":{"input":[],"output":[],"interruptions":[]},
        "schedules":[{"read":1,"write":1},{"read":2,"write":1}]
    }"#,
    )
    .unwrap();
    let step: Exchange = serde_json::from_str(
        r#"{
        "input":[1],"output":[],"interruptions":[{"stop":"eof","after":0,"reply":[]}]
    }"#,
    )
    .unwrap();
    plan.validate().unwrap();
    step.validate().unwrap();
    assert!(plan.validate_path(&[&step; 31]).is_ok());
    assert!(plan.validate_path(&[&step; 32]).is_err());
}

fn progress_graph(second_exit: bool) -> String {
    // At A and B, both turn and tick are always enabled. Finish can be
    // postponed under weak fairness only if B sometimes disables it.
    let edge = |label, dest| {
        format!(
            r#"{{"label":"{label}","destination":{dest},
        "event":{{"actor":"worker","action":"{label}","site":"worker","input":"","effect":"{label}"}}}}"#
        )
    };
    let edges = |dest, exit| {
        let mut edges = vec![edge("turn", dest), edge("tick", 0)];
        if exit {
            edges.push(edge("finish", 2));
        }
        edges.join(",")
    };
    format!(
        r#"{{
        "version":1,"property":"Fragments.sameType","assumptions":[],"bounds":["one worker"],
        "initial":"A","nodes":[
            {{"summary":"A","safe":true,"accepted":false,"pending":true,"edges":[{}]}},
            {{"summary":"B","safe":true,"accepted":false,"pending":true,"edges":[{}]}},
            {{"summary":"done","safe":true,"accepted":true,"pending":false,"edges":[]}}
        ],
        "witness":["finish"],"search":{{"kind":"exhausted","states":3}},
        "progress":{{"predicate":"Fragments.pending","formula":"always eventually not pending",
            "safety":"established","weak_fair":["turn","tick","finish"],"result":{{"kind":"violation"}}}}
    }}"#,
        edges(1, true),
        edges(0, second_exit)
    )
}

#[test]
fn replay_requires_a_fair_closed_walk_through_pending_states() {
    let graph = progress_graph(false);
    let violation = record(&graph, None).unwrap();
    assert_eq!(record(&graph, Some(&violation)).unwrap().status(), 1);
    // Without tick as a premise the generated cycle can just turn twice.
    // Present that cycle under the full premises and require replay to reject it.
    let weak = graph.replace("\"tick\",\"finish\"", "\"finish\"");
    let other = record(&weak, None).unwrap();
    let error = record(&graph, Some(&other)).err().unwrap();
    assert!(
        error.contains("postpones continuously enabled tick"),
        "{error}"
    );
    for labels in ["turn", "missing"] {
        let bad = graph.replace("\"tick\",\"finish\"", &format!("\"{labels}\",\"finish\""));
        assert!(record(&bad, None).err().unwrap().contains("fair action"));
    }
}

#[test]
fn a_continuously_enabled_exit_rules_out_the_claimed_cycle() {
    let graph = progress_graph(true);
    assert!(record(&graph, None).err().unwrap().contains("disagrees"));
    let safe = graph.replace("\"violation\"", "\"exhausted\",\"product_states\":5");
    assert_eq!(record(&safe, None).unwrap().status(), 0);
    // Terminal states repeat forever. Leaving an obligation there fails.
    let pending = graph.replace("\"pending\":false", "\"pending\":true");
    let violation = record(&pending, None).unwrap();
    assert_eq!(record(&pending, Some(&violation)).unwrap().status(), 1);
    let drawing = violation.graph().mermaid();
    assert!(drawing.contains("terminal state: 2 repeats forever"));
    assert!(drawing.contains("cycle entry / conditional"));
}

#[test]
fn evidence_labels_cannot_add_mermaid_edges() {
    let source = GRAPH.replace("valid frames", r#"frames\"] --> hidden\nclick hidden"#);
    let diagram = record(&source, None).unwrap().graph().mermaid();
    assert!(diagram.contains("frames#34;#93; --#62; hidden click hidden"));
    assert!(!diagram.contains("] --> hidden"));
    assert!(!diagram.contains("\nclick"));
}

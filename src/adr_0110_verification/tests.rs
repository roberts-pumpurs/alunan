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
    let job: Job = toml::from_str("kind='veil'\nmodel='FragmentCases'\ncheck='interleaved'\nproject='model'\nspec='Fragments.sameType'").unwrap();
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

pub struct Case {
    pub source: &'static str,
    pub outcomes: Vec<(String, u8, String)>,
}
pub const RECORD_GRANTS: &str = include_str!("../programs/record-grants.alu");

pub fn cases() -> [Case; 5] {
    [
        Case {
            source: RECORD_GRANTS,
            outcomes: transfers(),
        },
        Case {
            source: include_str!("../programs/grant-transfer.alu"),
            outcomes: transfers(),
        },
        Case {
            source: include_str!("../programs/grant-pair.alu"),
            outcomes: vec![
                (String::new(), 0, "12ABba".to_owned()),
                ("1".into(), 1, "1".into()),
                ("2".into(), 1, "12a".into()),
                ("A".into(), 2, "12Aba".into()),
                ("B".into(), 2, "12ABba".into()),
                ("a".into(), 3, "12ABba".into()),
                ("b".into(), 3, "12ABba".into()),
            ],
        },
        Case {
            source: include_str!("../programs/grant-loop.alu"),
            outcomes: vec![
                (String::new(), 0, format!("1{}a", "A".repeat(100))),
                ("A".into(), 2, "1Aa".into()),
            ],
        },
        Case {
            source: include_str!("../programs/grant-handler.alu"),
            outcomes: vec![
                (String::new(), 0, "1Aa".into()),
                ("A".into(), 2, "1Aa".into()),
                ("a".into(), 3, "1Aa".into()),
            ],
        },
    ]
}

// Digits identify opens, capitals identify appends and lowercase letters
// identify closes. Each failure string names the operations that fail.
fn transfers() -> Vec<(String, u8, String)> {
    let mut cases = vec![
        ("1".into(), 1, "1".into()),
        ("2".into(), 1, "12a".into()),
        ("2a".into(), 3, "12a".into()),
    ];
    // Both sends must run. The second file goes first and its error
    // takes precedence, even if the first file also fails.
    for (a, first) in [("", 0), ("A", 2), ("a", 3), ("Aa", 4)] {
        for (b, second) in [("", 0), ("B", 2), ("b", 3), ("Bb", 4)] {
            let status = if second == 0 { first } else { second };
            cases.push((format!("{a}{b}"), status, "12BbAa".into()));
        }
    }
    cases
}

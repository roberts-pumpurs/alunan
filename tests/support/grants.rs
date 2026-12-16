pub struct Case {
    pub source: &'static str,
    pub outcomes: Vec<(char, u8, String)>,
}
pub fn cases() -> [Case; 3] {
    [
        Case {
            source: include_str!("../programs/grant-pair.alu"),
            outcomes: vec![
                ('-', 0, "12ABba".to_owned()),
                ('1', 1, "1".into()),
                ('2', 1, "12a".into()),
                ('A', 2, "12Aba".into()),
                ('B', 2, "12ABba".into()),
                ('a', 3, "12ABba".into()),
                ('b', 3, "12ABba".into()),
            ],
        },
        Case {
            source: include_str!("../programs/grant-loop.alu"),
            outcomes: vec![
                ('-', 0, format!("1{}a", "A".repeat(100))),
                ('A', 2, "1Aa".into()),
            ],
        },
        Case {
            source: include_str!("../programs/grant-handler.alu"),
            outcomes: vec![
                ('-', 0, "1Aa".into()),
                ('A', 2, "1Aa".into()),
                ('a', 3, "1Aa".into()),
            ],
        },
    ]
}

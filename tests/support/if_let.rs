pub fn attempts() -> impl Iterator<Item = String> {
    let source = include_str!("../programs/else-if-attempt.alu");
    let (before, checks) = source.split_once("if args.len() == 2").unwrap();
    let (_, after) = checks.split_once("else { Ok(4) }").unwrap();
    let guard = r#"getByte(b"abc", args.len())? == byte"#;
    let branches = [
        format!("if let Ok(byte) = &probe && {guard} {{ Ok(0) }} else {{ Ok(1) }}"),
        format!(
            "match &probe {{ Ok(byte) => {{ if {guard} {{ Ok(0) }} else {{ Ok(1) }} }}, Err(_) => Ok(1) }}"
        ),
    ];
    branches.into_iter().flat_map(move |branch| {
        [r#"getByte(b"c", 0)"#, r#"getByte(b"c", 1)"#].map(|first| {
            format!(
                r#"{before}let probe = if args.len() == 1 {{ {first} }} else {{ getByte(b"c", 0) }};
        {branch}{after}"#
            )
        })
    })
}

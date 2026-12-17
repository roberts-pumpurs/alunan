pub fn send() -> String {
    let source = include_str!("../programs/match-block.alu");
    let (before, arms) = source.split_once("match prepare(alloc) {").unwrap();
    let (_, success) = arms.split_once("Ok(data) => {").unwrap();
    let (body, _) = success.split_once("},\n            Err(e)").unwrap();
    let (_, after) = arms.split_once("};\n        i += 1;").unwrap();
    format!(
        "{before}let Ok(data) = prepare(alloc) else {{ return Err(OutOfMemory); }};{body}i += 1;{after}"
    )
}

pub fn attempt() -> String {
    let source = include_str!("../programs/errdefer.alu");
    let (before, checks) = source.split_once("if count == 1").unwrap();
    let (_, after) = checks.split_once("Buffer.free(move part, alloc);").unwrap();
    format!(
        r#"{before}let Ok(byte) = getByte(b"abc", index(count)?) else {{ return Err(BoundsError); }};
        Buffer.free(move part, alloc);{after}
fn index(count: usize) -> Result<usize, BoundsError> {{
    if count == 1 {{ return Err(BoundsError); }}
    Ok(count)
}}"#
    )
}

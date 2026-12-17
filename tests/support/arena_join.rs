pub const SOURCE: &str = include_str!("../programs/arena-join.alu");

// Index by the owner whose arena cannot fit the two-byte replacement.
pub fn programs() -> [String; 2] {
    [
        SOURCE.to_owned(),
        SOURCE
            .replace("first = Arena.fixed(2)", "first = Arena.fixed(3)")
            .replace("second = Arena.fixed(3)", "second = Arena.fixed(2)"),
    ]
}

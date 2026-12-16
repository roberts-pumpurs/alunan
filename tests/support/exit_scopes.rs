pub const SOURCE: &str = include_str!("../programs/handler-cleanup.alu");

pub fn programs() -> [String; 2] {
    [
        SOURCE.to_owned(),
        SOURCE
            .replace(
                "defer Buffer.free(move inner",
                "errdefer Buffer.free(move inner",
            )
            .replace(
                "discard (move checked)??;",
                "discard (move checked)??; Buffer.free(move inner, alloc);",
            ),
    ]
}

// Each host inserts a line starting with '-' at the instant of release.
// The two ordinary writes happen after the attempt and before main exits.
pub const RUNS: [(Option<u8>, &str); 4] = [
    (Some(1), "-ii\noo\nX\n-oo\n"),
    (Some(2), "-ii\noo\nX\n-oo\n"),
    (Some(0), "-ii\noo\nX\n-oo\n"),
    (None, ""),
];

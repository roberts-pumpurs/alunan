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
pub type Run = (Option<u8>, &'static str, usize);

pub const RUNS: [Run; 4] = [
    (Some(1), "-ii\noo\nX\n-oo\n", 2),
    (Some(2), "-ii\noo\nX\n-oo\n", 2),
    (Some(0), "-ii\noo\nX\n-oo\n", 2),
    (None, "", 2),
];

pub const CURSOR: &str = include_str!("../programs/fallible-cursor.alu");
pub const CURSOR_RUNS: [Run; 3] = [
    (Some(1), "-ii\ncancelled\n-oo\n", 2),
    (Some(0), "end\n-oo\n", 1),
    (Some(2), "-ii\nbody\n-oo\n", 2),
];

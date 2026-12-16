pub const SOURCE: &str = include_str!("../programs/handoff-file.alu");

// Guest argument count including argv[0], injected failure, host operations.
// Only the denied open returns normally. All other paths abort.
pub const CASES: [(usize, u8, &str); 7] = [
    (1, 0, "oc"),
    (1, 3, "oc"),
    (2, 0, "o"),
    (2, 3, "o"),
    (3, 0, "oc"),
    (3, 3, "oc"),
    (3, 1, "o"),
];

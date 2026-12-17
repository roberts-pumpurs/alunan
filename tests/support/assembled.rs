pub const SOURCE: &str = include_str!("../programs/assembled-path.alu");

// The host grants only api/today.log. The buffer holds exactly 16 bytes.
pub const CASES: &[(&str, &str, usize, u8, &str)] = &[
    ("api", "today", 2, 0, "oc"),
    ("api", "tomorrow", 2, 3, "o"),
    ("api", "tomorrowX", 2, 2, ""),
    ("", "today", 1, 1, ""),
    (".api", "today", 1, 1, ""),
    ("a/pi", "today", 1, 1, ""),
    ("api", "", 2, 1, ""),
    ("api", "../x", 2, 1, ""),
    ("api", "to/day", 2, 1, ""),
];

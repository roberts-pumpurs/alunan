#![no_std]

/// # Safety
/// Both pointers must address readable, immutable byte ranges of the
/// supplied lengths for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn matches(line: *const u8, n: usize, pattern: *const u8, m: usize) -> u32 {
    if m > n {
        return 0;
    }
    let mut start = 0;
    while start <= n - m {
        let mut i = 0;
        // start <= n - m and i < m imply start + i < n.
        while i < m && unsafe { *line.add(start + i) == *pattern.add(i) } {
            i += 1;
        }
        if i == m {
            return 1;
        }
        start += 1;
    }
    0
}

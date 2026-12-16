#![no_std]

extern crate alloc;
use alloc::vec::Vec;

const EMPTY: u32 = 1;
const NO_SPACE: u32 = 2;

/// Return the lower median without reordering the caller's samples.
pub fn median(samples: &[u8]) -> Result<u32, u32> {
    if samples.is_empty() {
        return Err(EMPTY);
    }
    let mut sorted = Vec::new();
    sorted
        .try_reserve_exact(samples.len())
        .map_err(|_| NO_SPACE)?;
    sorted.extend_from_slice(samples);
    let middle = (sorted.len() - 1) / 2;
    let (_, value, _) = sorted.select_nth_unstable(middle);
    Ok(u32::from(*value))
}

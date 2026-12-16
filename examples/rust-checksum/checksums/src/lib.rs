#![no_std]

mod sum {
    pub fn hash(bytes: &[u8]) -> u32 {
        bytes
            .iter()
            .fold(0u32, |sum, &byte| sum.wrapping_add(u32::from(byte)))
    }
}

#[cfg(feature = "digest")]
pub use sum::hash as digest;

/// Include the byte that stops the visit in the returned prefix sum.
#[cfg(feature = "digest")]
pub fn visit(bytes: &[u8], mut emit: impl FnMut(u32) -> bool) -> u32 {
    let mut total = 0u32;
    for &byte in bytes {
        let value = u32::from(byte);
        total = total.wrapping_add(value);
        if !emit(value) {
            break;
        }
    }
    total
}

/// A callback error stops the scan. The error belongs to the caller
/// again once visit has returned and released its borrow.
#[cfg(feature = "digest")]
pub fn try_visit(bytes: &[u8], mut emit: impl FnMut(u32) -> Result<bool, u32>) -> Result<u32, u32> {
    let mut failure = None;
    let sum = visit(bytes, |value| match emit(value) {
        Ok(more) => more,
        Err(code) => {
            failure = Some(code);
            false
        }
    });
    match failure {
        Some(code) => Err(code),
        None => Ok(sum),
    }
}

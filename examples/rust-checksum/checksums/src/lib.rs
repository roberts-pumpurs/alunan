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

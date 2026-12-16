#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};

static DROPS: AtomicU32 = AtomicU32::new(0);

pub struct Checksum(u32);
pub type Running = Checksum;

impl Drop for Checksum {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn start(bytes: &[u8]) -> Result<Checksum, u32> {
    if bytes.is_empty() {
        return Err(1);
    }
    let mut sum = Checksum(0);
    update(&mut sum, bytes);
    Ok(sum)
}

pub fn update(sum: &mut Running, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        sum.0 = sum.0.wrapping_add(u32::from(byte));
    }
    sum.0
}

pub fn current(sum: &Checksum) -> u32 {
    sum.0
}

pub fn finish(sum: Checksum) -> Result<u32, u32> {
    if sum.0 == 0 {
        Err(2)
    } else {
        Ok(sum.0)
    }
}

pub fn fresh() -> Checksum {
    Checksum(0)
}

pub fn drops() -> u32 {
    DROPS.load(Ordering::Relaxed)
}

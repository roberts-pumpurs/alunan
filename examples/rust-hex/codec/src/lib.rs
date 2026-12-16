#![no_std]

fn digit(byte: u8, offset: u32) -> Result<u8, u32> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(offset),
    }
}

/// Return the decoded length or the first invalid input offset.
/// A missing low digit has offset len. Complete pairs stay decoded on error.
pub fn decode(bytes: &mut [u8]) -> Result<u32, u32> {
    let len = u32::try_from(bytes.len()).map_err(|_| u32::MAX)?;
    for pair in 0..len / 2 {
        let i = pair * 2;
        let high = digit(bytes[i as usize], i)?;
        let low = digit(bytes[i as usize + 1], i + 1)?;
        bytes[pair as usize] = high << 4 | low;
    }
    if len % 2 == 0 {
        Ok(len / 2)
    } else {
        Err(len)
    }
}

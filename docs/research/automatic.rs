extern crate flux_core;

#[flux::spec(fn(u8) -> u8{v: v <= 100})]
pub fn clamp(x: u8) -> u8 {
    if x > 100 { 100 } else { x }
}

#[flux::spec(fn(x: u8{x <= 100}) -> u8{v: v <= 100})]
pub fn half(x: u8) -> u8 {
    x / 2
}

#[flux::spec(fn(&[u8][@n], i: usize{i < n}) -> u8)]
pub fn at(bytes: &[u8], i: usize) -> u8 {
    bytes[i]
}

pub fn guarded(bytes: &[u8], i: usize) -> u8 {
    if i < bytes.len() { at(bytes, i) } else { 0 }
}

// The count returned by a successful read must fit the buffer.
#[flux::spec(fn(&[u8][@size], n: usize{n <= size}) -> bool)]
pub fn has_newline(chunk: &[u8], n: usize) -> bool {
    let mut end = 0;
    while end < n {
        if chunk[end] == b'\n' {
            return true;
        }
        end += 1;
    }
    false
}

pub fn nibbles(input: &[u8], out: &mut [u8]) {
    if input.len() > out.len() / 2 {
        return;
    }
    let mut i = 0;
    while i < input.len() {
        let j = 2 * i;
        out[j] = input[i] / 16;
        out[j + 1] = input[i] % 16;
        i += 1;
    }
}

pub fn matches(line: &[u8], pattern: &[u8]) -> bool {
    if pattern.len() > line.len() {
        return false;
    }
    let mut start = 0;
    while start <= line.len() - pattern.len() {
        let mut i = 0;
        while i < pattern.len() && line[start + i] == pattern[i] {
            i += 1;
        }
        if i == pattern.len() {
            return true;
        }
        start += 1;
    }
    false
}

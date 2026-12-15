use std::io::{self, Read, Write};
use std::process::ExitCode;

fn matches(line: &[u8], pattern: &[u8]) -> bool {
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

fn search(pattern: &[u8]) -> io::Result<bool> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut found = false;
    let mut report = |line: &[u8]| -> io::Result<()> {
        if matches(line, pattern) {
            output.write_all(line)?;
            output.write_all(b"\n")?;
            found = true;
        }
        Ok(())
    };
    let mut pending = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let n = input.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        let mut start = 0;
        for (end, &byte) in chunk[..n].iter().enumerate() {
            if byte != b'\n' {
                continue;
            }
            let part = &chunk[start..end];
            let line = if pending.is_empty() {
                part
            } else {
                pending.extend_from_slice(part);
                &pending
            };
            report(line)?;
            pending.clear();
            start = end + 1;
        }
        pending.extend_from_slice(&chunk[start..n]);
    }
    if !pending.is_empty() {
        report(&pending)?;
    }
    Ok(found)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        return 2.into();
    }
    let pattern = args[1].as_encoded_bytes();
    if pattern.is_empty() || matches(pattern, b"\n") {
        return 2.into();
    }
    match search(pattern) {
        Ok(true) => 0.into(),
        Ok(false) => 1.into(),
        Err(_) => 2.into(),
    }
}

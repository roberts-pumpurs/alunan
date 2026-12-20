use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

fn search(word: &str) -> io::Result<ExitCode> {
    let mut directories = vec![PathBuf::from(".")];
    let mut matches = Vec::new();

    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if entry.file_name() != "skip" {
                    directories.push(entry.path());
                }
            } else if kind.is_file() {
                let path = entry.path();
                let text = fs::read_to_string(&path)?;
                let relative = path.strip_prefix(".").unwrap().to_str().unwrap();
                for (index, line) in text.lines().enumerate() {
                    if line.contains(word) {
                        matches.push((relative.to_owned(), index + 1, line.to_owned()));
                    }
                }
            }
        }
    }

    if matches.is_empty() {
        return Ok(ExitCode::FAILURE);
    }

    // Sort the path strings bytewise, then the line numbers numerically.
    matches.sort_unstable();
    let mut stdout = io::stdout().lock();
    for (path, number, line) in matches {
        writeln!(stdout, "{path}:{number}:{line}")?;
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(word) = args.next() else {
        return ExitCode::from(2);
    };
    if args.next().is_some()
        || !(1..=16).contains(&word.len())
        || !word.bytes().all(|b| b.is_ascii_lowercase())
    {
        return ExitCode::from(2);
    }
    search(&word).unwrap_or(ExitCode::from(2))
}

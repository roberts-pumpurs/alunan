use std::{fs, io, process::ExitCode};

fn main() -> io::Result<ExitCode> {
    let mut edit = String::new();
    io::stdin().read_line(&mut edit)?;
    let (decision, change) = edit.trim_end().split_once(' ').unwrap();
    if decision != "allow" {
        return Ok(ExitCode::from(3));
    }

    let (expected, title) = change.split_once(' ').unwrap();
    let issue = fs::read_to_string("issue")?;
    let (version, _) = issue.split_once(' ').unwrap();
    let version = version.parse::<u16>().unwrap();
    if expected.parse::<u16>().unwrap() != version {
        return Ok(ExitCode::from(2));
    }

    let saved = format!("{} {title}\n", version + 1);
    fs::write("issue", &saved)?;
    print!("{saved}");
    Ok(ExitCode::SUCCESS)
}

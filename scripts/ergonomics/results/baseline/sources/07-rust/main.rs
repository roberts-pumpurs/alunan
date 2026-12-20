use std::collections::BTreeMap;
use std::io::{self, Read};

fn recover(log: &str) -> BTreeMap<&str, &str> {
    let mut committed = BTreeMap::new();
    let mut working = BTreeMap::new();

    for record in log.split_inclusive('\n') {
        let Some(line) = record.strip_suffix('\n') else {
            break;
        };

        if line == "commit" {
            committed.clone_from(&working);
        } else if let Some(fields) = line.strip_prefix("put ") {
            let (key, value) = fields.split_once(' ').unwrap();
            working.insert(key, value);
        } else if let Some(key) = line.strip_prefix("del ") {
            working.remove(key);
        }
    }

    committed
}

fn main() -> io::Result<()> {
    let mut log = String::new();
    io::stdin().read_to_string(&mut log)?;
    for (key, value) in recover(&log) {
        println!("{key} {value}");
    }
    Ok(())
}

use std::collections::BTreeMap;
use std::io;

fn main() -> io::Result<()> {
    let input = io::read_to_string(io::stdin())?;
    let mut totals = BTreeMap::new();

    for line in input.lines() {
        let (key, count) = line.split_once(' ').unwrap();
        *totals.entry(key).or_insert(0_u32) += count.parse::<u32>().unwrap();
    }

    for (key, total) in totals {
        println!("{key} {total}");
    }
    Ok(())
}

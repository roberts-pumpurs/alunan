use super::{Body, Database, DatabaseImpl, Definition, Matcher, ORIGINAL, RUNS, Setter, build};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::{env, fs};

// Only read snapshots this experiment wrote in its private temporary directory.
const HEADER: &[u8] = b"grep-queries-v1\n";

fn restore(path: &Path) -> Option<DatabaseImpl> {
    let bytes = fs::read(path).ok()?;
    let data = bytes.strip_prefix(HEADER)?;
    let mut db = DatabaseImpl::new();
    let mut decoder = serde_json::Deserializer::from_slice(data);
    <dyn Database>::deserialize(&mut db, &mut decoder).ok()?;
    decoder.end().ok()?;
    Some(db)
}

fn save(db: &mut DatabaseImpl, path: &Path) -> io::Result<()> {
    let mut bytes = HEADER.to_vec();
    serde_json::to_writer(&mut bytes, &<dyn Database>::as_serialize(db))?;
    let temp = path.with_extension("tmp");
    fs::write(&temp, bytes)?;
    fs::rename(temp, path)
}

pub(super) fn run() -> io::Result<()> {
    let cache = env::args_os().nth(1).map(std::path::PathBuf::from);
    let restored = cache.as_deref().and_then(restore);
    let mut db = restored.unwrap_or_default();
    for request in io::stdin().lock().lines() {
        let input = match request?.as_str() {
            "original" => ORIGINAL,
            "prefix" => Definition {
                body: Body::Prefix,
                ..ORIGINAL
            },
            "broken" => Definition {
                body: Body::ContainsWithDiagnostic,
                ..ORIGINAL
            },
            _ => return Err(io::Error::other("unknown edit")),
        };
        let matcher = match Matcher::try_get(&db) {
            Some(matcher) => {
                if matcher.definition(&db) != input {
                    matcher.set_definition(&mut db).to(input);
                }
                matcher
            }
            None => Matcher::new(&db, input),
        };
        let outcome = build(&db, matcher);
        let runs = RUNS.take().len();
        if runs > 0
            && let Some(path) = cache.as_deref()
        {
            save(&mut db, path)?;
        }
        println!("{runs} {outcome:?}");
        io::stdout().flush()?;
    }
    Ok(())
}

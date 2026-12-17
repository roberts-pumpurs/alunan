mod source;

use crate::{
    adr_0058_tooling_defaults::output,
    adr_0067_modules::module_sources,
    adr_0068_packages::{Graph, Root, Source},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};
use tempfile::{NamedTempFile, TempPath};

pub(crate) fn run(graph: Option<&Graph>, roots: &[Root], check: bool) -> Result<u8, String> {
    let mut files = BTreeMap::new();
    for root in roots {
        if let Some(graph) = graph {
            for (path, text) in module_sources(graph, root)? {
                let real = path
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                if real != path {
                    return Err(format!("{}: symlink in package source", path.display()));
                }
                files.insert(path, text);
            }
        } else {
            let path = &root.file;
            if path.extension().is_none_or(|ext| ext != "alu")
                || !path.is_file()
                || path.is_symlink()
            {
                return Err(format!("{}: expected a regular .alu file", path.display()));
            }
            files.insert(path.clone(), Source::Editable.read(path)?);
        }
    }

    let mut changes = vec![];
    for (path, text) in files {
        let formatted = source::format(&path, &text)?;
        if formatted != text {
            changes.push((path, formatted));
        }
    }
    if check {
        for (path, _) in &changes {
            output(&format!("{}\n", path.display()))?;
        }
        return Ok(u8::from(!changes.is_empty()));
    }

    let mut staged = vec![];
    for (path, text) in changes {
        let file = stage(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        staged.push((path, file));
    }
    for (path, file) in staged {
        file.persist(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(0)
}

fn stage(path: &Path, text: &str) -> io::Result<TempPath> {
    let mut file = NamedTempFile::new_in(path.parent().unwrap())?;
    file.write_all(text.as_bytes())?;
    file.as_file()
        .set_permissions(fs::metadata(path)?.permissions())?;
    Ok(file.into_temp_path())
}

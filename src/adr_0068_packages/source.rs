use super::{Map, Path, PathBuf, directory, fs};
use std::path::Component;

#[derive(PartialEq)]
pub enum Source {
    Editable,
    Vendored {
        files: Map<PathBuf, String>,
        blake3: String,
    },
}

fn kind(path: &Path) -> Result<fs::FileType, String> {
    let kind = path
        .symlink_metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?
        .file_type();
    if kind.is_symlink() {
        return Err(format!("{}: symlink in vendored source", path.display()));
    }
    Ok(kind)
}

pub(super) fn vendor_directory(root: &Path, dir: &Path, path: &Path) -> Result<PathBuf, String> {
    let mut resolved = dir.to_owned();
    for component in path.components() {
        match component {
            Component::CurDir => continue,
            Component::ParentDir if resolved != root => {
                resolved.pop();
            }
            Component::Normal(name) => resolved.push(name),
            _ => {
                return Err(format!(
                    "vendored path {} must be relative and stay inside {}",
                    path.display(),
                    root.display()
                ));
            }
        }
        if !resolved.starts_with(root) || !kind(&resolved)?.is_dir() {
            return Err(format!(
                "expected a vendored directory inside {}: {}",
                root.display(),
                resolved.display()
            ));
        }
    }
    directory(&resolved)
}

fn collect(path: &Path, files: &mut Map<PathBuf, String>) -> Result<(), String> {
    let ty = kind(path)?;
    if ty.is_dir() {
        for entry in fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
            let child = entry.map_err(|e| e.to_string())?.path();
            collect(&child, files)?;
        }
    } else if !ty.is_file() {
        return Err(format!(
            "{}: expected a regular vendored file",
            path.display()
        ));
    } else if path.extension().is_some_and(|ext| ext == "alu") {
        files.insert(path.into(), Source::Editable.read(path)?);
    }
    Ok(())
}

impl Source {
    pub(super) fn snapshot(dir: &Path) -> Result<Self, String> {
        let manifest = dir.join("alunan.toml");
        if !kind(&manifest)?.is_file() {
            return Err(format!(
                "{}: expected a regular manifest",
                manifest.display()
            ));
        }
        let text = Self::Editable.read(&manifest)?;
        let mut files = Map::from([(manifest, text)]);
        collect(&dir.join("src"), &mut files)?;
        let mut hash = blake3::Hasher::new();
        for (path, text) in &files {
            let name = path
                .strip_prefix(dir)
                .unwrap()
                .to_str()
                .ok_or_else(|| format!("{}: vendored paths must be UTF-8", path.display()))?;
            for field in [name, text] {
                hash.update(&(field.len() as u64).to_le_bytes());
                hash.update(field.as_bytes());
            }
        }
        Ok(Self::Vendored {
            files,
            blake3: hash.finalize().to_string(),
        })
    }

    pub(super) fn checksum(&self) -> Option<&str> {
        match self {
            Self::Editable => None,
            Self::Vendored { blake3, .. } => Some(blake3),
        }
    }

    pub fn is_file(&self, path: &Path) -> bool {
        match self {
            Self::Editable => path.is_file(),
            Self::Vendored { files, .. } => files.contains_key(path),
        }
    }

    pub fn read(&self, path: &Path) -> Result<String, String> {
        match self {
            Self::Editable => {
                fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
            }
            Self::Vendored { files, .. } => files
                .get(path)
                .cloned()
                .ok_or_else(|| format!("{}: missing vendored source", path.display())),
        }
    }
}

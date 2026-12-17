use super::{Job, Map, Pin, identifier};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub const TOOLCHAIN: &str = "leanprover/lean4:v4.36.0";
pub const SEMANTICS: &str = include_str!("../../verification/Alunan.lean");
pub const AUDIT: &str = include_str!("../../verification/Audit.lean");

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

pub fn digest(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn key(fields: &[&[u8]]) -> String {
    let mut hash = Sha256::new();
    for field in fields {
        hash.update((field.len() as u64).to_le_bytes());
        hash.update(field);
    }
    hex(&hash.finalize())
}

fn directory(path: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = fs::read_dir(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    paths.sort();
    Ok(paths)
}

fn hash_tree(path: &Path, hash: &mut Sha256) -> Result<(), String> {
    if path.is_symlink() {
        return Err(format!(
            "unexpected symbolic link in Lean toolchain: {}",
            path.display()
        ));
    }
    let name = path.file_name().unwrap().as_encoded_bytes();
    hash.update((name.len() as u64).to_le_bytes());
    hash.update(name);
    if path.is_dir() {
        let files = directory(path)?;
        hash.update(b"dir");
        hash.update((files.len() as u64).to_le_bytes());
        for file in files {
            hash_tree(&file, hash)?;
        }
    } else {
        hash.update(b"file");
        let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        hash.update(size.to_le_bytes());
        let mut reader = BufReader::with_capacity(64 * 1024, file);
        let mut read = 0;
        loop {
            let bytes = reader.fill_buf().map_err(|e| e.to_string())?;
            if bytes.is_empty() {
                break;
            }
            hash.update(bytes);
            read += bytes.len() as u64;
            let len = bytes.len();
            reader.consume(len);
        }
        if read != size {
            return Err(format!("{} changed during hashing", path.display()));
        }
    }
    Ok(())
}

pub struct Tools {
    pub root: PathBuf,
    pub digest: String,
}

impl Tools {
    pub fn load() -> Result<Self, String> {
        let elan = std::env::var_os("ELAN_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|p| p.join(".elan")))
            .ok_or("cannot find the Lean toolchain directory")?;
        let root = elan
            .join("toolchains/leanprover--lean4---v4.36.0")
            .canonicalize()
            .map_err(|_| {
                format!(
                    "verification requires {TOOLCHAIN} installed in {}",
                    elan.display()
                )
            })?;
        let mut hash = Sha256::new();
        for path in ["bin/lean", "bin/lake", "lib/lean"] {
            hash_tree(&root.join(path), &mut hash)?;
        }
        Ok(Self {
            root,
            digest: hex(&hash.finalize()),
        })
    }
}

// This profile uses Lake's data files only. No package discovery hooks,
// downloaded dependencies or precompiled project modules enter the job.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lake {
    name: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Manifest {
    name: String,
    version: String,
    packages: [(); 0],
    packages_dir: String,
    lake_dir: String,
    fixed_toolchain: bool,
}

pub struct Project {
    pub files: Map<String, String>,
}

impl Project {
    pub fn read(package: &Path, job: &Job) -> Result<Self, String> {
        let dir = package.join(&job.project);
        if dir
            .canonicalize()
            .map_err(|e| format!("{}: {e}", dir.display()))?
            != dir
        {
            return Err(format!(
                "verification project cannot use links: {}",
                dir.display()
            ));
        }
        let mut files = Map::new();
        for path in directory(&dir)? {
            let name = path
                .file_name()
                .unwrap()
                .to_str()
                .ok_or("invalid verification filename")?;
            if name == ".lake" {
                continue;
            }
            if path.is_symlink() || !path.is_file() {
                return Err(format!(
                    "expected a regular verification input: {}",
                    path.display()
                ));
            }
            if !matches!(
                name,
                "lean-toolchain" | "lakefile.toml" | "lake-manifest.json"
            ) {
                let module = name
                    .strip_suffix(".lean")
                    .ok_or_else(|| format!("unsupported proof input {name}"))?;
                if !identifier(module)
                    || matches!(
                        module.to_ascii_lowercase().as_str(),
                        "init"
                            | "lean"
                            | "std"
                            | "lake"
                            | "alunan"
                            | "subject"
                            | "audit"
                            | "checkproof"
                            | "lakefile"
                    )
                {
                    return Err(format!("reserved or invalid proof module {name}"));
                }
            }
            files.insert(
                name.to_owned(),
                fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?,
            );
        }
        let input = |name: &str| {
            files
                .get(name)
                .ok_or_else(|| format!("missing {name} in {}", dir.display()))
        };
        if input("lean-toolchain")?.trim() != TOOLCHAIN {
            return Err(format!("expected lean-toolchain {TOOLCHAIN}"));
        }
        let lake: Lake =
            toml::from_str(input("lakefile.toml")?).map_err(|e| format!("lakefile.toml: {e}"))?;
        semver::Version::parse(&lake.version).map_err(|e| e.to_string())?;
        let lock: Manifest = serde_json::from_str(input("lake-manifest.json")?)
            .map_err(|e| format!("expected dependency-free lake-manifest.json: {e}"))?;
        if lock.name != lake.name
            || lock.version != "1.3.0"
            || lock.packages_dir != ".lake/packages"
            || lock.lake_dir != ".lake"
            || lock.fixed_toolchain
            || !lock.packages.is_empty()
        {
            return Err(
                "Lake manifest does not match the supported dependency-free project".into(),
            );
        }
        for item in [&job.spec, &job.proof] {
            input(&format!("{}.lean", module(item)))?;
        }
        Ok(Self { files })
    }

    pub fn pin(&self, job: &Job, tools: &Tools) -> Pin {
        Pin {
            schema: 1,
            job: job.clone(),
            host: crate::adr_0069_compilation_targets::NATIVE.into(),
            lean: TOOLCHAIN.into(),
            tools: tools.digest.clone(),
            semantics: digest(SEMANTICS.as_bytes()),
            audit: digest(AUDIT.as_bytes()),
            inputs: self
                .files
                .iter()
                .map(|(name, data)| (name.clone(), digest(data.as_bytes())))
                .collect(),
        }
    }
}

pub fn module(item: &str) -> &str {
    item.split_once('.').unwrap().0
}

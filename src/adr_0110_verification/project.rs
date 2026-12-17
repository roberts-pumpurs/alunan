use super::{Job, Map, Pin, identifier};
use serde::Deserialize;
use serde::Serialize;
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

// Lake prepares these libraries outside the verifier. Only exact, locally
// approved artifacts enter Lean's search path. Never invoke Lake during a job.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lake {
    name: String,
    version: String,
    #[serde(default)]
    require: Vec<Require>,
    #[serde(default)]
    lean_lib: Vec<Library>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    name: String,
    roots: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Require {
    name: String,
    git: String,
    rev: String,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Dependency {
    name: String,
    rev: String,
    url: String,
    #[serde(rename = "type")]
    kind: String,
    sub_dir: Option<String>,
    scope: String,
    manifest_file: String,
    input_rev: String,
    inherited: bool,
    config_file: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Manifest {
    name: String,
    version: String,
    packages: Vec<Dependency>,
    packages_dir: String,
    lake_dir: String,
    fixed_toolchain: bool,
}

pub const FINITE: &str = include_str!("../../verification/AlunanFinite.lean");
const VEIL_LOCK: &str = include_str!("../../verification/protocol/lake-manifest.json");

#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    revision: String,
    sha256: String,
}

#[derive(Default)]
pub struct Libraries {
    pub modules: Vec<PathBuf>,
    pub sources: Vec<PathBuf>,
    pins: Map<String, Artifact>,
}

impl Libraries {
    fn read(dir: &Path, lake: &Lake, lock: &Manifest) -> Result<Self, String> {
        let supported: Manifest = serde_json::from_str(VEIL_LOCK).map_err(|e| e.to_string())?;
        let root = &supported.packages[0];
        let [dep] = lake.require.as_slice() else {
            return Err("expected one Veil dependency".into());
        };
        if dep.name != root.name
            || dep.rev != root.rev
            || dep.git != root.url
            || lock.packages != supported.packages
        {
            return Err(format!("expected the Veil {} dependency graph", root.rev));
        }
        for lib in &lake.lean_lib {
            if !identifier(&lib.name) || !lib.roots.iter().all(|s| identifier(s)) {
                return Err("invalid Lean library declaration".into());
            }
        }
        let base = std::env::var_os("ALUNAN_VEIL_PACKAGES")
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join(".lake/packages"));
        let base = base
            .canonicalize()
            .map_err(|e| format!("missing Veil libraries {}: {e}", base.display()))?;
        let mut result = Self::default();
        for entry in lock.packages.iter().rev() {
            let src = base.join(&entry.name);
            let revision = fs::read_to_string(src.join(".git/HEAD"))
                .map_err(|e| format!("{}: {e}", src.display()))?;
            if revision.trim() != entry.rev {
                return Err(format!("expected {} at {}", entry.name, entry.rev));
            }
            let lib = src.join(".lake/build/lib/lean");
            if lib.canonicalize().as_ref().ok() != Some(&lib) {
                return Err(format!("expected prepared Lean library {}", lib.display()));
            }
            let mut hash = Sha256::new();
            hash_tree(&lib, &mut hash)?;
            result.modules.push(lib);
            result.sources.push(src);
            result.pins.insert(
                entry.name.clone(),
                Artifact {
                    revision: entry.rev.clone(),
                    sha256: hex(&hash.finalize()),
                },
            );
        }
        Ok(result)
    }
}

pub struct Project {
    pub files: Map<String, String>,
    pub libraries: Libraries,
}

impl Project {
    pub fn read(package: &Path, job: &Job) -> Result<Self, String> {
        let dir = package.join(job.project());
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
            if matches!(name, ".lake" | ".gitignore") {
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
                            | "alunanfinite"
                            | "runmodel"
                            | "veil"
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
            .map_err(|e| format!("invalid lake-manifest.json: {e}"))?;
        if lock.name != lake.name
            || lock.version != "1.3.0"
            || lock.packages_dir != ".lake/packages"
            || lock.lake_dir != ".lake"
            || lock.fixed_toolchain
        {
            return Err("Lake manifest does not match the project".into());
        }
        let libraries = match job {
            Job::Lean { spec, proof, .. } => {
                if !lake.require.is_empty()
                    || !lake.lean_lib.is_empty()
                    || !lock.packages.is_empty()
                {
                    return Err("expected dependency-free Lean project".into());
                }
                for item in [spec, proof] {
                    input(&format!("{}.lean", module(item)))?;
                }
                Libraries::default()
            }
            Job::Veil { model, .. } => {
                input(&format!("{model}.lean"))?;
                Libraries::read(&dir, &lake, &lock)?
            }
        };
        Ok(Self { files, libraries })
    }

    pub fn pin(&self, job: &Job, tools: &Tools) -> Pin {
        Pin {
            schema: 1,
            job: job.clone(),
            host: crate::adr_0069_compilation_targets::NATIVE.into(),
            lean: TOOLCHAIN.into(),
            tools: tools.digest.clone(),
            semantics: digest(
                match job {
                    Job::Lean { .. } => SEMANTICS,
                    Job::Veil { .. } => FINITE,
                }
                .as_bytes(),
            ),
            audit: digest(
                match job {
                    Job::Lean { .. } => AUDIT,
                    Job::Veil { .. } if job.tcp() => concat!(
                        include_str!("finite.rs"),
                        include_str!("finite/coverage.rs"),
                        include_str!("../adr_0036_compiler_architecture/interpret.rs"),
                        include_str!("../adr_0036_compiler_architecture/interpret/replay.rs")
                    ),
                    Job::Veil { .. } => concat!(
                        include_str!("finite.rs"),
                        include_str!("finite/progress.rs")
                    ),
                }
                .as_bytes(),
            ),
            libraries: self.libraries.pins.clone(),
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

use super::{Edges, Request, Selection, metadata::Metadata};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

pub(super) struct Workspace {
    directory: TempDir,
}

// Serialize all user inputs as data. The Alunan runtime ceiling never
// becomes a Cargo feature. The prefix also permits Rust keyword aliases.
#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct CargoDependency<'a> {
    package: &'a str,
    version: Option<&'a str>,
    path: Option<PathBuf>,
    features: &'a std::collections::BTreeSet<String>,
    default_features: bool,
}

#[derive(Serialize)]
struct Adapter<'a> {
    dependencies: BTreeMap<String, CargoDependency<'a>>,
}

fn write(dir: &Path, file: &str, bytes: &str) -> Result<(), String> {
    let path = dir.join(file);
    fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn package(name: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\nbuild = false\n[lib]\npath = \"lib.rs\"\n"
    )
}

impl Workspace {
    pub fn new(base: &Path) -> Result<Self, String> {
        let target = base.join("target/rust");
        fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        let directory = tempfile::tempdir_in(target).map_err(|e| e.to_string())?;
        Ok(Self { directory })
    }

    pub fn write_manifests(
        &self,
        base: &Path,
        requests: &Edges<Request>,
        old: Option<&Selection>,
    ) -> Result<(), String> {
        let dir = self.path();
        // A reviewed copy must remain an external dependency. Otherwise
        // cargo rustdoc selects workspace defaults instead of the edge's features.
        let mut root = String::from("[workspace]\nresolver = \"2\"\nexclude = [\"reviewed\"]\n");
        root.push_str(&package("alunan_bridge"));
        root.push_str("[dependencies]\n");
        for (index, (owner, edges)) in requests.iter().enumerate() {
            let name = format!("alunan_adapter_{index}");
            let adapter = dir.join(&name);
            fs::create_dir(&adapter).map_err(|e| e.to_string())?;
            root.push_str(&format!("{name} = {{ path = \"{name}\" }}\n"));
            let dependencies: BTreeMap<_, _> = edges
                .iter()
                .map(|(alias, req)| {
                    (
                        format!("alu_{alias}"),
                        CargoDependency {
                            package: req.package.as_deref().unwrap(),
                            path: req.path.as_ref().map(|path| base.join(owner).join(path)),
                            version: req.version.as_deref(),
                            features: &req.features,
                            default_features: req.default_features,
                        },
                    )
                })
                .collect();
            let manifest = package(&name)
                + &toml::to_string(&Adapter { dependencies }).map_err(|e| e.to_string())?;
            write(&adapter, "Cargo.toml", &manifest)?;
            write(&adapter, "lib.rs", "#![no_std]\n")?;
        }
        write(dir, "Cargo.toml", &root)?;
        write(dir, "lib.rs", "#![no_std]\n")?;
        if let Some(old) = old {
            write(dir, "Cargo.lock", &old.cargo_lock)?;
        }
        Ok(())
    }

    pub fn lockfile(&self) -> Result<String, String> {
        fs::read_to_string(self.directory.path().join("Cargo.lock")).map_err(|e| e.to_string())
    }

    // Leave generated inputs for inspection. Resolution always starts in a
    // fresh directory and only restores the committed Cargo.lock.
    pub fn publish(self, root: &Path, selection: &Selection) -> Result<PathBuf, String> {
        let mut hash = blake3::Hasher::new();
        hash.update(root.as_os_str().as_encoded_bytes());
        hash.update(&[0]);
        hash.update(
            toml::to_string(selection)
                .map_err(|e| e.to_string())?
                .as_bytes(),
        );
        let path = self
            .directory
            .path()
            .with_file_name(hash.finalize().to_hex().as_str());
        match fs::rename(self.directory.path(), &path) {
            Ok(()) => Ok(path),
            Err(_) if path.is_dir() => Ok(path),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn metadata(&self, target: &str, locked: bool) -> Result<(Metadata, String), String> {
        let tools = Tools::new("stable")?;
        let data = self.resolve_with(&tools, target, locked)?;
        let report = format!(
            "Rust resolution for {target}, resolver 2, isolated Cargo configuration\nCargo {}\nrustc {}\n",
            tools.cargo.display(),
            tools.rustc.display()
        );
        Ok((data, report))
    }

    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    pub fn resolve_with(
        &self,
        tools: &Tools,
        target: &str,
        locked: bool,
    ) -> Result<Metadata, String> {
        let mut cmd = tools.cargo();
        cmd.args([
            "metadata",
            "--format-version",
            "1",
            "--filter-platform",
            target,
            "--manifest-path",
        ])
        .arg(self.directory.path().join("Cargo.toml"));
        if locked {
            cmd.arg("--locked");
        }
        if std::env::var_os("CARGO_NET_OFFLINE").is_some_and(|v| v == "true" || v == "1") {
            cmd.arg("--offline");
        }
        let data = run(cmd, "Cargo resolution")?;
        serde_json::from_slice(&data).map_err(|e| format!("invalid Cargo metadata: {e}"))
    }
}

pub(super) fn run(mut cmd: Command, step: &str) -> Result<Vec<u8>, String> {
    let output = cmd.output().map_err(|e| format!("{step}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{step} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output.stdout)
}

pub(super) struct Tools {
    cwd: TempDir,
    cargo: PathBuf,
    rustc: PathBuf,
    rustdoc: PathBuf,
    cache: PathBuf,
}

impl Tools {
    pub fn new(channel: &str) -> Result<Self, String> {
        // Cargo discovers config in the invocation directory and its ancestors.
        // Never invoke it from the user's workspace or use its wrappers.
        let cwd = tempfile::tempdir_in("/tmp").map_err(|e| e.to_string())?;
        let home = std::env::home_dir().ok_or("Rust resolution needs a home directory")?;
        let rustup = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("rustup"))
            .find(|file| file.is_file())
            .ok_or("Rust dependencies require rustup on PATH")?;
        let tool = |name: &str| -> Result<PathBuf, String> {
            let mut command = Command::new(&rustup);
            command
                .current_dir(cwd.path())
                .env_clear()
                .env("HOME", &home);
            if let Some(path) = std::env::var_os("RUSTUP_HOME") {
                command.env("RUSTUP_HOME", path);
            }
            let out = command
                .args(["which", "--toolchain", channel, name])
                .output()
                .map_err(|e| {
                    format!("Rust resolution requires rustup and the {channel} toolchain: {e}")
                })?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).into_owned());
            }
            Ok(PathBuf::from(
                String::from_utf8(out.stdout)
                    .map_err(|e| e.to_string())?
                    .trim(),
            ))
        };
        let cargo = tool("cargo")?;
        let rustc = tool("rustc")?;
        let cache = home.join(".cache/alunan/cargo-v1");
        fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        for file in ["config", "config.toml"] {
            for dir in cwd
                .path()
                .ancestors()
                .map(|dir| dir.join(".cargo"))
                .chain([cache.clone()])
            {
                let path = dir.join(file);
                if path.try_exists().map_err(|e| e.to_string())? {
                    return Err(format!("unexpected Cargo configuration {}", path.display()));
                }
            }
        }
        let rustdoc = tool("rustdoc")?;
        Ok(Self {
            cwd,
            cargo,
            rustc,
            rustdoc,
            cache,
        })
    }
    fn command(&self, tool: &Path) -> Command {
        let mut cmd = Command::new(tool);
        cmd.current_dir(self.cwd.path())
            .env_clear()
            .env("HOME", self.cwd.path())
            .env("PATH", "/usr/bin:/bin");
        cmd
    }
    pub fn cargo(&self) -> Command {
        let mut cmd = self.command(&self.cargo);
        cmd.env("CARGO_HOME", &self.cache)
            .env("RUSTC", &self.rustc)
            .env("RUSTDOC", &self.rustdoc);
        cmd
    }
    pub fn rustc(&self) -> Command {
        self.command(&self.rustc)
    }
}

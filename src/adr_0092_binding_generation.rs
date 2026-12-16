//! A binding keeps the public Rust path and the Alunan import site.
//! The adapter index identifies the declaring package inside one Cargo graph.
mod discovery;
pub use discovery::Document;

#[derive(Clone, Default)]
pub struct Bindings {
    pub dependencies: Vec<Dependency>,
    pub calls: Vec<Import>,
}

#[derive(Clone)]
pub struct Dependency {
    pub adapter: usize,
    pub owner: std::path::PathBuf,
    pub alias: String,
    pub instance: usize,
    pub effect: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Foreign,
    Reviewed,
}

#[derive(Clone)]
pub struct Import {
    pub mode: Mode,
    pub dependency: usize,
    pub path: Vec<String>,
    pub site: String,
    pub symbol: Option<String>,
}

impl Bindings {
    pub fn function(&self, name: &str) -> Option<(usize, &Import)> {
        let index = name.strip_prefix("zzAluRustCall")?.parse::<usize>().ok()?;
        Some((index, self.calls.get(index)?))
    }

    pub fn permission(&self, name: &str) -> Option<usize> {
        let index = name.strip_prefix("zzAluForeign")?.parse::<usize>().ok()?;
        Some(self.dependencies.get(index)?.instance)
    }
}

pub fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !matches!(name, "self" | "Self" | "super" | "crate" | "_")
}

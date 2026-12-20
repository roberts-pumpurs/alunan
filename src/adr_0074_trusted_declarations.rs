//! Versioned admission for the toolchain's target providers. Package
//! manifests cannot extend the admitted set, even through re-exports.
use crate::adr_0069_compilation_targets::{Backend, current};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u32,
    targets: Vec<String>,
    revision: u32,
    digest: String,
}
const RECORD: &str = include_str!("adr_0071_host_environments/provider.toml");
const BINDINGS: &str = include_str!("adr_0071_host_environments/bindings.rs");
const WASI: &str = include_str!("adr_0071_host_environments/wasi.toml");
const COMPONENT: &[&str] = &[
    include_str!("adr_0071_host_environments/services.alu"),
    include_str!("adr_0071_host_environments/wasi.c"),
    include_str!("adr_0071_host_environments/wasi_file.alu"),
    include_str!("adr_0071_host_environments/wasi_file.c"),
    include_str!("adr_0071_host_environments/wasi_tcp.alu"),
    include_str!("adr_0071_host_environments/wasi_tcp.c"),
    include_str!("adr_0071_host_environments/wasip2.wit"),
    include_str!("adr_0071_host_environments/wasip3.wit"),
    include_str!("adr_0039_native_backend/runtime.c"),
];
const CHIP: &str = include_str!("adr_0071_host_environments/chip_a.toml");
const BOARD: &[&str] = &[
    include_str!("adr_0039_native_backend/llvm/thumb.rs"),
    include_str!("adr_0039_native_backend/llvm/thumb.ll"),
    include_str!("library/sensor.alu"),
    include_str!("library/lamp.alu"),
    include_str!("adr_0071_host_environments/chip_a.alu"),
    include_str!("adr_0071_host_environments/line.alu"),
    include_str!("adr_0071_host_environments/line.inc"),
    include_str!("adr_0071_host_environments/chip_a.c"),
    include_str!("adr_0071_host_environments/startup.c"),
    include_str!("adr_0071_host_environments/chip_a.ld"),
    include_str!("adr_0039_native_backend/runtime.c"),
];
const INPUTS: &[&str] = &[
    include_str!("adr_0039_native_backend/llvm/runtime.rs"),
    include_str!("adr_0039_native_backend/llvm/file_runtime.rs"),
    include_str!("adr_0039_native_backend/llvm/platform.c"),
    include_str!("adr_0039_native_backend/llvm/network.c"),
    include_str!("adr_0039_native_backend/llvm/managed.c"),
    include_str!("library/walkDir.alu"),
    include_str!("adr_0071_host_environments/services.alu"),
    include_str!("adr_0071_host_environments/shared.alu"),
    include_str!("adr_0071_host_environments/shared.c"),
    include_str!("adr_0071_host_environments/transfer.alu"),
    include_str!("adr_0071_host_environments/transfer.c"),
    include_str!("adr_0071_host_environments/managed.c"),
    include_str!("adr_0071_host_environments/publish.alu"),
    include_str!("adr_0071_host_environments/publish.c"),
    include_str!("adr_0071_host_environments/list.alu"),
    include_str!("adr_0071_host_environments/list.c"),
    include_str!("adr_0071_host_environments/walk.c"),
    include_str!("adr_0071_host_environments/child.alu"),
    include_str!("adr_0071_host_environments/child.c"),
    include_str!("adr_0071_host_environments/parallel.alu"),
    include_str!("adr_0071_host_environments/stream.alu"),
    include_str!("adr_0071_host_environments/serve.alu"),
    include_str!("adr_0071_host_environments/connect.alu"),
    include_str!("adr_0071_host_environments/native.c"),
    include_str!("adr_0071_host_environments/network.c"),
    include_str!("adr_0071_host_environments/launch.c"),
    include_str!("adr_0071_host_environments/files.alu"),
    include_str!("adr_0071_host_environments/files.c"),
    include_str!("adr_0039_native_backend/directory.c"),
    include_str!("adr_0039_native_backend/path.c"),
    include_str!("adr_0039_native_backend/runtime.c"),
];

fn profile(backend: Backend) -> (&'static str, &'static [&'static str]) {
    match backend {
        Backend::Thumb => (CHIP, BOARD),
        Backend::Darwin | Backend::Linux(_) => (RECORD, INPUTS),
        Backend::Wasi(_) => (WASI, COMPONENT),
    }
}

pub fn manifest(backend: Backend) -> &'static str {
    match backend {
        Backend::Darwin | Backend::Linux(_) => "src/adr_0071_host_environments/provider.toml",
        Backend::Wasi(_) => "src/adr_0071_host_environments/wasi.toml",
        Backend::Thumb => "src/adr_0071_host_environments/chip_a.toml",
    }
}

pub fn identity() -> blake3::Hash {
    digest(profile(current().backend).1)
}

fn digest(inputs: &[&str]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(blake3::hash(BINDINGS.as_bytes()).as_bytes());
    for src in inputs {
        hasher.update(blake3::hash(src.as_bytes()).as_bytes());
    }
    hasher.finalize()
}
fn verify(text: &str, target: &str, digest: blake3::Hash) -> Result<(), String> {
    let r: Record = toml::from_str(text).map_err(|e| format!("provider record: {e}"))?;
    if r.schema != 2
        || r.revision != 1
        || !r.targets.iter().any(|t| t == target)
        || r.digest != digest.to_hex().as_str()
    {
        return Err(format!(
            "stale or inapplicable provider for {target}, expected revision 1 and content {digest}"
        ));
    }
    Ok(())
}
pub fn admit() -> Result<(), String> {
    let target = current();
    verify(profile(target.backend).0, target.name, identity())
        .map_err(|error| format!("{}: {error}", manifest(target.backend)))
}

#[test]
fn provider_identity_covers_target_declarations_and_support_code() {
    verify(WASI, "wasm32-wasip2", digest(COMPONENT)).unwrap();
    verify(WASI, "wasm32-wasip3", digest(COMPONENT)).unwrap();
    verify(CHIP, "thumbv6m-none-eabi", digest(BOARD)).unwrap();
    let target = "aarch64-apple-darwin";
    let reviewed = digest(INPUTS);
    verify(RECORD, target, reviewed).unwrap();
    let mut changed = INPUTS.to_vec();
    changed[0] = "changed declaration";
    assert!(verify(RECORD, target, digest(&changed)).is_err());
    assert!(verify(RECORD, "thumbv6m-none-eabi", reviewed).is_err());
    let other_revision = RECORD.replace("revision = 1", "revision = 2");
    assert!(verify(&other_revision, target, reviewed).is_err());
}

#[test]
fn each_binding_has_one_registered_grant_and_a_reviewed_adapter() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let registry = include_str!("../docs/host/registry.md");
    for backend in [Backend::Darwin, Backend::Wasi("0.2.12"), Backend::Thumb] {
        let (_, reviewed) = profile(backend);
        for row in backend.bindings() {
            let op = format!("{}.{}", row.service, row.method);
            assert!(backend.binding(row.service, row.method).is_some(), "{op}");
            let key = format!("| `{}` |", row.service);
            let mut grants = registry.lines().filter(|line| line.starts_with(&key));
            let grant = grants.next().unwrap_or_else(|| panic!("unregistered {op}"));
            assert!(grants.next().is_none(), "{op}");
            assert!(
                grant.contains("| Service |") || grant.contains("| Scoped |"),
                "{op}"
            );
            let source = std::fs::read_to_string(root.join(row.source)).unwrap();
            assert!(reviewed.contains(&source.as_str()), "{op}");
            assert!(source.contains(&format!("{}(", row.entry)), "{op}");
            assert!(root.join(row.declaration()).is_file(), "{op}");
        }
    }
}

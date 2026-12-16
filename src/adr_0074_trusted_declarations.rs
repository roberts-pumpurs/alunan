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
const WASI: &str = include_str!("adr_0071_host_environments/wasi.toml");
const COMPONENT: &[&str] = &[
    include_str!("adr_0071_host_environments/services.alu"),
    include_str!("adr_0071_host_environments/wasi.c"),
    include_str!("adr_0071_host_environments/wasip2.wit"),
    include_str!("adr_0071_host_environments/wasip3.wit"),
    include_str!("adr_0039_native_backend/runtime.c"),
];
const CHIP: &str = include_str!("adr_0071_host_environments/chip_a.toml");
const BOARD: &[&str] = &[
    include_str!("adr_0071_host_environments/chip_a.alu"),
    include_str!("adr_0071_host_environments/line.alu"),
    include_str!("adr_0071_host_environments/line.inc"),
    include_str!("adr_0071_host_environments/chip_a.c"),
    include_str!("adr_0071_host_environments/startup.c"),
    include_str!("adr_0071_host_environments/chip_a.ld"),
    include_str!("adr_0039_native_backend/runtime.c"),
];
const INPUTS: &[&str] = &[
    include_str!("adr_0071_host_environments/services.alu"),
    include_str!("adr_0071_host_environments/parallel.alu"),
    include_str!("adr_0071_host_environments/stream.alu"),
    include_str!("adr_0071_host_environments/serve.alu"),
    include_str!("adr_0071_host_environments/connect.alu"),
    include_str!("adr_0071_host_environments/native.c"),
    include_str!("adr_0071_host_environments/network.c"),
    include_str!("adr_0071_host_environments/launch.c"),
    include_str!("adr_0071_host_environments/encoding.c"),
    include_str!("adr_0039_native_backend/utf8.c"),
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

pub fn identity() -> blake3::Hash {
    digest(profile(current().backend).1)
}

fn digest(inputs: &[&str]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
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
    verify(profile(current().backend).0, current().name, identity())
}

#[test]
fn provider_identity_covers_target_declarations_and_support_code() {
    verify(WASI, "wasm32-wasip2", digest(COMPONENT)).unwrap();
    verify(WASI, "wasm32-wasip3", digest(COMPONENT)).unwrap();
    verify(CHIP, "thumbv6m-none-eabi", digest(BOARD)).unwrap();
    let target = "aarch64-apple-darwin";
    verify(RECORD, target, identity()).unwrap();
    assert!(verify(RECORD, target, blake3::hash(b"new implementation")).is_err());
    assert!(verify(RECORD, "thumbv6m-none-eabi", identity()).is_err());
}

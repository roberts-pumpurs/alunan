//! Versioned admission for the toolchain's POSIX providers. Package
//! manifests cannot extend the admitted set, even through re-exports.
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
const INPUTS: [&str; 9] = [
    include_str!("adr_0071_host_environments/services.alu"),
    include_str!("adr_0071_host_environments/parallel.alu"),
    include_str!("adr_0071_host_environments/native.c"),
    include_str!("adr_0071_host_environments/encoding.c"),
    include_str!("adr_0039_native_backend/utf8.c"),
    include_str!("adr_0071_host_environments/files.c"),
    include_str!("adr_0039_native_backend/directory.c"),
    include_str!("adr_0039_native_backend/path.c"),
    include_str!("adr_0039_native_backend/runtime.c"),
];

pub fn identity() -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    for src in INPUTS {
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
    verify(
        RECORD,
        crate::adr_0069_compilation_targets::current().name,
        identity(),
    )
}

#[test]
fn provider_identity_covers_target_declarations_and_support_code() {
    let target = "aarch64-apple-darwin";
    verify(RECORD, target, identity()).unwrap();
    assert!(verify(RECORD, target, blake3::hash(b"new implementation")).is_err());
    assert!(verify(RECORD, "thumbv6m-none-eabi", identity()).is_err());
}

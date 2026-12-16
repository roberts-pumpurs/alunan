pub const NATIVE: &str = env!("ALUNAN_TARGET");
const KNOWN: &[&str] = &[
    "aarch64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "wasm32-wasip2",
    "wasm32-wasip3",
    "thumbv6m-none-eabi",
];
pub fn list() {
    for name in KNOWN {
        let status = if *name == NATIVE {
            "native default, check/build/run"
        } else {
            "unavailable"
        };
        println!("{name}  {status}");
    }
}
pub fn check(name: &str) -> Result<(), String> {
    if !KNOWN.contains(&name) {
        return Err(format!("unknown target {name}, see alunan targets"));
    }
    if name != NATIVE {
        return Err(format!(
            "target {name} has no verified backend in this toolchain"
        ));
    }
    Ok(())
}

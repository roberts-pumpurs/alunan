use super::Graph;
use crate::{
    adr_0039_native_backend as native, adr_0040_compiler_distribution as distribution, compiler,
    explicit::sources::Sources,
};
use std::{os::unix::process::ExitStatusExt, path::Path, process::Command};

#[test]
fn rust_result_writes_one_slot_and_the_caller_rejects_an_invalid_tag() {
    let dir = Path::new("examples/rust-hex").canonicalize().unwrap();
    let graph = Graph::at(&dir).unwrap();
    let roots = graph.select(false, None, None, true).unwrap();
    let resolved = graph.resolve(&roots, true).unwrap();
    let root = &roots[0];
    let unit =
        Sources::load_root(root, Some(&graph), Some(&resolved[&root.file].selection)).unwrap();
    let bridge = unit.bridge.unwrap();
    let program = compiler::compile_saved(unit.declarations, unit.visibility, false, None).unwrap();
    let symbol = &program.aliases.visibility.rust.calls[0]
        .native
        .as_ref()
        .unwrap()
        .symbol;
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("slots");
    let probe = format!(
        r#"
#include <stddef.h>
#include <stdint.h>
extern uint8_t {symbol}(uint8_t *, size_t, uint32_t *, uint32_t *);
int main(void) {{
    uint8_t data[] = "ff00";
    uint32_t ok = 99, err = 98;
    if ({symbol}(data, 4, &ok, &err) != 0 || ok != 2 || err != 98) return 1;
    if (data[0] != 255 || data[1] != 0) return 2;
    if ({symbol}(data, 2, &ok, &err) != 1 || err != 0 || ok != 2) return 3;
    if ({symbol}(NULL, 0, &ok, &err) != 0 || ok != 0 || err != 0) return 4;
    return 0;
}}"#
    );
    distribution::build(&probe, &exe, false, Some(&bridge.archive)).unwrap();
    assert!(Command::new(&exe).status().unwrap().success());

    // Link a deliberately invalid producer to the real Alunan caller.
    let mut caller = native::emit(&program, &unit.sources.text).unwrap();
    caller.push_str(&format!(
        r#"
uint8_t {symbol}(uint8_t *data, size_t len, uint32_t *ok, uint32_t *err) {{
    return 2;
}}"#
    ));
    distribution::build(&caller, &exe, false, None).unwrap();
    let status = Command::new(&exe).current_dir(tmp.path()).status().unwrap();
    assert_eq!(status.signal(), Some(6));
}

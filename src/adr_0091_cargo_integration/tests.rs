use super::Graph;
use crate::{
    adr_0039_native_backend as native, adr_0040_compiler_distribution as distribution, compiler,
    explicit::sources::{LoadedRoot, Sources},
};
use std::{os::unix::process::ExitStatusExt, path::Path, process::Command};

fn load(path: impl AsRef<Path>) -> LoadedRoot {
    load_bin(path, None)
}

fn load_bin(path: impl AsRef<Path>, bin: Option<&str>) -> LoadedRoot {
    let dir = path.as_ref().canonicalize().unwrap();
    let graph = Graph::at(&dir).unwrap();
    let roots = graph.select(false, None, bin, true).unwrap();
    let resolved = graph.resolve(&roots, true, None).unwrap().rust;
    let root = &roots[0];
    Sources::load_root(root, Some(&graph), Some(&resolved[&root.file].selection)).unwrap()
}

#[test]
fn rust_result_writes_one_slot_and_the_caller_rejects_an_invalid_tag() {
    let unit = load("examples/rust-hex");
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

#[test]
fn rust_option_u8_writes_only_some_and_rejects_a_forged_tag() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("codec/src")).unwrap();
    std::fs::create_dir(dir.join("src")).unwrap();
    for file in ["alunan.toml", "alunan.lock", "codec/Cargo.toml"] {
        std::fs::copy(Path::new("examples/rust-hex").join(file), dir.join(file)).unwrap();
    }
    std::fs::write(
        dir.join("codec/src/lib.rs"),
        "#![no_std]\npub fn first(b: &[u8]) -> Option<u8> { b.first().copied() }",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.alu"),
        r#"use foreign rust::hex::first;
fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    let saved = first(b"");
    let Some(value) = move saved else { return 0; };
    1
}"#,
    )
    .unwrap();
    let unit = load(dir);
    let program = compiler::compile_saved(unit.declarations, unit.visibility, false, None).unwrap();
    let symbol = &program.aliases.visibility.rust.calls[0]
        .native
        .as_ref()
        .unwrap()
        .symbol;
    let exe = dir.join("option");
    let probe = format!(
        r#"
#include <stddef.h>
#include <stdint.h>
extern uint8_t {symbol}(const uint8_t *, size_t, uint8_t *);
int main(void) {{
    uint8_t out = 73;
    if ({symbol}(NULL, 0, &out) != 0 || out != 73) return 1;
    for (unsigned i = 0; i <= 255; ++i) {{
        uint8_t byte = i;
        if ({symbol}(&byte, 1, &out) != 1 || out != byte) return 2;
    }}
    return 0;
}}"#
    );
    distribution::build(&probe, &exe, false, Some(&unit.bridge.unwrap().archive)).unwrap();
    assert_eq!(Command::new(&exe).status().unwrap().code(), Some(0));

    let mut caller = native::emit(&program, &unit.sources.text).unwrap();
    caller.push_str(&format!(
        r#"
uint8_t {symbol}(const uint8_t *data, size_t len, uint8_t *out) {{
    return 2;
}}"#
    ));
    distribution::build(&caller, &exe, false, None).unwrap();
    let status = Command::new(&exe).current_dir(dir).status().unwrap();
    assert_eq!(status.signal(), Some(6));
}

#[test]
fn rust_vec_releases_its_allocation_and_reports_a_failed_reservation() {
    let unit = load("examples/rust-median");
    let bridge = unit.bridge.unwrap();
    let symbol = &unit.visibility.rust.calls[0]
        .native
        .as_ref()
        .unwrap()
        .symbol;
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("allocation");
    // Link a single-block allocator into this child. Fail the second reservation.
    let probe = format!(
        r#"
#include <stddef.h>
#include <stdint.h>
#include <errno.h>
extern uint8_t {symbol}(const uint8_t *, size_t, uint32_t *, uint32_t *);
static _Alignas(64) unsigned char storage[256];
static unsigned calls, releases, invalid;
int posix_memalign(void **ptr, size_t align, size_t size) {{
    calls++;
    if (align < sizeof(void *) || align > 64 || size > sizeof storage) invalid++;
    if (calls != 1 || invalid) return ENOMEM;
    *ptr = storage;
    return 0;
}}
void free(void *ptr) {{
    if (ptr != storage) invalid++;
    releases++;
}}
int main(void) {{
    const uint8_t input[] = {{ 13, 4, 9, 3 }};
    uint32_t ok = 0, err = 0;
    if ({symbol}(input, 4, &ok, &err) != 0 || ok != 4) return 1;
    if (calls != 1 || releases != 1 || invalid) return 2;
    if ({symbol}(input, 4, &ok, &err) != 1 || err != 2) return 3;
    if ({symbol}(NULL, 0, &ok, &err) != 1 || err != 1) return 4;
    return calls == 2 && releases == 1 && !invalid ? 0 : 5;
}}"#
    );
    distribution::build(&probe, &exe, false, Some(&bridge.archive)).unwrap();
    assert_eq!(Command::new(&exe).status().unwrap().code(), Some(0));
}

#[test]
fn rust_box_requests_its_full_alignment_and_aborts_on_allocation_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for file in [
        "alunan.toml",
        "alunan.lock",
        "src/main.alu",
        "stats/Cargo.toml",
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::copy(Path::new("examples/rust-median").join(file), path).unwrap();
    }
    std::fs::create_dir(dir.join("stats/src")).unwrap();
    std::fs::write(
        dir.join("stats/src/lib.rs"),
        r#"#![no_std]
extern crate alloc;
use alloc::boxed::Box;
#[repr(align(128))]
struct Sample(u8);
pub fn median(bytes: &[u8]) -> Result<u32, u32> {
    let sample = core::hint::black_box(Box::new(Sample(bytes[0])));
    Ok(u32::from(sample.0))
}"#,
    )
    .unwrap();
    let unit = load(dir);
    let bridge = unit.bridge.unwrap();
    let symbol = &unit.visibility.rust.calls[0]
        .native
        .as_ref()
        .unwrap()
        .symbol;
    let exe = dir.join("no-space");
    let probe = format!(
        r#"
#include <stddef.h>
#include <stdint.h>
#include <errno.h>
#include <stdlib.h>
extern uint8_t {symbol}(const uint8_t *, size_t, uint32_t *, uint32_t *);
int posix_memalign(void **ptr, size_t align, size_t size) {{
    if (align != 128 || size != 128) _Exit(1);
    return ENOMEM;
}}
int main(void) {{
    uint8_t input = 4;
    uint32_t ok, err;
    {symbol}(&input, 1, &ok, &err);
    return 2;
}}"#
    );
    distribution::build(&probe, &exe, false, Some(&bridge.archive)).unwrap();
    let status = Command::new(&exe).current_dir(dir).status().unwrap();
    assert_eq!(status.signal(), Some(6));
}

#[test]
fn rust_owner_drops_and_frees_once_per_acquisition() {
    let unit = load("examples/rust-owner");
    let program = compiler::compile_saved(unit.declarations, unit.visibility, false, None).unwrap();
    let mut probe = String::from("#define main owner_program\n");
    probe.push_str(&native::emit(&program, &unit.sources.text).unwrap());
    // The Alunan example checks the destructor count at each exit. Count the
    // underlying box allocations separately, including two simultaneously live boxes.
    probe.push_str(
        r#"
#undef main
#include <errno.h>
static _Alignas(64) unsigned char blocks[6][64];
static int live[6], acquired, released, invalid;
int posix_memalign(void **ptr, size_t align, size_t size) {
    if (acquired >= 6 || align > 64 || size > 64) return ENOMEM;
    live[acquired] = 1;
    *ptr = blocks[acquired++];
    return 0;
}
void free(void *ptr) {
    for (int i = 0; i < acquired; ++i) {
        if (ptr == blocks[i] && live[i]) {
            live[i] = 0;
            ++released;
            return;
        }
    }
    invalid = 1;
}
int main(int argc, char **argv) {
    int code = owner_program(argc, argv);
    if (code) return code;
    return acquired == 6 && released == acquired && !invalid ? 0 : 17;
}
"#,
    );
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("owners");
    distribution::build(&probe, &exe, false, Some(&unit.bridge.unwrap().archive)).unwrap();
    assert_eq!(Command::new(exe).status().unwrap().code(), Some(0));
}

#[test]
fn rust_visitor_stays_on_the_calling_thread_and_restores_the_outer_context() {
    let unit = load_bin("examples/rust-checksum", Some("visitor"));
    let bridge = unit.bridge.unwrap();
    let symbol = &unit.visibility.rust.calls[0]
        .native
        .as_ref()
        .unwrap()
        .symbol;
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("visitor");
    let probe = format!(
        r#"
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
extern uint32_t {symbol}(const uint8_t *, size_t, void *, _Bool (*)(void *, uint32_t));
typedef struct {{ pthread_t thread; unsigned seen; }} State;
static _Bool inner(void *context, uint32_t n) {{
    State *s = context;
    if (!pthread_equal(s->thread, pthread_self()) || n != 255 || s->seen) return 0;
    s->seen++;
    return 0;
}}
static _Bool outer(void *context, uint32_t n) {{
    State *s = context;
    if (!pthread_equal(s->thread, pthread_self()) || n != s->seen + 1) return 0;
    const uint8_t nested[] = {{ 255, 1 }};
    State child = {{ s->thread, 0 }};
    if ({symbol}(nested, 2, &child, inner) != 255 || child.seen != 1) return 0;
    return ++s->seen < 2;
}}
int main(void) {{
    State state = {{ pthread_self(), 0 }};
    const uint8_t input[] = {{ 1, 2, 3 }};
    if ({symbol}(NULL, 0, &state, outer) != 0 || state.seen) return 1;
    if ({symbol}(input, 3, &state, outer) != 3 || state.seen != 2) return 2;
    return 0;
}}"#
    );
    distribution::build(&probe, &exe, false, Some(&bridge.archive)).unwrap();
    assert!(Command::new(&exe).status().unwrap().success());
}

#[test]
fn rust_visitor_preserves_all_error_bits_and_rejects_an_invalid_reply() {
    let unit = load_bin("examples/rust-checksum", Some("visitor"));
    let bridge = unit.bridge.unwrap();
    let symbol = &unit
        .visibility
        .rust
        .calls
        .iter()
        .find(|call| call.path == ["try_visit"])
        .unwrap()
        .native
        .as_ref()
        .unwrap()
        .symbol;
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("reply");
    let probe = format!(
        r#"
#include <stddef.h>
#include <stdint.h>
extern uint8_t {symbol}(const uint8_t *, size_t, void *,
    uint8_t (*)(void *, uint32_t, uint32_t *), uint32_t *, uint32_t *);
typedef struct {{ unsigned calls; uint32_t code; uint8_t reply; }} State;
static uint8_t emit(void *context, uint32_t n, uint32_t *code) {{
    State *s = context;
    s->calls++;
    *code = s->code;
    return s->reply;
}}
int main(int argc, char **argv) {{
    const uint8_t input[] = {{ 1, 2 }};
    State state = {{ 0, 0, argc == 1 ? 2 : 3 }};
    uint32_t sum = 42, error = 44;
    if ({symbol}(input, 2, &state, emit, &sum, &error) != 1) return 1;
    if (state.calls != 1 || sum != 42 || error != 0) return 2;
    state.code = UINT32_MAX;
    if ({symbol}(input, 2, &state, emit, &sum, &error) != 1) return 3;
    if (state.calls != 2 || sum != 42 || error != UINT32_MAX) return 4;
    return 0;
}}"#
    );
    distribution::build(&probe, &exe, false, Some(&bridge.archive)).unwrap();
    assert!(Command::new(&exe).status().unwrap().success());
    let status = Command::new(&exe)
        .arg("invalid")
        .current_dir(tmp.path())
        .status()
        .unwrap();
    assert_eq!(status.signal(), Some(6));
}

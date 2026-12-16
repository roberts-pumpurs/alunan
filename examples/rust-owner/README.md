# Keep a Rust checksum across calls

The [Alunan program](src/main.alu) borrows a checksum to add bytes
and read the current sum. It can move the checksum into `finish` or
release it. The [Rust library](digest/src/lib.rs) counts destructor
calls so the program can check each exit.

In `preview`, `defer state.release()` covers both the normal return
and a failed second `start`. In `sum`, `finish(move state)` consumes
the checksum even when the sum is zero and Rust returns error code 2.
An empty input fails before the caller acquires a checksum.

The [manifest](alunan.toml) selects the system allocator for the
generated Rust box. The caller declares separate permissions to
[allocate and free that box](../../docs/adr/0132-rust-owners.md).

Install the [checksum toolchains](../rust-checksum/README.md#run-both-commands).
Run these commands from the repository root.

```sh
cargo build --locked
cd examples/rust-owner
alu=../../target/debug/alunan
"$alu" check --locked
"$alu" explain --host --locked
"$alu" run --locked
```

The host report lists the requirements for `rust::digest::Checksum.release()`.
The program exits with status 0 after it observes six destructor calls.

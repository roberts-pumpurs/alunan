# 1104. Restore reviewed packages from a private directory

## Which encoder does `issue` call, and why does it need a clock?

```sh
rg -n 'fn main|issue\(' examples/issue-auth/tests/caller/src/main.alu
rg -n 'base64_codec|base64\(|Entropy.fill|MonoNow.now' examples/issue-auth/{alunan.toml,src/lib.alu}
rg -n 'vendor/|versions|review|restore' tests/package-index/verify.py
rg -n 'def (publish|verify|restore)|sha256|rename' scripts/package-index/index.py
```

Follow `issue` to `encode`, then follow `base64_codec` through the
dependency table for `issue_auth` in the proposed lock. Two packages
can have the name `base64`. The test keeps 0.1.0 at `vendor/old`
and gives `issue_auth` a fixture copy at `vendor/base64`. Only the
copy's manifest changes to 0.2.0.
The [encoder](../../examples/base64/src/lib.alu) writes into caller
storage. The [session library](../../examples/issue-auth/src/lib.alu)
draws random bytes and records the issue time. Follow `authorize` to
the second clock read that checks expiry.

## Decision

Keep [vendoring](0217-vendored-sources.md) as the compiler's only input
for these dependencies. Use the [local index](../../scripts/package-index/index.py)
to store copies of reviewed libraries. Each standalone application puts
its libraries in sibling directories under `vendor/`. The caller marks
direct dependencies `vendored = true`. The compiler pins their dependencies
recursively.

Publish a library's `alunan.toml` and the `.alu` files under `src`.
The version 1 JSON archive maps relative paths to UTF-8 text in `files`.
For example, `base64/0.1.0.json` holds the encoder. Repeating a publish
with identical bytes succeeds. Different bytes require a new version.
`versions` lists the available versions. Choose the exact sources
in a separate checkout and run `alunan check` there to create the
candidate lock. No command picks a newer version automatically.

Use Python 3.11 or later. These commands assume that `candidate`
already pins the two unmodified example libraries under `candidate/vendor`.

```sh
tool=scripts/package-index/index.py
index=$(mktemp -d)
python3 -B "$tool" publish "$index" examples/base64
python3 -B "$tool" publish "$index" examples/issue-auth
python3 -B "$tool" versions "$index" base64
(cd candidate && alunan check --locked)
python3 -B "$tool" review "$index" candidate > candidate.json
```

Review the source changes alongside the receipt. The version 1 receipt
records the SHA-256 of the entire lock, the root and each package entry
with its archive's SHA-256. The index compares the archive with the files
in the checked tree. Only the [compiler](../../src/adr_0068_packages.rs)
recomputes the [BLAKE3 pins](../../src/adr_0068_packages/source.rs).
Run the locked checks before review and after restoration.

Before accepting the upgrade, compare the locks and ask the same compiler
for both [host plans](0071-host-environments.md) on the same target.

```sh
(cd current && alunan explain --host --locked) > current.host
(cd candidate && alunan explain --host --locked) > candidate.host
diff -u current/alunan.lock candidate/alunan.lock
diff -u current.host candidate.host
```

Read the `request` chains and the `binding` lines. The session caller
adds `Entropy.fill` and `MonoNow.now` to the Base64 caller's empty plan.
An archive cannot grant either operation. The caller must declare both.

Keep the approved receipt with the application source, manifest and lock.
Restore into a fresh copy called `app` without a `vendor` directory.

```sh
python3 -B "$tool" restore "$index" app candidate.json
(cd app && alunan check --locked && alunan build --locked)
```

Restore compares the receipt byte for byte with the one it derives from
the lock and the archives. Even reformatting the receipt breaks the match.
The tool checks manifest edges against the lock and stages all libraries
before renaming the directory to `vendor`. An existing partial tree
blocks restoration. The restored application can move and build without
the index.

## Tradeoffs

The receipt requires a trusted initial checkout and a separate review
of the application. Neither digest authenticates a publisher. Someone
who can replace both the reviewed files and the receipt can change the
program. The index stores no signing keys and contacts no service.
The flat layout preserves relative paths but requires packages to agree
on their sibling directory names.

Run the [offline check](../../tests/package-index/verify.py) with
`python3 -B tests/package-index/verify.py "$(command -v alunan)"`.

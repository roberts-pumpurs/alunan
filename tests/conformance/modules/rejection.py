"""Check imports and locked package identities from the issue-auth caller."""

import json
import subprocess


def rejections(alunan, examples):
    auth = examples / "issue-auth"
    codec = examples / "base64"
    caller = auth / "tests/caller"
    main = caller / "src/main.alu"
    lock = caller / "alunan.lock"
    original = lock.read_bytes()

    def check(*, error=None, stderr="", locked=True):
        flags = ["--locked"] if locked else []
        result = subprocess.run([alunan, "check", "--json", *flags], cwd=caller,
                                input=b"", capture_output=True, timeout=120, check=False)
        status = 2 if stderr else 1 if error else 0
        if result.returncode != status or result.stderr != stderr.encode():
            raise AssertionError((status, stderr, result))
        if stderr:
            if result.stdout:
                raise AssertionError(result)
            return
        diagnostics = []
        if error:
            start, token, message = error
            diagnostics.append({"path": str(main), "start": start, "end": start + len(token),
                                    "message": message, "related": []})
        report = json.loads(result.stdout)
        if report != {"version": 1, "diagnostics": diagnostics}:
            raise AssertionError((diagnostics, report))

    source = "// café\n".encode() + main.read_bytes()
    main.write_bytes(source)
    check()

    library = auth / "src/lib.alu"
    public = library.read_bytes()
    library.write_bytes(public.replace(b"pub fn authorize", b"fn authorize"))
    check(error=(source.index(b"authorize"), b"authorize",
                 f"private item authorize in {library}"))
    library.write_bytes(public)

    transitive = source.replace(b"use issue_auth", b"use base64_codec::base64;\nuse issue_auth")
    main.write_bytes(transitive)
    check(error=(transitive.index(b"base64;"), b"base64", "unresolved name base64_codec"))
    imported = source.replace(b"use issue_auth", b"use issue_auth::base64;\nuse issue_auth")
    main.write_bytes(imported)
    check(error=(imported.index(b"base64;"), b"base64", f"private item base64 in {library}"))
    library.write_bytes(public.replace(b"use base64_codec::", b"pub use base64_codec::"))
    check()
    library.write_bytes(public)
    main.write_bytes(source)

    manifest = auth / "alunan.toml"
    declared = manifest.read_bytes()
    manifest.write_bytes(declared.replace(b'package = "base64"', b'package = "base64_codec"'))
    dependency = codec / "alunan.toml"
    check(stderr=f"{caller}/alunan.toml: dependencies.issue_auth\n"
                 f"{manifest}: dependencies.base64_codec\n"
                 f"{dependency}: expected base64_codec, found base64\n")
    manifest.write_bytes(declared)
    check()

    old, new = b'version = "0.1.0"', b'version = "0.1.1"'
    dependency.write_bytes(dependency.read_bytes().replace(old, new))
    check(stderr=f"{lock} is missing or stale under --locked\n")
    if lock.read_bytes() != original:
        raise AssertionError("--locked changed the caller lock")
    check(locked=False)
    name = b'name = "base64"\n'
    updated = original.replace(name + old, name + new)
    if updated == original or lock.read_bytes() != updated:
        raise AssertionError(("expected only the base64 version to change", lock.read_bytes()))
    check()
    print("issue-auth caller rejected three imports, a wrong package name and a stale lock")

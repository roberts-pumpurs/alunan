import json
import shutil
import subprocess
from pathlib import Path

MAIN = """use issue_auth::issue;
use std::random::Entropy;
use std::time::MonoNow;

fn main(argv: &[Bytes]) -> Int needs Entropy, MonoNow {
    let mut reader = [0u8; 31];
    let mut editor = [0u8; 31];
    match issue(&mut reader, &mut editor) { Ok(_) => 0, Err(_) => 1, }
}
"""


def label(path, text, message, through=None):
    data = path.read_bytes()
    start = data.index(text.encode())
    last = (through or text).encode()
    end = data.index(last, start) + len(last)
    return {"path": str(path.resolve()), "start": start, "end": end, "message": message}


def declarations(alunan):
    examples = Path(__file__).resolve().parents[3] / "examples"
    for package in ("issue-auth", "base64"):
        shutil.copytree(examples / package / "src", Path(package) / "src")
        shutil.copyfile(examples / package / "alunan.toml", Path(package) / "alunan.toml")
    caller = Path("issue-auth/tests/caller")
    (caller / "src").mkdir(parents=True)
    for name in ("alunan.toml", "alunan.lock"):
        shutil.copyfile(examples / caller / name, caller / name)
    main = caller / "src/main.alu"
    main.write_text(MAIN)
    library = Path("issue-auth/src/lib.alu")
    source = library.read_text()

    def check(primary=None, *related):
        result = subprocess.run([alunan, "check", "--json", "--locked"], cwd=caller,
                                input=b"", capture_output=True, timeout=120, check=False)
        if result.returncode != (1 if primary else 0) or result.stderr:
            raise AssertionError(result)
        diagnostics = [dict(primary, related=list(related))] if primary else []
        expected = {"version": 1, "diagnostics": diagnostics}
        report = json.loads(result.stdout)
        if report != expected:
            raise AssertionError((expected, report))

    check()
    both = "needs Entropy, MonoNow"
    for missing, remaining, operation, call in (
        ("Entropy", "needs MonoNow", "Entropy.fill", "Entropy.fill(&mut keys)"),
        ("MonoNow", "needs Entropy", "MonoNow.now", "MonoNow.now()"),
    ):
        library.write_text(source.replace(both, remaining, 1))
        check(label(library, call, f"{operation} requires {missing}"),
              label(library, "fn issue(", f"issue does not declare {missing}", through=remaining))
        library.write_text(source)

        main.write_text(MAIN.replace(both, remaining))
        check(label(main, "issue(&mut reader, &mut editor)", f"issue requires {missing}"),
              label(main, "fn main(", f"main does not declare {missing}", through=remaining),
              label(library, "fn issue(", "issue declares its effects here", through=both))
        main.write_text(MAIN)
    print("issue_auth passed. Removing Entropy or MonoNow from issue or main failed as expected.")

"""Count literal text matches in Alunan sources before byte references."""
import subprocess

revision = "f88e298"
files = subprocess.check_output(
    ["git", "ls-tree", "-r", "--name-only", revision], text=True
).splitlines()
programs = [f for f in files if f.endswith(".alu")]
print(revision, len(programs), "programs")


def hits(token):
    result = subprocess.run(
        ["git", "grep", "-F", "-o", "-h", token, revision, "--", "*.alu"],
        capture_output=True,
        check=False,
    )
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr)
    return len(result.stdout.splitlines())


for name, read, write, tokens in [
    ("prefix", "*{}", "{} = {}", ["*"]),
    ("postfix", "{}.*", "{} = {}", [".*"]),
    ("property", "{}.value", "{} = {}", [".value"]),
    ("read/write", "{}.read()", "{}.write({})", [".read(", ".write("]),
    ("get/set", "{}.get()", "{}.set({})", [".get(", ".set("]),
]:
    target = "a" if len(tokens) == 2 else read.format("a")
    other = "b" if len(tokens) == 2 else read.format("b")
    swap = " ".join([
        f"let old = {read.format('a')};",
        write.format(target, read.format("b")) + ";",
        write.format(other, "old") + ";",
    ])
    print(name, len(swap), {t: hits(t) for t in tokens}, swap)

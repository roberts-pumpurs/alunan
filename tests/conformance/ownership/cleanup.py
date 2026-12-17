import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
TESTS = HERE.parents[1]


def build_probe(alunan, invoke):
    code = invoke(alunan, "dump-c", "cleanup.alu").decode()
    arena = (TESTS.parent / "src/adr_0039_native_backend/arena.c").read_text()
    prefix, body = code.split(arena)
    counters = (TESTS / "native_arena.c").read_text()
    Path("probe.c").write_text(f"""#define main run_program
{prefix}{arena}
static int sizes[] = {{1, 1}};
{counters}
{body}
#undef main
int main(int argc, char **argv) {{
    sizes[1] = atoi(argv[1]);
    int status = run_program(argc - 1, argv + 1);
    check_arena(strlen(getenv("ALUNAN_TEST_ARENA_ORDER")), 1);
    return status;
}}
""")
    cc = ["zig", "cc"] if sys.platform == "linux" else ["cc"]
    invoke(*cc, "probe.c", "-o", "probe")


def cleanup(alunan, invoke):
    source = (HERE / "cleanup.alu").read_text()
    first = "    defer String.free(move first, alloc);\n"
    second = "    defer String.free(move second, alloc);\n"
    mutant = source.replace(first + second, second + first)
    for name, program, order in [("original", source, "21"), ("mutant", mutant, "12")]:
        Path("cleanup.alu").write_text(program)
        invoke(alunan, "build", "cleanup.alu", "-o", "native")
        build_probe(alunan, invoke)
        for args, size, status, expected, releases in [
            ([], "1", 0, b"A\nB\ndone\n", order),
            (["early"], "1", 0, b"A\ndone\n", order),
            (["too", "long"], "2", 1, b"full\n", "1"),
        ]:
            interpreted = invoke(alunan, "run", "cleanup.alu", "--", *args, status=status)
            native = invoke("./native", *args, status=status)
            probe = invoke("env", f"ALUNAN_TEST_ARENA_ORDER={releases}", "./probe", size,
                           *args, status=status)
            if (interpreted, native, probe) != (expected, expected, expected):
                raise AssertionError((name, args, expected, interpreted, native, probe))
            print(f"cleanup {name} {args} exit {status}, stdout {expected!r}, native frees {releases}")

    moved = TESTS / "programs/deferred-owner-moved.alu"
    report = json.loads(invoke(alunan, "check", "--json", moved, status=1))
    data = moved.read_bytes()

    def label(expression, message):
        start = data.rindex(expression)
        return dict(path=str(moved), start=start, end=start + len(expression), message=message)

    expected = label(b"move message", "owner already reserved by defer")
    expected["related"] = [label(b"release(move message, alloc)", "scheduled release")]
    if report["version"] != 1 or report["diagnostics"] != [expected]:
        raise AssertionError((expected, report))

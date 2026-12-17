"""Measure the checked xorCycle and four-byte controls from the repository root."""

import argparse
import hashlib
import json
import math
import os
import platform
import re
import resource
import subprocess as sp
import sys
import time
from pathlib import Path
from statistics import median

HERE = Path("scripts/masking")
MASK = HERE / "mask.alu"
LENGTHS = (16383, 16384, 16385)
CLANG = ["clang", "-O2"]
REMARKS = [
    "-Rpass=loop-vectorize",
    "-Rpass-analysis=loop-vectorize",
    "-Rpass-missed=loop-vectorize",
]


def child_cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def build(command, **streams):
    cpu = child_cpu()
    start = time.perf_counter_ns()
    sp.run(command, check=True, **streams)
    return {
        "command": command,
        "wall_ns": time.perf_counter_ns() - start,
        "cpu_ns": round((child_cpu() - cpu) * 1e9),
    }


def adapter(dump):
    functions = re.findall(
        r"^// zzAluLib_core_bytes_xorCycle at line .*\n"
        r"static uint8_t (f\d+)\(Array v0, Bytes v1\) \{",
        dump,
        re.MULTILINE,
    )
    if len(functions) != 1:
        raise SystemExit("Expected one checked xorCycle definition in dump.c")
    return f"""static int alunan_fixture_main(int, char **);
#define main alunan_fixture_main
#include "dump.c"
#undef main

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key) {{
    {functions[0]}((Array){{dest, length}}, (Bytes){{key, 4}});
}}
"""


def measure(executables):
    names = list(executables)
    # Complete rotations give each candidate the same number of first starts.
    rotations = math.ceil(7 / len(names))
    for r in range(rotations * len(names)):
        first = r % len(names)
        for length in LENGTHS:
            for name in names[first:] + names[:first]:
                command = [executables[name], str(length)]
                passes, wall, cpu = map(int, sp.check_output(command).split())
                size = passes * length
                yield {
                    "round": r + 1,
                    "variant": name,
                    "length": length,
                    "command": command,
                    "passes": passes,
                    "bytes": size,
                    "wall_ns": wall,
                    "cpu_ns": cpu,
                    "wall_GB_s": size / wall,
                    "cpu_GB_s": size / cpu,
                }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("alunan", type=Path)
    parser.add_argument("--output", type=Path, required=True, help="Fresh results directory")
    parser.add_argument("--mlir", type=Path, help="Prebuilt object exporting alunan_xor4")
    args = parser.parse_args()
    out = args.output
    if out.exists() and any(out.iterdir()):
        parser.error("--output must be a new or empty directory")
    out.mkdir(parents=True, exist_ok=True)
    os.environ.update(
        HOME=str(out.resolve()),
        TMPDIR=str(out.resolve()),
        CLANG_MODULE_CACHE_PATH=str(out.resolve() / "modules"),
    )
    alu = args.alunan.resolve()
    dump = out / "dump.c"
    checked = out / "checked.c"
    with dump.open("wb") as stream:
        emission = build([alu, "dump-c", MASK], stdout=stream)
    checked.write_text(adapter(dump.read_text()))

    sources = {
        "checked": checked,
        "scalar": HERE / "scalar.c",
        "specialized": HERE / "specialized.c",
        "bench": HERE / "bench.c",
    }
    objects = {}
    compilation = {}
    for name, source in sources.items():
        flags = ["-fno-vectorize", "-fno-slp-vectorize"] if name == "scalar" else []
        obj = out / f"{name}.o"
        with (out / f"{name}.remarks").open("wb") as stream:
            compilation[name] = build(
                [*CLANG, "-std=c11", *flags, *REMARKS, "-c", source, "-o", obj], stderr=stream
            )
        objects[name] = obj
    driver = objects.pop("bench")
    if args.mlir:
        objects["mlir"] = args.mlir

    verify = [sys.executable, "-B", HERE / "verify.py", alu, *objects.values()]
    verification = sp.check_output(verify, text=True)
    print(verification, end="", flush=True)

    disassembly = {}
    links = {}
    executables = {}
    for name, obj in objects.items():
        disassembly[name] = ["objdump", "-d", "-t", obj]
        with (out / f"{name}.asm").open("wb") as stream:
            sp.run(disassembly[name], stdout=stream, check=True)
        exe = out / name
        links[name] = build([*CLANG, driver, obj, "-o", exe])
        executables[name] = exe

    files = [
        HERE / "bench.py",
        alu,
        MASK,
        HERE / "verify.py",
        HERE / "verify.c",
        Path("src/library/bytes.alu"),
        dump,
        *sources.values(),
        driver,
        *objects.values(),
        *executables.values(),
    ]
    report = {
        "version": 1,
        "command": [sys.executable, "-B", *sys.argv],
        "revision": sp.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "sha256": {str(path): hashlib.sha256(path.read_bytes()).hexdigest() for path in files},
        "host": platform.platform(),
        "cpu_count": os.cpu_count(),
        "load": os.getloadavg(),
        "cpu": sp.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
        if sys.platform == "darwin"
        else platform.processor(),
        "clang": sp.check_output(["clang", "--version"], text=True).strip(),
        "method": "One fresh process per sample. Rotate the first variant each round. "
        "Each process warms up with 256 calls on one buffer. Byte i starts "
        "at i modulo 256. The key is 37 fa 21 3d in hex. Both pointers "
        "start one byte past 16-byte alignment. Odd passes mask at least 256 MiB. "
        "Check every byte after timing. GB/s counts payload bytes per nanosecond.",
        "build_method": "One invocation per step. CPU includes child user and system time. "
        "dump-c includes checking. Compilation includes optimization and "
        "object emission. Any MLIR object is supplied separately.",
        "dump": emission,
        "compile": compilation,
        "verify": verify,
        "verification": verification,
        "disassemble": disassembly,
        "link": links,
        "samples": list(measure(executables)),
    }
    result = out / "results.json"
    result.write_text(json.dumps(report, indent=2, default=str) + "\n")
    print(result)
    print("bytes  variant       median [min, max] GB/s, wall then process CPU")
    for length in LENGTHS:
        for name in objects:
            rows = [s for s in report["samples"] if s["length"] == length and s["variant"] == name]
            print(f"{length}  {name:12}", end="")
            for clock in ("wall_GB_s", "cpu_GB_s"):
                rates = [s[clock] for s in rows]
                print(f"  {median(rates):6.2f} [{min(rates):.2f}, {max(rates):.2f}]", end="")
            print()


if __name__ == "__main__":
    main()

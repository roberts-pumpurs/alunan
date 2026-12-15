"""Measure checked functions, peak RSS and time with one live trait call."""
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def source(n):
    yield "trait Test { fn ok(&self) -> Bool; }"
    for i in range(n):
        yield f"struct Item{i} {{ flag: Bool }}"
        yield f"impl Test for Item{i} {{ fn ok(&self) -> Bool {{ self.flag }} }}"
        yield f"fn apply{i}<T: Test>(t: &T) -> Bool {{ t.ok() }}"
    yield """fn main(args: &[Bytes]) -> Int {
    let item = Item0 { flag: true };
    if apply0(&item) { 0 } else { 1 }
}"""


with tempfile.TemporaryDirectory() as d:
    file = Path(d) / 'scale.alu'
    for n in (1, 16, 64, 128):
        file.write_text('\n'.join(source(n)))
        for compiler in sys.argv[1:] or ['target/release/alunan']:
            def run(verb):
                return subprocess.run(
                    ['/usr/bin/time', '-l', compiler, verb, file],
                    capture_output=True, check=True, text=True,
                )
            functions = run('dump-ir').stdout.count('fn ')
            assert run('run').stdout == ''
            elapsed = []
            results = []
            for _ in range(7):
                start = time.perf_counter_ns()
                results.append(run('check').stderr)
                elapsed.append((time.perf_counter_ns() - start) / 1e6)
            rss = [int(re.search(r'(\d+)\s+maximum resident', x)[1]) for x in results]
            print(n, compiler, functions, 'functions', statistics.median(elapsed),
                  'ms', statistics.median(rss), 'bytes peak RSS')

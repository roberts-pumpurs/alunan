"""Run python3 -B scripts/build-phases/test_measure.py."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from measure import TARGETS, measure

COMPILER = r"""#!/bin/sh
set -eu
case "$ALUNAN_PHASE_FILE" in /*) ;; *) exit 1 ;; esac
test ! -e "$ALUNAN_PHASE_FILE"
dir="$HOME/Library/Caches/alunan/proofs-v1/root"
mkdir -p "$dir"
warm=0
if test -e "$dir/cache"; then warm=1; fi
touch "$dir/cache"
printf 'parse\t2\ncheck\t%s\nparse\t3\n' "$warm" >> "$ALUNAN_PHASE_FILE"
if grep -q 'fn broken' src/main.alu; then
    echo "expected Int, found Bool" >&2
    exit 2
fi
printf '#!/bin/sh\n' > "$6"
if grep -q 'Stdout.write(name)' src/main.alu; then
    echo 'printf check' >> "$6"
else
    echo 'echo check' >> "$6"
fi
chmod +x "$6"
"""


class MeasureTests(unittest.TestCase):
    def run_tasks(self, script):
        with TemporaryDirectory() as temp:
            work = Path(temp).resolve()
            compiler = work / "compiler"
            compiler.write_text(script)
            compiler.chmod(0o700)
            return measure(compiler, next(t for t in TARGETS if t.binary == "tasks"), work)

    def test_only_three_samples_and_no_phase_carryover(self):
        rows = self.run_tasks(COMPILER)
        self.assertEqual([row["state"] for row in rows], ["clean", "unchanged", "edit"])
        self.assertEqual(
            [row["phases_ns"] for row in rows],
            [{"parse": 5, "check": warm} for warm in (0, 1, 1)],
        )

    def test_stale_output_with_successful_status_fails(self):
        with self.assertRaisesRegex(AssertionError, "tasks edit"):
            self.run_tasks(COMPILER.replace("printf check", "echo check"))

    def test_bad_edit_diagnostics_must_survive_cache_deletion(self):
        with self.assertRaisesRegex(AssertionError, "clean-bad"):
            self.run_tasks(COMPILER.replace("expected Int, found Bool", "expected Int, found Bool $warm"))


if __name__ == "__main__":
    unittest.main()

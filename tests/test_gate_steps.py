# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""werkzeug/tor.sh runs its steps side by side, and none of them gets lost.

The script of this tree runs in a throwaway tree whose steps are small
programs, so every step can be made red, slow or stuck on its own.
"""

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STEPS = ("service", "fetch", "fences", "hooks", "gate")

# Every step leaves a mark when it starts and says its name; what it does then
# comes from the environment. "meet" waits until all five have started.
STEP = """
touch "$MARKS/{name}"
if [ "${{MEET:-}}" = 1 ]; then
    for i in $(seq 100); do [ "$(ls "$MARKS" | wc -l)" -eq 5 ] && break; sleep 0.1; done
    [ "$(ls "$MARKS" | wc -l)" -eq 5 ] || {{ echo "{name} was alone"; exit 9; }}
fi
echo "says {name}"
[ "${{STUCK:-}}" = "{name}" ] && exec sleep 60
[ "${{RED:-}}" = "{name}" ] && exit 1
exit 0
"""


class GateSteps(unittest.TestCase):
    def setUp(self):
        self.tree = Path(tempfile.mkdtemp(prefix="gate-steps-"))
        self.addCleanup(shutil.rmtree, self.tree, True)
        (self.tree / "werkzeug" / "haken").mkdir(parents=True)
        (self.tree / "tests").mkdir()
        (self.tree / "marks").mkdir()
        shutil.copy(ROOT / "werkzeug" / "tor.sh", self.tree / "werkzeug" / "tor.sh")
        self.step("werkzeug/bau.sh", "#!/bin/bash\ncase \"$*\" in *abruf*) %s ;; *) %s ;; esac\n"
                  % (STEP.format(name="fetch"), STEP.format(name="service")))
        self.step("werkzeug/haken/test-haken.sh", "#!/bin/bash\n" + STEP.format(name="hooks"))
        self.step("werkzeug/haken/test-server.sh", "#!/bin/bash\n" + STEP.format(name="gate"))
        self.step("fences.sh", "#!/bin/bash\n" + STEP.format(name="fences"))
        (self.tree / "tests" / "__init__.py").write_text("", encoding="utf-8")
        (self.tree / "tests" / "test_small.py").write_text(
            "import subprocess, unittest\n"
            "class Small(unittest.TestCase):\n"
            "    def test_step(self):\n"
            "        self.assertEqual(subprocess.run(['./fences.sh']).returncode, 0)\n", encoding="utf-8")

    def step(self, path, text):
        target = self.tree / path
        target.write_text(text, encoding="utf-8")
        target.chmod(0o755)

    def gate(self, **more):
        env = dict(os.environ, MARKS=str(self.tree / "marks"), **more)
        log = self.tree / "run.log"
        done = subprocess.run([str(self.tree / "werkzeug" / "tor.sh"), str(log)], env=env,
                              capture_output=True, text=True, timeout=50)
        return done.returncode, log.read_text(encoding="utf-8"), Path(str(log) + ".gate").read_text(encoding="utf-8")

    def lines(self, log):
        """What the gate says of each step: name to (exit code, seconds)."""
        return {name: (int(code), int(seconds)) for name, code, seconds in
                re.findall(r"^step (\w+): exit (\d+), (\d+) s$", log, re.M)}

    def test_all_green_is_green_and_every_step_has_its_line(self):
        code, log, gate = self.gate()
        self.assertEqual(code, 0, log)
        self.assertEqual({n: c for n, (c, _) in self.lines(log).items()}, dict.fromkeys(STEPS, 0), log)
        self.assertIn("says gate", gate)
        self.assertNotIn("says gate", log, "the witnesses of the server keep their own log")

    def test_the_outputs_stand_in_a_fixed_order(self):
        _, log, _ = self.gate()
        self.assertEqual(re.findall(r"^says (\w+)$", log, re.M), ["service", "fetch", "fences", "hooks"])

    def test_one_red_step_makes_the_gate_red_and_the_others_still_run(self):
        for red in STEPS:
            with self.subTest(red=red):
                for mark in (self.tree / "marks").iterdir():
                    mark.unlink()
                code, log, _ = self.gate(RED=red)
                self.assertEqual(code, 1, log)
                self.assertEqual({n for n, (c, _) in self.lines(log).items() if c != 0}, {red}, log)
                self.assertEqual({m.name for m in (self.tree / "marks").iterdir()}, set(STEPS))

    def test_the_steps_run_side_by_side(self):
        code, log, gate = self.gate(MEET="1")
        self.assertEqual(code, 0, log + gate)

    def test_a_stuck_step_ends_at_the_limit_and_is_red(self):
        for stuck in ("service", "gate"):
            with self.subTest(stuck=stuck):
                code, log, _ = self.gate(STUCK=stuck, GATE_STEP_LIMIT="2")
                self.assertEqual(code, 1, log)
                self.assertEqual(self.lines(log)[stuck][0], 124, log)


if __name__ == "__main__":
    unittest.main()

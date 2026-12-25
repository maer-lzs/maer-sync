# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""werkzeug/tor.sh runs its steps side by side, counts what each measured, and
none of them gets lost.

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
def rust(passed, ignored=0, before=""):
    """What a Rust test file prints, with the output that stands in front of its result."""
    return (f"running {passed + ignored} tests\n{before}test result: ok. {passed} passed; 0 failed; "
            f"{ignored} ignored; 0 measured; 0 filtered out; finished in 0.01s")


#: How each program ends when it measured something, and how many cases.
SAYS = {"service": (rust(3, 1) + "\n" + rust(4), 7),
        "fetch": (rust(2), 2),
        "fences": ("", 1),
        "hooks": ("cases: 5, failures: 0", 5),
        "gate": ("cases: 6, failures: 0", 6)}

# Every step leaves a mark when it starts and says its name; what it does then
# comes from the environment. "meet" waits until all five have started.
STEP = """
touch "$MARKS/{name}"
if [ "${{MEET:-}}" = 1 ]; then
    for i in $(seq 100); do [ "$(ls "$MARKS" | wc -l)" -eq 5 ] && break; sleep 0.1; done
    [ "$(ls "$MARKS" | wc -l)" -eq 5 ] || {{ echo "{name} was alone"; exit 9; }}
fi
echo "says {name}, gate ${{MAER_SYNC_GATE:-unset}}"
if [ "${{INSTEAD:-}}" = "{name}" ]; then
    printf %s "$TEXT"
    [ -z "${{ASIDE:-}}" ] || printf '%s\n' "$ASIDE" >&2
    echo "${{REST:-}}"
elif [ "${{SILENT:-}}" != "{name}" ]; then echo "{says}"; fi
[ "${{LOST:-}}" = "{name}" ] && {{ read -r _ _ _ shell _ < "/proc/$PPID/stat"; kill -9 "$shell"; }}
[ "${{STUCK:-}}" = "{name}" ] && exec sleep 60
[ "${{RED:-}}" = "{name}" ] && exit "${{CODE:-1}}"
exit 0
"""


def step_text(name):
    return STEP.format(name=name, says=SAYS[name][0])


class GateSteps(unittest.TestCase):
    def setUp(self):
        self.tree = Path(tempfile.mkdtemp(prefix="gate-steps-"))
        self.addCleanup(shutil.rmtree, self.tree, True)
        (self.tree / "werkzeug" / "haken").mkdir(parents=True)
        (self.tree / "tests").mkdir()
        (self.tree / "marks").mkdir()
        shutil.copy(ROOT / "werkzeug" / "tor.sh", self.tree / "werkzeug" / "tor.sh")
        self.step("werkzeug/bau.sh", "#!/bin/bash\ncase \"$*\" in *abruf*) %s ;; *) %s ;; esac\n"
                  % (step_text("fetch"), step_text("service")))
        self.step("werkzeug/haken/test-haken.sh", "#!/bin/bash\n" + step_text("hooks"))
        self.step("werkzeug/haken/test-server.sh", "#!/bin/bash\n" + step_text("gate"))
        self.step("fences.sh", "#!/bin/bash\n" + step_text("fences"))
        (self.tree / "tests" / "__init__.py").write_text("", encoding="utf-8")
        (self.tree / "tests" / "test_small.py").write_text(
            "import os, subprocess, unittest\n"
            "class Small(unittest.TestCase):\n"
            "    def test_step(self):\n"
            "        self.assertEqual(subprocess.run(['./fences.sh']).returncode, 0)\n"
            "        if os.environ.get('GLUED'):\n"
            "            import sys\n"
            "            sys.stderr.write = lambda text, write=sys.stderr.write: write(text.replace('OK', 'x OK'))\n"
            "            self.skipTest('its last line does not start a line')\n"
            "        if os.environ.get('SILENT') == 'fences':\n"
            "            self.skipTest('nothing to ask here')\n", encoding="utf-8")

    def step(self, path, text):
        target = self.tree / path
        target.write_text(text, encoding="utf-8")
        target.chmod(0o755)

    def gate(self, **more):
        env = {k: v for k, v in os.environ.items() if k != "MAER_SYNC_GATE"}
        env.update(more, MARKS=str(self.tree / "marks"))
        log = self.tree / "run.log"
        done = subprocess.run([str(self.tree / "werkzeug" / "tor.sh"), str(log)], env=env,
                              capture_output=True, text=True, timeout=50)
        return done.returncode, log.read_text(encoding="utf-8"), Path(str(log) + ".gate").read_text(encoding="utf-8")

    def lines(self, log):
        """What the gate says of each step: name to (exit code, cases)."""
        return {name: (int(code), int(cases)) for name, code, cases in
                re.findall(r"^step (\w+): exit (\d+), \d+ s, (\d+) cases$", log, re.M)}

    def test_all_green_is_green_and_every_step_has_its_line(self):
        code, log, gate = self.gate()
        self.assertEqual(code, 0, log)
        self.assertEqual(self.lines(log), {name: (0, cases) for name, (_, cases) in SAYS.items()}, log)
        self.assertEqual(log.splitlines()[-1], "cases in all: 21")
        self.assertIn("says gate", gate)
        self.assertNotIn("says gate", log, "the witnesses of the server keep their own log")

    def test_the_outputs_stand_in_a_fixed_order(self):
        _, log, _ = self.gate()
        self.assertEqual(re.findall(r"^says (\w+),", log, re.M), ["service", "fetch", "fences", "hooks"])

    def test_one_red_step_makes_the_gate_red_and_the_others_still_run(self):
        for red in STEPS:
            with self.subTest(red=red):
                for mark in (self.tree / "marks").iterdir():
                    mark.unlink()
                code, log, _ = self.gate(RED=red)
                self.assertEqual(code, 1, log)
                self.assertEqual({n for n, (c, _) in self.lines(log).items() if c != 0}, {red}, log)
                self.assertEqual({m.name for m in (self.tree / "marks").iterdir()}, set(STEPS))

    def test_a_step_that_measured_nothing_is_red(self):
        # Every program ends with 0 here; only the count tells.
        for silent in STEPS:
            with self.subTest(silent=silent):
                code, log, _ = self.gate(SILENT=silent)
                self.assertEqual(code, 1, log)
                self.assertEqual({n for n, (_, cases) in self.lines(log).items() if cases == 0}, {silent}, log)

    def test_a_result_behind_other_output_is_counted(self):
        # cargo and the test program speak on two streams, and the word cargo
        # begins its next line with arrives in front of the result.
        for before in ("     Running", "a line without its end", "test result ", "a line without its end\ttest a ... ok "):
            with self.subTest(before=before):
                text = rust(3) + "\n" + rust(9, 1, before)
                for name in ("service", "fetch"):
                    code, log, _ = self.gate(INSTEAD=name, TEXT=text)
                    self.assertEqual((code, self.lines(log)[name]), (0, (0, 12)), log)

    def test_a_result_cut_by_the_other_stream_is_counted(self):
        # cargo names the next file on stderr while the result before it is
        # still on its way on stdout. The cases left out stay named.
        head, rest = rust(9, 1).split(". 9 passed")
        for name in ("service", "fetch"):
            with self.subTest(name=name):
                code, log, _ = self.gate(INSTEAD=name, TEXT=rust(3) + "\n" + head, ASIDE="     Running tests/next.rs", REST=". 9 passed" + rest)
                self.assertEqual((code, self.lines(log)[name]), (0, (0, 12)), log)
                self.assertIn("test result: ok. 9 passed; 0 failed; 1 ignored", log)

    def test_a_result_on_the_other_stream_stands_for_none(self):
        # A test program that ends before its result, and a line on stderr
        # that looks like the one it owes. Every program ends with 0 here.
        owed = rust(9).split("\n")[1]
        for aside in (owed, "error: test failed, to rerun pass `--test next`", "running 0 tests\n" + owed):
            for name in ("service", "fetch"):
                with self.subTest(aside=aside, name=name):
                    code, log, _ = self.gate(INSTEAD=name, TEXT=rust(3) + "\nrunning 9 tests\n", ASIDE=aside)
                    self.assertEqual((code, self.lines(log)[name]), (1, (0, 0)), log)
                    self.assertRegex(log, rf"(?m)^step {name}: the results do not add up: 2 files announced 12 cases, 1 green results name 3$")

    def test_what_a_step_says_aside_stands_in_the_log(self):
        for name in ("service", "fetch", "hooks"):
            with self.subTest(name=name):
                _, log, _ = self.gate(INSTEAD=name, TEXT="", ASIDE="error[E0308]: mismatched types")
                self.assertRegex(log, r"(?m)^error\[E0308\]: mismatched types$")

    def test_the_exit_code_of_a_step_arrives_as_it_is(self):
        # What it counted is green and complete; only the program is not.
        for name in STEPS:
            if name == "fences":
                continue  # its program is unittest, which has a code of its own
            with self.subTest(name=name):
                code, log, _ = self.gate(RED=name, CODE="101")
                self.assertEqual((code, self.lines(log)[name]), (1, (101, SAYS[name][1])), log)

    def test_two_results_on_one_line_are_both_counted(self):
        (first, a), (second, b) = rust(3).split("\n"), rust(9, 1).split("\n")
        code, log, _ = self.gate(INSTEAD="service", TEXT=f"{first}{second}\n{a}{b}")
        self.assertEqual((code, self.lines(log)["service"]), (0, (0, 12)), log)

    def test_results_that_do_not_add_up_are_red(self):
        # Every program ends with 0 here. A result that is cut by other output
        # or missing shows against the cases its file announced.
        whole = rust(9)
        for text in (whole.replace("test result", "test re x sult"), whole.replace("ok. 9", "ok. x 9"),
                     whole.replace("ok. 9", "ok. 8"), whole.replace("running 9 tests", ""),
                     whole.replace("running 9", "running 10"), whole.split("\n")[0],
                     whole.replace("ok. 9 passed; 0 failed", "FAILED. 8 passed; 1 failed"),
                     whole.replace("0 failed", "1 failed").replace("ok. 9", "ok. 8"), whole.replace("0 failed", "1 failed"), "running 0 tests"):
            with self.subTest(text=text):
                code, log, _ = self.gate(INSTEAD="service", TEXT=rust(3) + "\n" + text)
                self.assertEqual((code, self.lines(log)["service"]), (1, (0, 0)), log)
                self.assertRegex(log, r"(?m)^step service: the results do not add up: ")
                self.assertNotIn("cases in all", log)

    def test_fences_whose_last_line_cannot_be_read_are_red(self):
        # The cases they left out stand in that line.
        code, log, _ = self.gate(GLUED="1")
        self.assertIn("x OK", log)
        self.assertEqual((code, self.lines(log)["fences"]), (1, (0, 0)), log)

    def test_a_step_that_leaves_no_result_is_red(self):
        # The shell that would write down the exit code is gone; the count alone is green.
        if not Path("/proc/self/stat").exists():
            self.skipTest("no /proc here, so the shell above a step cannot be found")
        code, log, _ = self.gate(LOST="hooks")
        self.assertEqual((code, self.lines(log)["hooks"]), (1, (125, 5)), log)

    def test_a_red_step_gives_no_count_for_the_whole(self):
        for more in ({"RED": "hooks"}, {"SILENT": "gate"}):
            with self.subTest(**more):
                self.assertNotIn("cases in all", self.gate(**more)[1])

    def test_the_service_step_knows_that_it_runs_in_the_gate(self):
        # A case of the service that this host cannot run is red there
        # instead of leaving itself out.
        _, log, gate = self.gate()
        self.assertEqual(re.findall(r"^says (\w+), gate (\S+)$", log + gate, re.M),
                         [("service", "1"), ("fetch", "unset"), ("fences", "unset"), ("hooks", "unset"), ("gate", "unset")])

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

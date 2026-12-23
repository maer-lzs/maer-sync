# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""werkzeug/vor-dem-commit.sh says "clear to commit" only for a measured run.

It adds the tree and runs the one gate there is, werkzeug/tor.sh. Each case
runs both scripts as they are in a throwaway checkout whose steps are small
programs.
"""
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

from tests import gitquery

ROOT = pathlib.Path(__file__).resolve().parent.parent

# Answers per package, and like cargo it moves a lock file that is behind
# unless it is told that the lock file holds.
BUILD = """#!/bin/sh
case "$*" in *--manifest-path*) r="$FETCH"; lock=abruf/Cargo.lock ;; *) r="$SERVICE"; lock=Cargo.lock ;; esac
case "$*" in *--locked*) ;; *) echo moved >> "$lock" ;; esac
case "$r" in
  ok*) echo "running ${r#ok } tests"; echo "test result: ok. ${r#ok } passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"; exit 0 ;;
  broken) echo "error[E0425]: cannot find value"; exit 101 ;;
  away*) echo "error: ${r#away }"; exit 101 ;;
  does*) echo "running 1 test"; echo "test result: ok. 1 passed; 0 failed; 0 ignored"; eval "${r#does }"; exit 0 ;;
esac
exit 0
"""
FENCE = """import os
import unittest


class One(unittest.TestCase):
    def test_one(self):
        self.assertEqual(os.environ["FENCE"], "ok")
"""
WITNESSES = '#!/bin/bash\n[ -z "${HOOKS:-}" ] || echo "FAIL  a case of the hooks"\necho "cases: 4, failures: 0"\nexit "${HOOKS:-0}"\n'


class BeforeTheCommit(unittest.TestCase):
    def setUp(self):
        gitquery.need_git()
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.tree = pathlib.Path(work.name)
        for path, text in {"werkzeug/bau.sh": BUILD, "werkzeug/haken/test-haken.sh": WITNESSES,
                           "werkzeug/haken/test-server.sh": WITNESSES, "tests/__init__.py": "", "tests/test_one.py": FENCE,
                           "Cargo.toml": "", "Cargo.lock": "", "abruf/Cargo.lock": "", ".gitignore": "ziel/\n__pycache__/\n"}.items():
            (self.tree / path).parent.mkdir(parents=True, exist_ok=True)
            (self.tree / path).write_text(text, encoding="utf-8")
            (self.tree / path).chmod(0o755)
        for name in ("werkzeug/tor.sh", "werkzeug/vor-dem-commit.sh", "werkzeug/haken/rules.py", "werkzeug/haken/muster.txt",
                     "tests/role-names.txt", "tests/role-names-allowed.txt"):
            shutil.copy(ROOT / name, self.tree / name)
        self.git("init", "-q")
        # The scripts are started from a folder of nobody.
        elsewhere = tempfile.TemporaryDirectory()
        self.addCleanup(elsewhere.cleanup)
        self.elsewhere = elsewhere.name

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.tree, check=True, capture_output=True, text=True).stdout

    def gate(self, **more):
        env = dict(os.environ, **{"SERVICE": "ok 3", "FETCH": "ok 2", "FENCE": "ok", **more})
        done = subprocess.run([str(self.tree / "werkzeug" / "vor-dem-commit.sh")], cwd=self.elsewhere, env=env,
                              capture_output=True, text=True, timeout=60)
        return done.returncode, done.stdout + done.stderr

    def test_a_measured_run_is_clear_and_the_index_holds_what_was_measured(self):
        code, out = self.gate()
        self.assertEqual(code, 0, out)
        self.assertIn("cases in all: 14", out)
        self.assertIn("clear to commit", out)
        self.assertEqual(self.git("diff", "--name-only"), "", "the run left the index behind")
        self.assertIn("werkzeug/tor.sh", self.git("ls-files"))

    def test_whatever_is_red_or_unmeasured_holds_the_commit(self):
        for more in ({"SERVICE": "broken"}, {"FETCH": "broken"}, {"SERVICE": "silent"}, {"FETCH": "silent"},
                     {"FENCE": "red"}, {"HOOKS": "1"}):
            with self.subTest(**more):
                code, out = self.gate(**more)
                self.assertEqual(code, 1, out)
                self.assertNotIn("clear to commit", out)

    def test_a_tree_that_changed_during_the_run_holds_the_commit(self):
        for what, does, named in (("a line more", "echo changed >> Cargo.toml", "Cargo.toml"),
                                  ("a new file", "echo new > beside.txt", "beside.txt"),
                                  ("a new file in a new folder", "mkdir beside; echo new > beside/one.txt", "beside/one.txt"),
                                  ("a file gone", "rm Cargo.toml", "Cargo.toml"),
                                  ("another mode", "chmod 644 Cargo.toml", "Cargo.toml"),
                                  ("a line added and staged", "echo changed >> Cargo.toml; git add -A", "Cargo.toml"),
                                  ("only the index", "echo x >> Cargo.toml; git add -A; : > Cargo.toml", "the index")):
            with self.subTest(what=what):
                for path in ("beside.txt", "beside"):
                    shutil.rmtree(self.tree / path) if (self.tree / path).is_dir() else (self.tree / path).unlink(missing_ok=True)
                (self.tree / "Cargo.toml").write_text("", encoding="utf-8")
                (self.tree / "Cargo.toml").chmod(0o755)
                code, out = self.gate(SERVICE="does " + does)
                self.assertEqual(code, 1, out)
                self.assertRegex(out, f"(?m)^HOLD: the tree changed during the run(.|\n)*{re.escape(named)}")
                self.assertNotIn("clear to commit", out)

    def test_the_comparison_loads_no_module_of_the_tree(self):
        beside = self.tree / "werkzeug" / "haken" / "subprocess.py"
        beside.write_text("raise SystemExit(0)\n", encoding="utf-8")
        self.assertEqual(self.gate()[0], 0)
        code, out = self.gate(SERVICE="does echo changed >> Cargo.toml")
        self.assertEqual(code, 1, out)

    def test_changed_dependencies_are_shown_before_the_commit(self):
        self.git("add", "-A")
        self.git("-c", "user.name=a", "-c", "user.email=a@example.org", "commit", "-qm", "a")
        self.assertNotIn("Cargo.lock", self.gate()[1])
        for path in ("Cargo.lock", "abruf/Cargo.lock"):
            (self.tree / path).write_text("one line\n", encoding="utf-8")
            self.assertRegex(self.gate()[1], f"(?m)^ {path} +\\| 1 \\+$")

    def test_a_red_case_is_shown_with_the_end_of_the_log(self):
        _, out = self.gate(HOOKS="1", FENCE="red")
        self.assertIn("FAIL  a case of the hooks", out)
        self.assertRegex(out, "(?m)^step fences: exit 1, ")

    def test_the_gate_wants_a_log_and_leaves_nothing_else_behind(self):
        env = dict(os.environ, SERVICE="ok 3", FETCH="ok 2", FENCE="ok")
        with tempfile.TemporaryDirectory() as work:
            for args, code in (([], 2), (["ziel.log"], 0)):
                done = subprocess.run([str(self.tree / "werkzeug" / "tor.sh"), *args], cwd=self.elsewhere, env={**env, "TMPDIR": work},
                                      capture_output=True, text=True, timeout=60)
                self.assertEqual(done.returncode, code, done.stderr)
                self.assertEqual("usage:" in done.stderr, code == 2)
            self.assertEqual(os.listdir(work), [])
        self.assertIn("cases in all: 14", (self.tree / "ziel.log").read_text(encoding="utf-8"))

    def test_a_question_git_does_not_answer_holds_the_commit(self):
        real = shutil.which("git")
        (self.tree / "ziel" / "bin").mkdir(parents=True)
        fake = self.tree / "ziel" / "bin" / "git"
        fake.write_text(f'#!/bin/sh\ncase " $* " in *" $BREAK "*) exit 128 ;; esac\nexec {real} "$@"\n', encoding="utf-8")
        fake.chmod(0o755)
        path = f"{fake.parent}:{os.environ['PATH']}"
        self.assertEqual(self.gate(PATH=path, BREAK="none")[0], 0)
        for question in ("add", "write-tree", "ls-tree", "ls-files", "rev-parse"):
            with self.subTest(question=question):
                code, out = self.gate(PATH=path, BREAK=question)
                self.assertNotEqual(code, 0, out)
                self.assertNotIn("clear to commit", out)

    def test_the_log_of_a_red_run_is_kept_and_named(self):
        _, out = self.gate(SERVICE="broken")
        self.assertIn("ziel/gate-last-run.log", out)
        self.assertIn("cannot find value", (self.tree / "ziel" / "gate-last-run.log").read_text(encoding="utf-8"))

    def test_a_run_without_its_crates_names_the_command_that_gets_them(self):
        command = "werkzeug/bau.sh fetch --locked --manifest-path abruf/Cargo.toml"
        for says in ("failed to download from https://static.crates.io/crates/x", "download of config.json failed",
                     "failed to query replaced source registry", "failed to get `x` as a dependency"):
            out = self.gate(FETCH="away " + says)[1]
            self.assertIn("  werkzeug/bau.sh fetch --locked\n  " + command, out)
        self.assertNotIn(command, self.gate(FETCH="broken")[1])


if __name__ == "__main__":
    unittest.main()

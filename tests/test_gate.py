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
  away) echo "error: failed to download from https://static.crates.io/crates/x"; exit 101 ;;
  touches) echo "running 1 test"; echo "test result: ok. 1 passed; 0 failed; 0 ignored"; echo changed >> Cargo.toml; exit 0 ;;
esac
exit 0
"""
FENCE = """import os
import unittest


class One(unittest.TestCase):
    def test_one(self):
        self.assertEqual(os.environ["FENCE"], "ok")
"""
WITNESSES = '#!/bin/bash\necho "cases: 4, failures: 0"\nexit "${HOOKS:-0}"\n'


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
        for name in ("tor.sh", "vor-dem-commit.sh"):
            shutil.copy(ROOT / "werkzeug" / name, self.tree / "werkzeug" / name)
        self.git("init", "-q")

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.tree, check=True, capture_output=True, text=True).stdout

    def gate(self, **more):
        env = dict(os.environ, **{"SERVICE": "ok 3", "FETCH": "ok 2", "FENCE": "ok", **more})
        done = subprocess.run([str(self.tree / "werkzeug" / "vor-dem-commit.sh")], cwd=self.tree, env=env,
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
        code, out = self.gate(SERVICE="touches")
        self.assertEqual(code, 1, out)
        self.assertIn("Cargo.toml", out)

    def test_the_log_of_a_red_run_is_kept_and_named(self):
        _, out = self.gate(SERVICE="broken")
        self.assertIn("ziel/gate-last-run.log", out)
        self.assertIn("cannot find value", (self.tree / "ziel" / "gate-last-run.log").read_text(encoding="utf-8"))

    def test_a_run_without_its_crates_names_the_command_that_gets_them(self):
        command = "werkzeug/bau.sh fetch --locked --manifest-path abruf/Cargo.toml"
        self.assertIn(command, self.gate(FETCH="away")[1])
        self.assertNotIn(command, self.gate(FETCH="broken")[1])


if __name__ == "__main__":
    unittest.main()

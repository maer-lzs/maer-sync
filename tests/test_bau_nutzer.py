# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""What werkzeug/bau.sh hands to docker.

The script runs against a docker that only writes down what it is asked and
answers from a list of images. The container has to run as the caller: a file
of another owner in a checkout makes the next tool blind.
"""

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent

# Asked for an image it knows, the stand-in answers; a build makes one known.
DOCKER = """#!/bin/sh
echo "$*" >> "$WORK/asked"
case "$1 $2" in
  "version --format") [ -z "${DOWN:-}" ] || { echo "permission denied" >&2; exit 1; } ;;
  "image inspect") grep -qxF -e "$3" "$WORK/images" || { echo "no such image" >&2; exit 1; } ;;
  "build -q") echo "$4" >> "$WORK/images" ;;
  "run --rm") printf "%s\\n" "$@" > "$WORK/run" ;;
esac
exit 0
"""


class BuildRunsAsCaller(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="bau-")
        self.addCleanup(work.cleanup)
        self.work = pathlib.Path(work.name)
        (self.work / "tree" / "werkzeug").mkdir(parents=True)
        for name in ("bau.sh", "Dockerfile"):
            shutil.copy(ROOT / "werkzeug" / name, self.work / "tree" / "werkzeug")
        self.dockerfile = self.work / "tree" / "werkzeug" / "Dockerfile"
        base = next(line for line in self.dockerfile.read_text(encoding="utf-8").splitlines() if line.startswith("FROM "))
        (self.work / "images").write_text(base.split()[1] + "\n", encoding="utf-8")
        (self.work / "docker").write_text(DOCKER, encoding="utf-8")
        (self.work / "docker").chmod(0o755)

    def build(self, *args, **more):
        env = {k: v for k, v in os.environ.items() if k != "MAER_SYNC_GATE"}
        env.update(more, WORK=str(self.work), PATH=str(self.work) + os.pathsep + os.environ["PATH"])
        for name in ("asked", "run"):
            (self.work / name).unlink(missing_ok=True)
        return subprocess.run([str(self.work / "tree" / "werkzeug" / "bau.sh"), *(args or ("generate-lockfile",))],
                              capture_output=True, text=True, env=env)

    def run_line(self, *args, **more):
        done = self.build(*args, **more)
        self.assertEqual(done.returncode, 0, done.stderr)
        return (self.work / "run").read_text(encoding="utf-8").splitlines()

    def built(self):
        return [line for line in (self.work / "asked").read_text(encoding="utf-8").splitlines() if line.startswith("build")]

    def test_the_container_is_started_with_the_callers_ids(self):
        line = self.run_line()
        self.assertEqual(line[line.index("--user") + 1], f"{os.getuid()}:{os.getgid()}")

    def test_the_container_ends_with_the_signal_that_ends_the_run(self):
        # Without an init the first process of a container does not see the
        # signal, and the build goes on after its caller is gone.
        line = self.run_line()
        self.assertIn("--init", line[:line.index("cargo")])

    def test_the_command_arrives_whole_and_last(self):
        self.assertEqual(self.run_line("test", "--test", "a b")[-4:], ["cargo", "test", "--test", "a b"])

    def test_the_word_of_the_gate_reaches_the_cases(self):
        # Named without a value, docker takes the value of the caller, and
        # leaves the variable out where the caller has none.
        line = self.run_line(MAER_SYNC_GATE="1")
        self.assertIn(("-e", "MAER_SYNC_GATE"), list(zip(line, line[1:])))

    def test_the_layer_is_built_once_and_used_again(self):
        first = self.run_line()
        self.assertEqual(len(self.built()), 1)
        self.assertEqual(self.run_line(), first)
        self.assertEqual(self.built(), [])

    def test_a_changed_layer_is_built_anew_and_used(self):
        image = lambda line: line[line.index("cargo") - 1]
        before = image(self.run_line())
        text = self.dockerfile.read_text(encoding="utf-8")
        self.dockerfile.write_text(text.replace("musl-dev~", "musl-dev~9."), encoding="utf-8")
        after = image(self.run_line())
        self.assertEqual(len(self.built()), 1, "the layer of the former text was used")
        self.assertNotEqual(before, after)

    def test_nothing_is_built_without_the_base_image_or_without_docker(self):
        for more, says in (({"DOWN": "1"}, "permission denied"), ({}, "docker pull")):
            with self.subTest(says=says):
                (self.work / "images").write_text("", encoding="utf-8")
                done = self.build(**more)
                self.assertEqual(done.returncode, 1)
                self.assertIn(says, done.stderr)
                # Without an answer from docker nothing is known about an image.
                self.assertEqual("DOWN" in more, "docker pull" not in done.stderr, done.stderr)
                self.assertFalse((self.work / "run").exists())


if __name__ == "__main__":
    unittest.main()

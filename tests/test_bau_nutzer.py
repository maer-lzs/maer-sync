# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The build container runs as the caller, not as root.

On 25.11.2026 `werkzeug/bau.sh generate-lockfile` left `abruf/Cargo.lock`
owned by root in a checkout of another user, and the next copy onto it was
refused. A file of another owner in a checkout makes the next tool blind.
"""

import os
import pathlib
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class BuildRunsAsCaller(unittest.TestCase):
    def run_line(self):
        """What bau.sh hands to docker, taken by a docker that only writes it down."""
        with tempfile.TemporaryDirectory(prefix="bau-") as folder:
            fake = pathlib.Path(folder) / "docker"
            fake.write_text('#!/bin/sh\n[ "$1" = run ] && printf "%s\\n" "$@" > "$SAID"\nexit 0\n', encoding="utf-8")
            fake.chmod(0o755)
            said = pathlib.Path(folder) / "said"
            done = subprocess.run([str(ROOT / "werkzeug" / "bau.sh"), "generate-lockfile"], capture_output=True, text=True,
                                  env=dict(os.environ, PATH=folder + os.pathsep + os.environ["PATH"], SAID=str(said)))
            self.assertEqual(done.returncode, 0, done.stderr)
            return said.read_text(encoding="utf-8").splitlines()

    def test_the_container_is_started_with_the_callers_ids(self):
        line = self.run_line()
        self.assertEqual(line[line.index("--user") + 1], f"{os.getuid()}:{os.getgid()}")

    def test_the_container_ends_with_the_signal_that_ends_the_run(self):
        # Without an init the first process of a container does not see the
        # signal, and the build goes on after its caller is gone.
        line = self.run_line()
        self.assertIn("--init", line[:line.index("cargo")])

    def test_the_command_arrives_whole_and_last(self):
        self.assertEqual(self.run_line()[-2:], ["cargo", "generate-lockfile"])


if __name__ == "__main__":
    unittest.main()

# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The witnesses of the forwarding of messages (werkzeug/meldung) run with the
fences, so the gate and the CI run measure them too."""
import pathlib
import re
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class Forwarding(unittest.TestCase):
    def test_the_witnesses_of_the_forwarding_are_green(self):
        done = subprocess.run(["sh", str(ROOT / "werkzeug" / "meldung" / "test-meldung.sh")],
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertRegex(done.stdout.splitlines()[-1], r"^cases: [1-9]\d*, failures: 0$")


if __name__ == "__main__":
    unittest.main()

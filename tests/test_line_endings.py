# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The bytes of this repository are the same on every computer.

The contract and the vectors are compared by their digest. A git that turns
line endings around on checkout, as it is often set up on Windows, would hand
out other bytes, and the suite would call the contract a foreign one.
"""
import pathlib
import tempfile
import unittest

from tests import gitquery

ROOT = pathlib.Path(__file__).resolve().parent.parent
TURNING = ("-c", "core.autocrlf=true")


def told_to_turn(root, names):
    """The names whose line endings git may turn around in the tree at root."""
    asked = gitquery._git(root, "check-attr", "-z", "text", "--", *names)
    if asked.returncode != 0:
        raise AssertionError("git does not answer for the attributes: " + asked.stderr.decode("utf-8", "replace").strip())
    fields = asked.stdout.split(b"\0")[:-1]
    answers = dict(zip((f.decode() for f in fields[::3]), fields[2::3]))
    if set(answers) != set(names):
        raise AssertionError("git left names without an answer")
    return sorted(name for name, value in answers.items() if value != b"unset")


class LineEndingTests(unittest.TestCase):
    def written_out(self, *settings):
        """The compared files as a git with these settings writes them out."""
        names = [n for n in gitquery.tracked() if n == ".gitattributes" or n == "CONTRACT.md" or n.startswith("vektoren/")]
        self.assertGreater(len(names), 20)
        here = pathlib.Path(self.enterContext(tempfile.TemporaryDirectory()))
        held = {}
        for name in names:
            held[name] = (ROOT / name).read_bytes()
            (here / name).parent.mkdir(parents=True, exist_ok=True)
            (here / name).write_bytes(held[name])
        gitquery.in_tree(here, "init", "-q", check=True)
        gitquery.in_tree(here, "add", "-A", "-f", check=True, capture_output=True)
        for name in names:
            (here / name).unlink()
        gitquery.in_tree(here, *settings, "checkout-index", "-a", "-f", check=True)
        return sorted(name for name in names if (here / name).read_bytes() != held[name])

    def test_git_turns_no_line_ending_of_a_tracked_file(self):
        self.assertEqual(told_to_turn(ROOT, gitquery.tracked()), [])

    def test_a_checkout_that_turns_line_endings_keeps_what_is_compared(self):
        self.assertEqual(self.written_out(*TURNING), [])

    def test_a_plain_checkout_keeps_what_is_compared(self):
        self.assertEqual(self.written_out(), [])

    def test_the_setting_does_turn_them_where_nothing_forbids_it(self):
        here = pathlib.Path(self.enterContext(tempfile.TemporaryDirectory()))
        gitquery.need_git()
        gitquery.in_tree(here, "init", "-q", check=True)
        (here / "a.md").write_bytes(b"one\ntwo\n")
        gitquery.in_tree(here, "add", "a.md", check=True, capture_output=True)
        self.assertEqual(told_to_turn(here, ["a.md"]), ["a.md"])
        (here / "a.md").unlink()
        gitquery.in_tree(here, *TURNING, "checkout-index", "-a", "-f", check=True)
        self.assertEqual((here / "a.md").read_bytes(), b"one\r\ntwo\r\n")


if __name__ == "__main__":
    unittest.main()

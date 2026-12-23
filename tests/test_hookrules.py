# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The fences get the rules of the hooks, or say why not."""
import os
import pathlib
import tempfile
import unittest
from unittest import mock

from tests import gitquery, hookrules


class LoadingTheRules(unittest.TestCase):
    def test_they_load_from_any_folder_and_leave_it_as_it_was(self):
        gitquery.need_git()
        if not gitquery.is_a_checkout():
            self.skipTest("no git tree here, and rules.py asks git for the top of the repository")
        here = os.getcwd()
        self.addCleanup(os.chdir, here)
        with tempfile.TemporaryDirectory() as elsewhere:
            os.chdir(elsewhere)
            self.assertEqual(hookrules.load().never_committed(["a.pem", "a.md"]), ["a.pem"])
            self.assertEqual(os.path.realpath(os.getcwd()), os.path.realpath(elsewhere))
            os.chdir(here)

    def test_a_copy_without_a_tree_skips(self):
        with mock.patch.object(gitquery, "is_a_checkout", return_value=False), self.assertRaises(unittest.SkipTest):
            hookrules.load()

    def test_rules_that_do_not_load_fail_the_fence(self):
        with tempfile.TemporaryDirectory() as work:
            broken = pathlib.Path(work) / "rules.py"
            for text in ('raise SystemExit("no list")', 'open("/nowhere/at/all")'):
                broken.write_text(text + "\n", encoding="utf-8")
                with self.subTest(text=text), mock.patch.object(gitquery, "is_a_checkout", return_value=True), \
                        mock.patch.object(hookrules, "RULES", broken), self.assertRaisesRegex(AssertionError, "does not load"):
                    hookrules.load()


if __name__ == "__main__":
    unittest.main()

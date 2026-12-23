# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""A copy that cannot be asked skips; one that could answer and does not fails."""
import os
import pathlib
import subprocess
import tempfile
import unittest
from unittest import mock

from tests import gitquery


class AskingGit(unittest.TestCase):
    def setUp(self):
        gitquery.need_git()
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.tree = pathlib.Path(work.name)

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.tree, check=True, capture_output=True)

    def tree_with(self, *names):
        self.git("init", "-q")
        for name in names:
            (self.tree / name).parent.mkdir(parents=True, exist_ok=True)
            (self.tree / name).write_text("x\n", encoding="utf-8")
        self.git("add", "-A")

    def test_every_tracked_path_arrives_whole(self):
        names = ["a b.txt", "a folder/b.txt", "märchen.txt", "plain.txt"]
        self.tree_with(*names)
        self.assertEqual(sorted(gitquery.tracked(self.tree)), sorted(names))

    def test_a_copy_without_a_tree_of_its_own_skips(self):
        with self.assertRaises(unittest.SkipTest):
            gitquery.tracked(self.tree)
        self.assertIs(gitquery.is_a_checkout(self.tree), False)

    def test_a_copy_inside_a_foreign_checkout_skips(self):
        self.tree_with("theirs.txt")
        copy = self.tree / "copy"
        copy.mkdir()
        with self.assertRaises(unittest.SkipTest):
            gitquery.tracked(copy)

    def test_a_host_without_git_skips(self):
        self.tree_with("a.txt")
        with mock.patch.dict(os.environ, PATH=str(self.tree)), self.assertRaises(unittest.SkipTest):
            gitquery.tracked(self.tree)
        with mock.patch.dict(os.environ, PATH=str(self.tree)), self.assertRaises(unittest.SkipTest):
            gitquery.need_git()

    def test_the_variables_of_a_hook_do_not_point_it_elsewhere(self):
        self.tree_with("a.txt")
        for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            with self.subTest(name=name), mock.patch.dict(os.environ, {name: str(self.tree / "elsewhere")}):
                self.assertEqual(gitquery.tracked(self.tree), ["a.txt"])

    def test_a_tree_that_does_not_answer_fails(self):
        self.tree_with("a.txt")
        (self.tree / ".git" / "index").write_bytes(b"no index")
        for ask in (gitquery.tracked, gitquery.is_a_checkout):
            with self.subTest(ask=ask.__name__), self.assertRaisesRegex(AssertionError, "does not answer"):
                ask(self.tree)

    def test_a_tree_that_tracks_nothing_fails(self):
        self.git("init", "-q")
        with self.assertRaisesRegex(AssertionError, "tracks nothing"):
            gitquery.tracked(self.tree)

    def test_a_file_that_is_no_text_is_named(self):
        (self.tree / "good.txt").write_text("für\n", encoding="utf-8")
        (self.tree / "latin.txt").write_bytes("für\n".encode("latin-1"))
        found = gitquery.unreadable(self.tree, ["good.txt", "latin.txt", "gone.txt"])
        self.assertEqual([line.split(":")[0] for line in found], ["latin.txt", "gone.txt"])


if __name__ == "__main__":
    unittest.main()

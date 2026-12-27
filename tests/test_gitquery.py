# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""A copy that cannot be asked skips; one that could answer and does not fails."""
import ast
import os
import pathlib
import shutil
import subprocess
import sys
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


class BuildingTrees(unittest.TestCase):
    """The cases that build a git tree of their own, run by somebody whose
    environment or settings point git elsewhere."""

    CASES = ("tests.test_gate", "tests.test_gitquery.AskingGit", "tests.test_workflow_access.TheFoldersThatStay.test_what_git_itself_writes_is_not_named",
             "tests.test_repo_hygiene.RepoHygieneTests.test_git_ignores_what_a_run_leaves")

    def setUp(self):
        gitquery.need_git()
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.work = pathlib.Path(work.name)

    def cases(self, **more):
        env = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        done = subprocess.run([sys.executable, "-m", "unittest", *self.CASES], cwd=gitquery.ROOT, env={**env, **more},
                              capture_output=True, text=True, timeout=300)
        return done.returncode, done.stderr[-2000:]

    def test_they_pass_where_nothing_points_elsewhere(self):
        code, said = self.cases()
        self.assertEqual(code, 0, said)
        self.assertNotIn("skipped", said)

    def test_the_repository_a_variable_names_stays_as_it_is(self):
        theirs = self.work / "theirs"
        theirs.mkdir()
        (theirs / "a.txt").write_text("x\n", encoding="utf-8")
        clean = {**{n: v for n, v in os.environ.items() if not n.startswith("GIT_")}, "HOME": str(self.work)}
        for command in (("init", "-q"), ("add", "-A")):
            subprocess.run([shutil.which("git"), *command], cwd=theirs, env=clean, check=True)

        def held():
            return {str(p.relative_to(theirs)): p.read_bytes() for p in theirs.rglob("*") if p.is_file()}

        before = held()
        code, said = self.cases(GIT_DIR=str(theirs / ".git"), GIT_WORK_TREE=str(theirs), GIT_INDEX_FILE=str(theirs / ".git" / "index"))
        after = held()
        self.assertEqual(sorted(name for name in before.keys() | after.keys() if before.get(name) != after.get(name)), [])
        self.assertEqual(code, 0, said)

    def test_the_settings_of_a_person_do_not_reach_them(self):
        (self.work / "everything").write_text("*\n", encoding="utf-8")
        (self.work / ".gitconfig").write_text(f"[core]\n\texcludesFile = {self.work}/everything\n", encoding="utf-8")
        code, said = self.cases(HOME=str(self.work), XDG_CONFIG_HOME=str(self.work))
        self.assertEqual(code, 0, said)


def calls_of_git(text):
    """The lines of a source of a test that start git by itself."""
    found = []
    for node in ast.walk(ast.parse(text)):
        if not isinstance(node, ast.Call) or not isinstance(node.func, ast.Attribute) or getattr(node.func.value, "id", "") != "subprocess":
            continue
        first = node.args[0] if node.args else None
        first = first.elts[0] if isinstance(first, (ast.List, ast.Tuple)) and first.elts else first
        if isinstance(first, ast.Constant) and str(first.value).split(" ")[0] == "git":
            found.append(node.lineno)
    return found


class OneWayToGit(unittest.TestCase):
    def test_the_reading_finds_every_form_of_a_call(self):
        text = ('subprocess.run(["git", "a"])\nsubprocess.run(("git", *b))\nsubprocess.check_output("git a", shell=True)\n'
                'subprocess.Popen(["git"])\nsubprocess.run(["gitk"])\nother.run(["git"])\nx = ["git"]\n')
        self.assertEqual(calls_of_git(text), [1, 2, 3, 4])

    def test_no_test_calls_git_past_this_one(self):
        folder = gitquery.ROOT / "tests"
        found = {str(path.relative_to(folder)): calls_of_git(path.read_text(encoding="utf-8")) for path in folder.rglob("*.py")}
        self.assertGreater(len(found), 10)
        self.assertEqual({name: lines for name, lines in found.items() if lines and name != "gitquery.py"}, {})
        self.assertTrue(found["gitquery.py"], "the one way calls git no more")


if __name__ == "__main__":
    unittest.main()

# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The fence on names of roles and people in the tracked files.

The list lives in tests/role-names.txt; the hooks read the same file. A
phrase in tests/role-names-allowed.txt may carry a name when it is not a
role or a person, and each such phrase must still occur somewhere. The
fence finds names with the finder of the hooks (werkzeug/haken/rules.py),
so the two cannot drift apart.
"""
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

from tests import gitquery, hookrules

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAMES = ROOT / "tests" / "role-names.txt"
ALLOWED = ROOT / "tests" / "role-names-allowed.txt"
OWN_FILES = {"tests/role-names.txt", "tests/role-names-allowed.txt"}
HEADER = re.compile(r"^\s*(//!?|#)\s*Copyright \(C\) \d{4} .+$")


def read_list(path):
    entries = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("#") or not line.strip():
            continue
        entries.append(line.split(" # ", 1)[0].strip())
    return entries


def names_in(root, files, rules):
    """Every line of these files that names a role, and every file that
    cannot be read: what was not read is not clean."""
    unreadable = gitquery.unreadable(root, files)
    found, closed = list(unreadable), {line.split(": cannot be read")[0] for line in unreadable}
    for name in files:
        if name in closed:
            continue
        for number, line in enumerate((root / name).read_text(encoding="utf-8").splitlines(), 1):
            if not HEADER.match(line) and rules.ROLES.search(rules.without_allowed(line)):
                found.append(f"{name}:{number}")
    return found


class RoleNameTests(unittest.TestCase):
    def test_the_list_is_there_and_not_empty(self):
        self.assertTrue(NAMES.is_file(), "tests/role-names.txt is missing")
        self.assertGreater(len(read_list(NAMES)), 0, "the list of names is empty")

    def test_the_list_is_read_without_comments_and_reasons(self):
        with tempfile.TemporaryDirectory() as work:
            path = pathlib.Path(work) / "list.txt"
            path.write_text("# a comment\n\nleft # why it is here # and more\n  a phrase of words  \n", encoding="utf-8")
            self.assertEqual(read_list(path), ["left", "a phrase of words"])

    def test_no_tracked_file_names_a_role(self):
        files = [f for f in gitquery.tracked()
                 if f not in OWN_FILES and not f.startswith("LICENSE")]
        self.assertGreater(len(files), 0, "no tracked file was read")
        self.assertEqual(names_in(ROOT, files, hookrules.load()), [], "names of roles or people in tracked files")

    def test_a_line_with_a_name_and_a_file_that_cannot_be_read_are_named(self):
        rules, name = hookrules.load(), read_list(NAMES)[0]
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            (root / "clean.txt").write_text(f"# Copyright (C) 2026 {name}\nnothing here\n", encoding="utf-8")
            (root / "names.txt").write_text(f"nothing here\nasked by {name}\n", encoding="utf-8")
            (root / "latin.txt").write_bytes(f"für {name}\n".encode("latin-1"))
            found = names_in(root, ["clean.txt", "names.txt", "latin.txt", "gone.txt"], rules)
        self.assertEqual([line.split(": ")[0] for line in found], ["latin.txt", "gone.txt", "names.txt:2"])

    def test_the_fence_finds_a_name_inside_an_identifier(self):
        # An underscore is a word character, so a name joined to another word
        # by one would pass a fence that asks for whole words; so would a name
        # joined in camel case, where only the case of a letter changes, a
        # name after an acronym (the last capital of the acronym starts no
        # word), and a name in capitals before a capitalised word. Letters
        # beyond ASCII change case as well.
        names = read_list(NAMES)
        roles = hookrules.load().ROLES
        missed = []
        for name in names:
            capital = name[:1].upper() + name[1:]
            for form in (name.upper() + "_FIXTURES", "app_" + name, "x_" + name + "_y", name + "2",
                         "app" + capital, name + "Fixtures", capital + "Fixtures",
                         "XML" + capital, "URL" + capital, name.upper() + "Fixtures",
                         "é" + capital, name + "État"):
                if not roles.search(form):
                    missed.append(form)
        self.assertEqual(missed, [], "names the fence does not find inside an identifier")

    def test_the_fence_leaves_a_name_inside_a_word(self):
        # A name that is part of a longer word is not a name: the fence stays
        # quiet on it, in plain letters and in letters beyond ASCII.
        names = read_list(NAMES)
        roles = hookrules.load().ROLES
        found = []
        for name in names:
            for form in ("x" + name + "y", "ü" + name, name + "ä", "é" + name):
                if roles.search(form):
                    found.append(form)
        # Words that hold a name with no change of case, in both spellings a
        # sentence gives them, in capitals, and joined to a capitalised word
        # that does not start at the name.
        for word in ("Kontakt", "kontakt", "Spielplan", "spielplan", "Pier", "pier",
                     "PIECE", "KontaktListe", "SpielPlan"):
            if roles.search(word):
                found.append(word)
        self.assertEqual(found, [], "names the fence finds inside a longer word")

    def test_a_git_tree_fails_when_the_rules_do_not_load(self):
        # Skipping is right only where the question cannot be asked, in a copy
        # without git. In a git tree a rules.py that does not load is a broken
        # fence: the fence fails there instead of staying quiet. The witness
        # builds such a tree, runs one case of the fence in it with intact
        # lists (it must pass) and then without the list of allowed phrases
        # (it must fail, not skip).
        gitquery.need_git()
        case = "tests.test_role_names.RoleNameTests.test_the_fence_finds_a_name_inside_an_identifier"
        with tempfile.TemporaryDirectory() as work:
            copy = pathlib.Path(work)
            for name in ("tests/__init__.py", "tests/gitquery.py", "tests/hookrules.py", "tests/test_role_names.py",
                         "tests/role-names.txt", "tests/role-names-allowed.txt",
                         "werkzeug/haken/rules.py", "werkzeug/haken/muster.txt"):
                (copy / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / name, copy / name)
            subprocess.run(["git", "init", "-q"], cwd=copy, check=True)
            subprocess.run(["git", "add", "-A"], cwd=copy, check=True)
            intact = subprocess.run([sys.executable, "-m", "unittest", case],
                                    cwd=copy, capture_output=True, text=True)
            self.assertEqual(intact.returncode, 0, "the tree with intact lists fails: " + intact.stderr[-400:])
            self.assertNotIn("skipped", intact.stderr, "the tree with intact lists skips the fence")
            (copy / "tests" / "role-names-allowed.txt").unlink()
            broken = subprocess.run([sys.executable, "-m", "unittest", case],
                                    cwd=copy, capture_output=True, text=True)
            self.assertNotIn("skipped", broken.stderr, "a git tree with a missing list skips the fence")
            self.assertNotEqual(broken.returncode, 0, "a git tree with a missing list passes the fence")

    def test_every_allowed_phrase_still_occurs(self):
        files = [f for f in gitquery.tracked() if f not in OWN_FILES]
        self.assertEqual(gitquery.unreadable(ROOT, files), [], "files that cannot be searched for the phrases")
        text = "\n".join((ROOT / name).read_text(encoding="utf-8") for name in files)
        stale = [p for p in read_list(ALLOWED) if p not in text]
        self.assertEqual(stale, [], "allowed phrases without a subject")


if __name__ == "__main__":
    unittest.main()

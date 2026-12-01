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
import importlib.util
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

from tests import gitquery

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAMES = ROOT / "tests" / "role-names.txt"
ALLOWED = ROOT / "tests" / "role-names-allowed.txt"
RULES = ROOT / "werkzeug" / "haken" / "rules.py"
OWN_FILES = {"tests/role-names.txt", "tests/role-names-allowed.txt"}
HEADER = re.compile(r"^\s*(//!?|#)\s*Copyright \(C\) \d{4} .+$")


def load_rules():
    """The rules of the hooks. Only a copy without a git tree skips, since
    rules.py asks git for the top of the repository while it loads; in a git
    tree a rules.py that does not load fails the fence."""
    if not gitquery.is_a_checkout():
        raise unittest.SkipTest("no git tree here, and rules.py asks git for the top of the repository")
    spec = importlib.util.spec_from_file_location("haken_rules", RULES)
    module = importlib.util.module_from_spec(spec)
    here = os.getcwd()
    try:
        os.chdir(ROOT)
        spec.loader.exec_module(module)
    except (OSError, SystemExit) as error:
        raise AssertionError(f"rules.py does not load in this git tree: {error}") from error
    finally:
        os.chdir(here)
    return module


def read_list(path):
    entries = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("#") or not line.strip():
            continue
        entries.append(line.split(" # ", 1)[0].strip())
    return entries


class RoleNameTests(unittest.TestCase):
    def test_the_list_is_there_and_not_empty(self):
        self.assertTrue(NAMES.is_file(), "tests/role-names.txt is missing")
        self.assertGreater(len(read_list(NAMES)), 0, "the list of names is empty")

    def test_no_tracked_file_names_a_role(self):
        files = [f for f in gitquery.tracked()
                 if f not in OWN_FILES and not f.startswith("LICENSE")]
        self.assertGreater(len(files), 0, "no tracked file was read")
        rules = load_rules()
        found = []
        for name in files:
            try:
                text = (ROOT / name).read_text(encoding="utf-8")
            except (UnicodeDecodeError, OSError):
                continue
            for number, line in enumerate(text.splitlines(), 1):
                if HEADER.match(line):
                    continue
                if rules.ROLES.search(rules.without_allowed(line)):
                    found.append(f"{name}:{number}")
        self.assertEqual(found, [], "names of roles or people in tracked files")

    def test_the_fence_finds_a_name_inside_an_identifier(self):
        # An underscore is a word character, so a name joined to another word
        # by one would pass a fence that asks for whole words; so would a name
        # joined in camel case, where only the case of a letter changes, a
        # name after an acronym (the last capital of the acronym starts no
        # word), and a name in capitals before a capitalised word. Letters
        # beyond ASCII change case as well.
        names = read_list(NAMES)
        roles = load_rules().ROLES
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
        roles = load_rules().ROLES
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
        if not gitquery.is_a_checkout():
            self.skipTest("no git here, so no git tree can be built for the witness")
        case = "tests.test_role_names.RoleNameTests.test_the_fence_finds_a_name_inside_an_identifier"
        with tempfile.TemporaryDirectory() as work:
            copy = pathlib.Path(work)
            for name in ("tests/__init__.py", "tests/gitquery.py", "tests/test_role_names.py",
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
        text = ""
        for name in files:
            try:
                text += (ROOT / name).read_text(encoding="utf-8")
            except (UnicodeDecodeError, OSError):
                continue
        self.assertGreater(len(text), 0, "no tracked file was read")
        stale = [p for p in read_list(ALLOWED) if p not in text]
        self.assertEqual(stale, [], "allowed phrases without a subject")


if __name__ == "__main__":
    unittest.main()

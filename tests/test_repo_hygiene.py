# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The fence on what must never be committed here.

It measures the TRACKED FILES, not the intention written in `.gitignore`.
An ignore file is a statement about the future; the list of tracked files
is what happened.
"""
import hashlib
import pathlib
import re
import subprocess
import tempfile
import unittest

from tests import gitquery, hookrules
from tests.pattern_cases import KEPT, NEVER

ROOT = pathlib.Path(__file__).resolve().parent.parent
OWN_CRATES = {"maer-sync", "maer-sync-abruf"}

APP_TEST_FIXTURES = {
    "vektoren/katalog/gutenberg/art-music.json": "4f44fffe011d",
    "vektoren/katalog/gutenberg/pg_catalog-excerpt.csv": "b129fc5b3b48",
    "vektoren/katalog/gutenberg/pg3002.rdf": "53c7105c7846",
    "vektoren/katalog/gutenberg/pg5884.rdf": "fbf9849b3c2b",
}


def blob_id(path):
    """The id git gives the content of a file."""
    data = path.read_bytes()
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def approved_crates(path=ROOT / "werkzeug" / "haken" / "crates.txt"):
    lines = path.read_text(encoding="utf-8").splitlines()
    return {l.split(" # ", 1)[0].strip() for l in lines if l.strip() and not l.startswith("#")}


def unapproved(lock_text, approved):
    names = set(re.findall(r'^name = "([^"]+)"', lock_text, re.M))
    if not names:
        raise AssertionError("no crate was read from the lock file")
    return sorted(names - approved - OWN_CRATES)


class RepoHygieneTests(unittest.TestCase):
    def test_the_fixtures_of_the_app_stay_byte_for_byte(self):
        # They come from the app's tests; a change here would part the two
        # readers without either seeing it.
        for path, blob in APP_TEST_FIXTURES.items():
            got = blob_id(ROOT / path)
            self.assertTrue(got.startswith(blob), f"{path} is {got[:12]}, the app holds {blob}")
        folder = ROOT / "vektoren" / "katalog" / "gutenberg"
        self.assertEqual({str(path.relative_to(ROOT)) for path in folder.iterdir() if path.is_file()}, set(APP_TEST_FIXTURES))

    def test_every_crate_in_the_lock_files_is_approved(self):
        # The hook checks a change of a lock file; this checks the stock, so a
        # crate that came in while the hook did not run shows here.
        locks = [path for path in gitquery.tracked() if path.split("/")[-1] == "Cargo.lock"]
        self.assertGreaterEqual(set(locks), {"Cargo.lock", "abruf/Cargo.lock"})
        for lock in locks:
            with self.subTest(lock=lock):
                missing = unapproved((ROOT / lock).read_text(encoding="utf-8"), approved_crates())
                self.assertEqual(missing, [], f"{lock} holds crates that are not on werkzeug/haken/crates.txt")

    def test_the_list_of_crates_is_read_without_comments_and_reasons(self):
        with tempfile.TemporaryDirectory() as work:
            path = pathlib.Path(work) / "crates.txt"
            path.write_text("# a comment\n\nleft # why it is here # and more\n  right-2  \n", encoding="utf-8")
            self.assertEqual(approved_crates(path), {"left", "right-2"})

    def test_a_blob_has_the_id_git_gives_it(self):
        with tempfile.TemporaryDirectory() as work:
            path = pathlib.Path(work) / "a"
            path.write_bytes(b"hello\n")
            self.assertEqual(blob_id(path), "ce013625030ba8dba906" "f756967f9e9ca394464a")

    def test_a_crate_without_approval_is_named(self):
        lock = '[[package]]\nname = "left"\n\n[[package]]\nname = "right"\n\n[[package]]\nname = "maer-sync"\n'
        self.assertEqual(unapproved(lock, {"left"}), ["right"])
        with self.assertRaises(AssertionError):
            unapproved("", {"left"})

    def test_nothing_is_tracked_that_must_never_be(self):
        offenders = hookrules.load().never_committed(gitquery.tracked())
        self.assertEqual(offenders, [], f"tracked, and never to be committed: {offenders}")

    def test_every_file_left_out_of_the_reading_needs_it(self):
        # A file the patterns do not read is a place where a value stays
        # unseen, so an entry stands only as long as a line needs it.
        rules = hookrules.load()
        needless = [path for path in rules.CONTENT_EXEMPT
                    if not any(pattern.search(line) for line in (ROOT / path).read_text(encoding="utf-8").splitlines()
                               for pattern in rules.ACCESS)]
        self.assertEqual(needless, [])
        self.assertEqual(list(rules.CONTENT_EXEMPT), ["werkzeug/haken/test-haken.sh", "werkzeug/haken/rules.py"])

    def test_git_ignores_what_a_run_leaves(self):
        # The intention BESIDE the measurement: without it every fresh run
        # puts the files back, and `git add -A` takes them along.
        gitquery.need_git()
        if not gitquery.is_a_checkout():
            self.skipTest("not a checkout, so no ignore file is expected here")
        with tempfile.TemporaryDirectory() as work:
            subprocess.run(["git", "init", "-q", work], check=True)
            (pathlib.Path(work) / ".gitignore").write_bytes((ROOT / ".gitignore").read_bytes())
            paths = [*NEVER, ".venv/lib/a.py", "ziel/abbau/a", *KEPT]
            asked = subprocess.run(["git", "check-ignore", "--no-index", "--stdin"], cwd=work,
                                   input="\n".join(paths), capture_output=True, text=True)
            self.assertEqual(asked.stdout.split("\n")[:-1], paths[:-len(KEPT)], asked.stderr)


if __name__ == "__main__":
    unittest.main()

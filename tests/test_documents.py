# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The fence on the register of documents, and the probes that tear it."""
import unittest

from tests import documents, gitquery

REGISTER = documents.REGISTER
FILES = [REGISTER, "README.md", "README.de.md", "docs/setup.md", "docs/setup.de.md", "LICENSE", "abruf/lizenzen/one-1.0/LICENSE-MIT",
         "abruf/lizenzen/two-2.0/COPYING", "werkzeug/README.md", "src/main.rs", "Cargo.toml", "Cargo.lock", ".gitignore", "Dockerfile", "compose.yaml"]
LINES = ["# what is read before a release", "", "user README.md", "user README.de.md", "user docs/setup.md", "user docs/setup.de.md",
         "technical werkzeug/README.md", "legal LICENSE", "legal abruf/lizenzen/", f"house {REGISTER}"]


def found(lines=LINES, files=FILES):
    return documents.faults("\n".join(lines) + "\n", files)


def without(line):
    kept = [l for l in LINES if l != line]
    assert len(kept) == len(LINES) - 1, line
    return kept


class DocumentTests(unittest.TestCase):
    def test_the_register_names_every_document_here(self):
        names = gitquery.tracked()
        self.assertIn(REGISTER, names)
        self.assertEqual(documents.faults((gitquery.ROOT / REGISTER).read_text(encoding="utf-8"), names), [])

    def test_a_register_that_fits_has_no_fault(self):
        self.assertEqual(found(), [])

    def test_what_is_a_document(self):
        for name in ["docs/notes.txt", "docs/below/page.md", "docs/picture.svg", "CHANGES", "NOTICE", "CONTRACT.md", "abruf/FREMDTEILE.md", "a/b/c.MD",
                     "a/LICENSE", "a/LICENCE.txt", "a/License-MIT", "a/NOTICE", "a/COPYING", "a/UNLICENSE", "a/COPYRIGHT.txt"]:
            with self.subTest(name=name):
                self.assertTrue(documents.is_document(name))
                self.assertEqual(found(files=[*FILES, name]), [f"{name}: a document that is not in the register"])
        for name in ["src/main.rs", "Cargo.toml", "Cargo.lock", ".gitattributes", ".gitignore", "Dockerfile", "compose.yaml", "werkzeug/haken/muster.txt",
                     "tests/test_license.py", "src/license.rs", "docs/example.py", "docs/example.sh", "vektoren/wege.json", ".forgejo/workflows/ci.yml"]:
            with self.subTest(name=name):
                self.assertFalse(documents.is_document(name))
                self.assertEqual(found(files=[*FILES, name]), [])

    def test_an_entry_that_fits_nothing_is_a_fault(self):
        for line, fault in [
            ("user docs/gone.md", "docs/gone.md: no such file"),
            ("legal gone/", "gone/: no such folder"),
            ("legal LICENSE", "LICENSE: named twice"),
            ("legal abruf/lizenzen/one-1.0/LICENSE-MIT", "abruf/lizenzen/one-1.0/LICENSE-MIT: named twice"),
            ("nice docs/setup.md", "a line of another form: nice docs/setup.md"),
            ("docs/setup.md", "a line of another form: docs/setup.md"),
            ("user  docs/setup.md", "a line of another form: user  docs/setup.md"),
        ]:
            with self.subTest(line=line):
                self.assertEqual(found([*LINES, line]), [fault])

    def test_code_cannot_pass_as_a_document(self):
        for line, name in [("technical src/main.rs", "src/main.rs"), ("technical src/", "src/main.rs"), ("house Cargo.toml", "Cargo.toml"),
                           ("house Cargo.lock", "Cargo.lock")]:
            with self.subTest(line=line):
                self.assertEqual(found([*LINES, line]), [f"{name}: in the register, and no document"])
        self.assertEqual(found(files=[*FILES, "abruf/lizenzen/build.rs"]), ["abruf/lizenzen/build.rs: in the register, and no document"])

    def test_the_register_stands_in_itself_and_is_not_empty(self):
        self.assertEqual(found(without(f"house {REGISTER}")), [f"{REGISTER}: a document that is not in the register"])
        self.assertEqual(documents.faults("# nothing\n", FILES), ["the register names no document"])
        self.assertEqual(documents.faults("", FILES), ["the register names no document"])

    def test_both_languages_stand_side_by_side(self):
        other_kind = ["technical docs/setup.de.md" if l == "user docs/setup.de.md" else l for l in LINES]
        self.assertEqual(found(other_kind), ["docs/setup.de.md: not behind docs/setup.md with the same kind"])
        self.assertEqual(found([*without("user docs/setup.de.md"), "user docs/setup.de.md"]),
                         ["docs/setup.de.md: not behind docs/setup.md with the same kind"])
        alone = [f for f in FILES if f != "docs/setup.md"]
        self.assertEqual(found(without("user docs/setup.md"), alone), ["docs/setup.de.md: not behind docs/setup.md with the same kind"])


if __name__ == "__main__":
    unittest.main()

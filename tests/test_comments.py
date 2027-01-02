# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""The fence on what a comment may not carry, and the samples that tear it.

Every sample stands in a string, which is no comment, so this file is read by
the fence like any other."""
import pathlib
import unittest

from tests import comments, gitquery, hookrules

ROOT = pathlib.Path(__file__).resolve().parent.parent

#: The licence texts are the words of others.
OTHERS = ("LICENSE", "abruf/lizenzen/")

CODE = "a reference code"
COMMIT = "a commit"
WORK = "a numbered piece of work"
MACHINE = "a machine"
CHOICE = "a choice and who made it or when"
PERSON = "the name of a person"

TORN = {
    CODE: ["The limit holds (SY-12).", "As F-66 asks, one line for each.", "The reader of D4 is kept.", "Closes the gap (B7)."],
    COMMIT: ["The cases of the app (1d254baa)."],
    WORK: ["The pure half of slice 2.", "Die reine Hälfte von Scheibe 2.", "Finding 7: the line is lost.", "Befund 12 steht hier.",
           "Rule 7 runs through the file.", "The house rule for prose rides along.", "-" * 64 + " 1, 2: the vectors",
           "-" * 64 + " 9: malformed is not empty", "-" * 64 + " network (19 to 22, 26, 27)"],
    MACHINE: ["Runs on the VPS, beside its runner.", "Auf dem VPS gemessen.", "Our VPS answers first.", "Der VPS antwortet zuerst."],
    CHOICE: ["Approved by the owner.", "Approved by us.", "Decided by our reviewer, so it stays.", "The maintainer decided against a cap.",
             "As decided, the cap stays.", "One would do, but we decided on ten.", "csv, approved for the program on 2026-11-27",
             "Decided on 25.11.2026.", "The owner's decision was ten.", "A ruling of the lead.", "Entschieden von dem Betreiber.",
             "Freigegeben durch den Leiter."],
    PERSON: ["Erika wants ten of them.", "So that Erika's host keeps up."],
}

KEPT = ["The gate decides which write passes.", "What is reachable is decided by the proxy in front.",
        "Whether this caller may listen is decided before accepting.", "Nothing was decided, and the device comes back.",
        "It names the accounts, and the operator decides.", "A full pass the operator confirmed.",
        "It runs on a VPS or a small computer at home.",
        "SHA-1 and SHA-256, UTF-8, RFC 6455, ML-KEM-768 and ISO 8601.", "Stage 1 builds the binary, step 2 copies it.",
        "Measured on 25.11.2026: three pages.", "The findings of a probe, two of them.", "As a rule 10 seconds are enough.",
        "`approved by the owner` is the text of a button.", "-" * 64 + " the vectors", "-" * 64 + " what stands (and what does not)",
        "The owner of a token comes from the store.", "An entry that is no address is an error."]


class Comments(unittest.TestCase):

    def setUp(self):
        self.rules = hookrules.load()

    def found(self, path, text):
        return comments.faults(self.rules, path, text, {"Erika"})

    def test_each_form_is_found(self):
        for what, samples in TORN.items():
            for sample in samples:
                with self.subTest(sample=sample):
                    self.assertEqual(self.found("src/a.rs", f"let a = 1;\n// {sample}\n"), [(2, what)])

    def test_what_says_what_the_code_does_passes(self):
        for sample in KEPT:
            with self.subTest(sample=sample):
                self.assertEqual(self.found("src/a.rs", f"// {sample}\n"), [])

    def test_every_kind_of_file_is_read(self):
        said = "the runner on the VPS"
        for path, text, line in (
                ("src/a.rs", f"/* one\n   {said} */", 2), ("src/a.rs", f"let a = 1; // {said}", 1), ("src/a.rs", f"//! {said}", 1),
                ("tests/a.py", f'def a():\n    """One.\n\n    {said}\n    """\n', 4), ("tests/a.py", f"a = 1  # {said}\n", 1),
                ("werkzeug/a.sh", f"a=1\n# {said}", 2), ("Dockerfile", f"# {said}", 1), ("compose.yaml", f"a: 1  # {said}", 1),
                ("Cargo.toml", f"# {said}", 1), ("werkzeug/haken/pre-push", f"# {said}", 1), (".gitignore", f"# {said}", 1),
                (".gitattributes", f"# {said}", 1), ("a/b.service", f"# {said}", 1), ("werkzeug/haken/crates.txt", f"# one\ncsv # {said}", 2),
                ("docs/a.md", f"# One\n\n{said}\n", 3), ("vektoren/README.md", said, 1),
                ("vektoren/a.json", f'{{\n "_was": "{said}"\n}}', 2), ("vektoren/a.json", f'{{\n "_note": [\n  "one",\n  "{said}"\n ]\n}}', 4)):
            with self.subTest(path=path, text=text):
                self.assertEqual(self.found(path, text), [(line, MACHINE)])

    def test_what_is_no_comment_is_left_alone(self):
        said = "the runner on the VPS"
        for path, text in (
                ("src/a.rs", f'let a = "// {said}";'), ("tests/a.py", f'a = "{said}"\n'), ("werkzeug/a.sh", f'a="{said}"'),
                ("vektoren/a.json", f'{{\n "_was": "one",\n "title": "{said}"\n}}'),
                ("vektoren/a.json", f'{{\n "_note": [\n  "one"\n ],\n "title": "{said}"\n}}'),
                ("vektoren/a.csv", said), ("docs/a.md", f"one\n```\n{said}\n```\n"), ("werkzeug/haken/crates.txt", f"{said}"),
                # A page may number rules of its own.
                ("docs/a.md", "It is logged once (rule 3).")):
            with self.subTest(path=path, text=text):
                self.assertEqual(self.found(path, text), [])

    def test_a_sentence_is_read_over_the_end_of_its_line(self):
        self.assertEqual(self.found("src/a.rs", "/// The cap is approved\n/// by the owner.\n"), [(1, CHOICE)])
        self.assertEqual(self.found("werkzeug/a.sh", "# One line. This is the house\n# rule.\n# Runs on the\n# VPS.\n"), [(1, WORK), (3, MACHINE)])

    def test_the_head_of_a_file_gives_the_name_and_is_no_fault(self):
        head = "# Copyright (C) 2026 Erika Muster\n"
        self.assertEqual(comments.holder_of(f"# a\n{head}"), {"Erika", "Muster"})
        self.assertEqual(comments.holder_of("# a\n" * 10 + head), set())
        self.assertEqual(self.found("tests/a.py", head), [])

    def test_no_file_of_this_repository_carries_one(self):
        texts = {name: (ROOT / name).read_text(encoding="utf-8") for name in gitquery.tracked() if not name.startswith(OTHERS)}
        holder = set().union(*(comments.holder_of(text) for text in texts.values()))
        self.assertTrue(holder, "no head of a file names a holder")
        for ending, least in ((".rs", 70), (".py", 30), (".sh", 8), (".md", 15), (".json", 100), (".txt", 3)):
            read = [name for name in texts if name.endswith(ending)]
            self.assertGreaterEqual(len(read), least, f"only {len(read)} files {ending} were read")
        found = [f"{name}:{line}: {what}" for name, text in sorted(texts.items())
                 for line, what in comments.faults(self.rules, name, text, holder)]
        self.assertEqual(found, [], f"{len(found)} lines:\n" + "\n".join(found))


if __name__ == "__main__":
    unittest.main()

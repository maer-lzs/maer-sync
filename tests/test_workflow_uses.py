# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""That the CI run pulls in no foreign building block unnoticed.

An action or an image in a workflow runs code from somewhere else, usually at
a tag that can move. That is a dependency like a crate. The fence reads every
workflow and refuses each one without an entry in tests/workflows.py. Whatever
its reader (tests/workflow_yaml.py) does not know is refused too, with its line.
An image named inside a shell command is not seen here.
"""
import pathlib
import tempfile
import unittest

from tests import workflows
from tests.workflow_yaml import Unreadable, read

ROOT = pathlib.Path(__file__).resolve().parent.parent
HEAD = "jobs:\n  a:\n    steps:\n"


def steps(text):
    """A workflow with these steps, written as they stand six columns in."""
    return HEAD + "".join(f"      {line}\n" if line else "\n" for line in text.split("\n"))


class NoForeignBuildingBlock(unittest.TestCase):
    def test_the_workflows_of_this_repository_are_clean(self):
        read_ones = workflows.workflows_under(ROOT)
        self.assertGreater(len(read_ones), 0, "no workflow was read")
        for path in read_ones:
            with self.subTest(workflow=path.name):
                self.assertEqual([], workflows.foreign(path.read_text(encoding="utf-8")))

    def test_every_folder_a_server_reads_is_read_at_any_depth(self):
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            names = [".forgejo/workflows/a.yml", ".gitea/workflows/b.yaml", ".github/workflows/deep/c.yml"]
            for name in [*names, ".forgejo/workflows/notes.txt", "docs/d.yml"]:
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text("", encoding="utf-8")
            self.assertEqual(names, [p.relative_to(root).as_posix() for p in workflows.workflows_under(root)])

    def test_a_block_is_found_in_every_form_yaml_gives_a_key(self):
        for step in ("- uses: a/b@v1", "- uses : a/b@v1", '- "uses": a/b@v1', "- 'uses': 'a/b@v1'", '- "u\\x73es": a/b@v1',
                     "- uses:\n    a/b@v1", "- uses: # c\n    a/b@v1", "- uses: >-\n    a/b@v1", "- uses: |\n    a/b@v1",
                     "- uses: a/b@v1 # c", "- { uses: a/b@v1, with: { x: 1 } }", '- {"uses":"a/b@v1"}',
                     "- {name: x,'uses':'a/b@v1'}", "- { uses:\n      a/b@v1 }", "- { name: x,\n    uses: a/b@v1 }",
                     "-\n  uses: a/b@v1", "- with:\n    x: 1\n  uses: a/b@v1"):
            with self.subTest(step=step):
                self.assertEqual(["a/b@v1"], workflows.foreign(steps(step)))

    def test_a_block_beside_a_text_value_is_found(self):
        for step in ("- if: >-\n    true\n  uses: a/b@v1", "- name: |\n    x\n  uses: a/b@v1", "- env: |\n  uses: a/b@v1",
                     "- name: x  # options: |\n  uses: a/b@v1", "- name: arrow :>\n  uses: a/b@v1",
                     "- name: x\n    goes on\n  uses: a/b@v1", "- run: |\n    uses: z/z@v9\n- uses: a/b@v1",
                     "- run: echo }\n- { name: x,\n    uses:\n      a/b@v1 }", "- run: echo ]\n- { name: x,\n    uses:\n      a/b@v1 }"):
            with self.subTest(step=step):
                self.assertEqual(["a/b@v1"], workflows.foreign(steps(step)))

    def test_every_block_is_named_and_a_whole_job_from_elsewhere_too(self):
        self.assertEqual(["a/b@v1", "c/d@v2"], workflows.foreign(steps('- uses: a/b@v1\n- {"uses":"c/d@v2"}')))
        self.assertEqual(["a/b/.github/workflows/c.yml@v1"],
                         workflows.foreign("jobs:\n  a:\n    uses: a/b/.github/workflows/c.yml@v1\n"))

    def test_an_image_is_a_foreign_block(self):
        for job in ("container: node:latest", "container:\n      image: node:latest", "container: {image: node:latest}",
                    "services:\n      db:\n        image: node:latest", "services: {db: {image: node:latest}}",
                    "services: {db: node:latest}", "services: node:latest"):
            with self.subTest(job=job):
                self.assertEqual(["node:latest"], workflows.foreign(f"jobs:\n  a:\n    {job}\n    steps: []\n"))

    def test_a_block_that_is_no_text_is_named_as_it_stands(self):
        self.assertEqual(["['a/b@v1']"], workflows.foreign(steps("- uses: [a/b@v1]")))

    def test_an_entry_allows_a_block_only_when_it_is_held_fast(self):
        fast = ["a/b@" + "0" * 40, "node@sha256:" + "0" * 64]
        loose = ["a/b@" + "0" * 41, "a/b@v1", "a/b@main", "node:latest", "node"]
        text = steps("\n".join(f"- uses: {name}" for name in fast + loose))
        self.assertEqual(loose, workflows.foreign(text, allowed=dict.fromkeys(fast + loose, "a reason")))
        self.assertEqual(fast + loose, workflows.foreign(text, allowed={}))

    def test_shell_text_and_comments_are_no_blocks(self):
        for step in ("- run: |\n    echo \"uses: x/y@v1\"\n    uses: z/z@v9\n    a && b &\n    ls *.txt",
                     '- run: "echo {uses: a/b@v1}"', "- name: 'x, uses: c/d'", "- run: echo ok && [ ! -f x ] # uses: a/b",
                     "- run: test -d y &&\n    [ ! -f x ]", "- run: echo a, !b", "- run: echo don't [ ! -f x ]",
                     "- {uses:a/b@v1: ''}", "# uses: a/b@v1\n- run: rm -rf \"$W\"/* && echo done"):
            with self.subTest(step=step):
                self.assertEqual([], workflows.foreign(steps(step)))

    def test_a_file_without_jobs_is_refused(self):
        for text in ("", "# only a comment\n", "on: push\n", "jobs:\n", "- a\n", "jobs: a\n", "jobs: {}\n", "jobs: [a]\n",
                     "jobs:\n  a: b\n", "jobs:\n  a: {}\n  b: c\n"):
            with self.subTest(text=text):
                self.assertEqual(["1: no jobs"], workflows.foreign(text))


#: The edges of what the reader takes: the shortest text for each, and the value
#: YAML gives it.
EDGES = [
    ('"\\0\\a\\b\\t\\n\\v\\f\\r\\e\\ \\"\\/\\\\\\\t"', '\x00\x07\x08\t\n\x0b\x0c\r\x1b "/\\\t'),
    ('\n---', ''),
    ('# c\n---\n- a\n', ['a']),
    ('-', ['']),
    ('-\n - ', [['']]),
    ('a:  # ?\n -\n', {'a': ['']}),
    ('b:', {'b': ''}),
    ("'': ", {'': ''}),
    ('>', ''),
    ('a: |2\n ', {'a': ''}),
    ('a: |2-\n\n  ', {'a': ''}),
    ('a: |2\n   b\n', {'a': ' b\n'}),
    ('a: |+\n \n  b\n', {'a': '\nb\n'}),
    ('a: |\n \n  b\n', {'a': '\nb\n'}),
    ('- "a\n\n  b"', ['a\nb']),
    ("''#", ''),
    ('{"a":b}', {'a': 'b'}),
    ('{a}', {'a': ''}),
    ('"\\x61"', 'a'),
    ('"\\U0001F600"', '\U0001f600'),
    ('"\\U0010FFFF"', '\U0010ffff'),
    ('a: "a\\\n  b"', {'a': 'ab'}),
    ('"a\n  b"', 'a b'),
    ('"a \t\n  b"', 'a b'),
    ('a\nb', 'a b'),
    ('- a:\n- b\n', [{'a': ''}, 'b']),
    ('"a\'\'b"', "a''b"),
    ('[a # c\n  , b]', ['a', 'b']),
    ('{a: b # c\n  }', {'a': 'b'}),
    ('a: [b] # c\nd: e\n', {'a': ['b'], 'd': 'e'}),
    ('a: [b]#c\n', {'a': ['b']}),
    ('a: {b: [c, d], e: }\n', {'a': {'b': ['c', 'd'], 'e': ''}}),
    ('a: [b, c,]\n', {'a': ['b', 'c']}),
    ('a: [-b]\n', {'a': ['-b']}),
    ('- a\n -b\n', ['a -b']),
    ('a : b\n', {'a': 'b'}),
    ('- \n', ['']),
]
#: The edges of what it turns down: the text, the line and the form it names.
REFUSED_EDGES = [
    ('[ |', 1, 'block text'),
    ('[>', 1, 'block text'),
    ('...\n', 1, 'a directive or a second document'),
    ('-\n? ', 2, 'a line that belongs nowhere'),
    ('a:\n@', 2, 'a line that belongs nowhere'),
    ("'", 1, 'a quoted text without its end'),
    ('[b:', 1, 'a flow collection without its end'),
    ('@ #b:', 1, 'a value that starts with an indicator'),
    (': ', 1, 'a key that starts with an indicator'),
    ('a: |\r\n\n|', 3, 'a line that belongs nowhere'),
    ("''a:", 1, 'text behind a quoted text or a flow collection'),
    ("...a\n#\n''a:", 1, 'a directive or a second document'),
    ('"`\n"a":b"', 2, 'text behind a quoted text or a flow collection'),
    ("'']", 1, 'text behind a quoted text or a flow collection'),
    ('{ #', 1, 'a flow collection without its end'),
    ('[#- - ', 1, 'a value that starts with an indicator'),
    ('{- ', 1, 'a value that starts with an indicator'),
    ('{a{- ', 1, 'a comma is missing'),
    ('[-', 1, 'a flow collection without its end'),
    ('["a":b', 1, 'a flow collection without its end'),
    ('{a: ]', 1, 'a comma is missing'),
    ("['a': ,a>b", 1, 'a flow collection without its end'),
    ('\'"a\\\n  b"a:', 1, 'a quoted text without its end'),
    ('"\\U00110000"', 1, 'an escape this reader does not know'),
    ('{"a\\\n  b"', 2, 'a flow collection without its end'),
    ('"\n', 1, 'a quoted text without its end'),
    ('a: \'b\'\n"\\q": 1\n', 2, 'an escape this reader does not know'),
    (" ...\n#\n''a:", 3, 'plain text that goes on after a comment'),
    ('a: [? b]\n', 1, 'explicit key'),
    ('a: [?b]\n', 1, 'explicit key'),
    ('a: - \n', 1, 'a list on the line of its key'),
    ('a: b\n # c\n  d\n', 3, 'plain text that goes on after a comment'),
    ('a: "b"\n "c"\n', 2, 'a line that belongs nowhere'),
    ('a: {b: c,\n    "\\q": 1}\n', 2, 'an escape this reader does not know'),
]


class TheReader(unittest.TestCase):
    def test_the_edges_of_the_reader_stay_where_they_are(self):
        for text, value in EDGES:
            with self.subTest(text=text):
                self.assertEqual(value, read(text))
        for text, line, form in REFUSED_EDGES:
            with self.subTest(text=text), self.assertRaises(Unreadable) as refused:
                read(text)
            self.assertEqual((line, form), (refused.exception.line, refused.exception.form), text)

    def test_a_tab_behind_a_dash_parts_as_a_space_does(self):
        self.assertEqual([[""], [""], ["a"]], [read("-\t"), read("-\t# c"), read("-\n  a")])

    def test_what_it_cannot_read_is_refused_with_line_and_form(self):
        for text, line, form in (("a: &x 1\n", 1, "anchor"), ("a: 1\nb: *x\n", 2, "alias"), ("a:\n  - &x\n    b: 1\n", 2, "anchor"),
                                 ("a:\n  <<: b\n", 2, "merge key"), ("a: {<<: b}\n", 1, "merge key"),
                                 ("a: { b: &x 1, c: *x }\n", 1, "anchor"),
                                 ("a:\n  - !!str b: 1\n", 2, "tag"), ("a: !x b\n", 1, "tag"), ("a: [ ! -f x ]\n", 1, "tag"),
                                 ("a:\n  - ? b\n    : c\n", 2, "explicit key"), ("a: { ? b : c }\n", 1, "explicit key"),
                                 ("a: 1\na: 2\n", 2, "a key given twice"), ("a: {b: 1, b: 2}\n", 1, "a key given twice"),
                                 ("a:\n\tb: 1\n", 2, "a tab as indentation"),
                                 ("a: 1\n---\nb: 2\n", 2, "a directive or a second document"),
                                 ("%YAML 1.1\n", 1, "a directive or a second document"),
                                 ("a: 1\rb: 2\n", 1, "an unusual line break"),
                                 ('a: "\\q"\n', 1, "an escape this reader does not know"),
                                 ("a: b: c\n", 1, "a colon inside plain text"),
                                 ("a: { b: 1\n", 1, "a flow collection without its end"),
                                 ("a: 1\n  b: 2\n", 2, "a colon inside plain text"),
                                 ("a: 1\nb\n", 2, "a line that belongs nowhere"),
                                 ("a:\n    b: 1\n   c: 2\n", 3, "a line that belongs nowhere"),
                                 ("- a: 1\n   b: 2\n", 2, "a colon inside plain text"),
                                 ("a: |\n    b\n  c: 1\n", 3, "a line that belongs nowhere"),
                                 ("a: 'b'\n  c: 1\n", 2, "a line that belongs nowhere"),
                                 ("- \ta: 1\n", 1, "a tab as indentation"),
                                 ("a: - b\n", 1, "a list on the line of its key"),
                                 ("@a: 1\n", 1, "a key that starts with an indicator"),
                                 ("a: @b\n", 1, "a value that starts with an indicator"),
                                 ("a: [@b]\n", 1, "a value that starts with an indicator"),
                                 ("a: |x\n", 1, "the head of a block text"),
                                 ("a: |\n     \n  b\n", 3, "a block text that starts with a deeper blank line"),
                                 ("a: b # c\n  d\n", 2, "plain text that goes on after a comment"),
                                 ("a: [b # c\n  d]\n", 1, "plain text that goes on after a comment"),
                                 ("a: [b,\nc]\n", 2, "a line that is not deep enough"),
                                 ("a: 'b' c\n", 1, "text behind a quoted text or a flow collection"),
                                 ("a: [b,\n", 2, "a flow collection without its end"),
                                 ("a: ['b\n", 1, "a quoted text without its end"),
                                 ("a: [[b]: c]\n", 1, "a collection as a key"), ("a: {[b]}\n", 1, "a collection as a key"),
                                 ("a: ['b' 'c']\n", 1, "a comma is missing"),
                                 ('a: "\\xzz"\n', 1, "an escape this reader does not know"),
                                 ('"\\q": 1\n', 1, "an escape this reader does not know")):
            with self.subTest(text=text), self.assertRaises(Unreadable) as refused:
                read(text)
            self.assertEqual((line, form), (refused.exception.line, refused.exception.form), text)

    def test_what_it_reads_has_the_value_yaml_gives_it(self):
        for text, value in (("---\na: 1 # c\nb:\n- x\n- y: z\n  w: ''\n", {"a": "1", "b": ["x", {"y": "z", "w": ""}]}),
                            ("a: |\n  # text\n\n  b: c\nd: e\n", {"a": "# text\n\nb: c\n", "d": "e"}),
                            ("a: one\n  two\n\nb: 'it''s'\n", {"a": "one two", "b": "it's"}),
                            ('a: "x\\n\\u00e4"\n', {"a": "x\n\u00e4"}), ("a: [b, {c: d}, e: f]\n", {"a": ["b", {"c": "d"}, {"e": "f"}]}),
                            ("- - a\n  - b\n-\n", [["a", "b"], ""]), ("a: b#c d\n", {"a": "b#c d"})):
            with self.subTest(text=text):
                self.assertEqual(value, read(text))


if __name__ == "__main__":
    unittest.main()

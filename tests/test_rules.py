# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The tables of the hooks (werkzeug/haken/rules.py), entry by entry, asked in
process. That the hooks ask them at all is witnessed over real commits by
werkzeug/haken/test-haken.sh."""
import io
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from tests import gitquery, hookrules

HANDED_ON_NEVER = ("GIT_SHALLOW_FILE GIT_REPLACE_REF_BASE GIT_DIFF_OPTS GIT_EXTERNAL_DIFF GIT_ATTR_SOURCE "
                   "GIT_LITERAL_PATHSPECS GIT_GLOB_PATHSPECS GIT_NOGLOB_PATHSPECS GIT_ICASE_PATHSPECS").split()
WORDS = """und nicht ist ein eine einen einem einer mit für fuer auf von zu dem des wird werden sind noch nur schon
    auch oder aber wenn weil dass zum zur bei nach aus wie sich mehr kein keine jetzt hier dort immer der das zeile
    sitzung steht geht bleibt""".split()


class Loading(unittest.TestCase):
    def test_a_git_tree_fails_when_the_rules_do_not_load(self):
        # Skipping is right only in a copy without git. In a git tree a
        # rules.py that does not load is a broken fence, and the fence fails.
        gitquery.need_git()
        case = "tests.test_rules.Tables.test_the_kind_of_a_file"
        with tempfile.TemporaryDirectory() as work:
            copy = pathlib.Path(work)
            for name in ("tests/__init__.py", "tests/gitquery.py", "tests/hookrules.py", "tests/test_rules.py",
                         "werkzeug/haken/rules.py", "werkzeug/haken/muster.txt"):
                (copy / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(gitquery.ROOT / name, copy / name)
            gitquery.in_tree(copy, "init", "-q", check=True)
            gitquery.in_tree(copy, "add", "-A", check=True)
            for gone, red in ((None, False), ("werkzeug/haken/muster.txt", True)):
                with self.subTest(gone=gone):
                    if gone:
                        (copy / gone).unlink()
                    done = subprocess.run([sys.executable, "-m", "unittest", case], cwd=copy, env=gitquery.apart(),
                                          capture_output=True, text=True, timeout=60)
                    self.assertEqual(done.returncode != 0, red, done.stderr[-400:])
                    self.assertNotIn("skipped", done.stderr)


class Tables(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rules = hookrules.load()

    def test_no_name_that_moves_an_answer_of_git_is_handed_on(self):
        with mock.patch.dict(os.environ, {**{name: "x" for name in HANDED_ON_NEVER}, "GIT_OF_THE_CALLER": "kept"}):
            handed = hookrules.load().ENVIRONMENT
        self.assertEqual([name for name in HANDED_ON_NEVER if name in handed], [])
        self.assertEqual(handed["GIT_OF_THE_CALLER"], "kept")
        self.assertEqual((handed["GIT_NO_REPLACE_OBJECTS"], handed["GIT_GRAFT_FILE"]), ("1", "/dev/null/none"))

    def test_every_temporary_place_needs_the_mark(self):
        rules = self.rules
        for root, named in (("/private/tmp/a", True), ("/tmp/a", True), ("/private/var/folders/a", True), ("/var/folders/a", True),
                            ("/var/tmp/a", True), ("/home/a/scratchpad/b", True), ("/home/a/scratchpad", True),
                            ("/home/a", False), ("/tmpfs/a", False), ("/home/tmp/a", False)):
            for marked in (False, True):
                with self.subTest(root=root, marked=marked), mock.patch.object(rules, "ROOT", root), \
                        mock.patch.object(rules.os.path, "realpath", lambda path: path), \
                        mock.patch.object(rules, "author_of", lambda _: next(iter(rules.AUTHORS))), \
                        mock.patch.object(rules, "git", lambda *_, **__: (0 if marked else 1, "")), \
                        mock.patch.object(rules, "staged_paths", lambda _: []):
                    found = rules.check_staged()
                    self.assertEqual(len(found), int(named and not marked), found)
                    # A commit that is made already has no place of its own.
                    self.assertEqual(rules.check_staged("a", []), [])

    def test_every_word_counts_and_one_alone_does_not(self):
        self.assertEqual([word for word in WORDS if not self.rules.is_german(f"{word} {word}")], [])
        self.assertEqual([word for word in WORDS if self.rules.is_german(f"{word} house")], [])
        self.assertEqual(self.rules.GERMAN_WORDS, set(WORDS))

    def test_the_language_of_a_line(self):
        for text, german in (("Straße Öl", True), ("Mär and Öl", False), ("Öl", False), ('say "und nicht" here', False),
                             ("say „und nicht“ here", False), ("say “und nicht” here", False), ("DES and MIT here", False),
                             ("UND NICHT", True), ("Und Nicht", True), ("A und nicht", True), ("Ä und that", True),
                             ("ZU and ZU here", False)):
            with self.subTest(text=text):
                self.assertEqual(self.rules.is_german(text), german)

    def test_every_kind_of_file_with_hash_comments(self):
        for path, alone, behind in (("a.sh", True, True), ("a.toml", True, True), ("a.yml", True, True), ("a.yaml", True, True),
                                    ("b/Dockerfile", True, True), ("b/pre-commit", True, True), ("b/commit-msg", True, True),
                                    ("b/pre-push", True, True), ("a.service", True, False), ("a.timer", True, False),
                                    (".gitignore", True, False), ("a.md", False, False), ("a.txt", False, False)):
            with self.subTest(path=path):
                self.assertEqual(self.rules.comments_of(path, "# one\nkey = 1 # two\n"),
                                 {**({1: "# one"} if alone else {}), **({2: "# two"} if behind else {})})
        self.assertEqual(self.rules.comments_of("a.rs", "# one\n// two"), {2: "// two"})
        self.assertEqual(self.rules.comments_of("a.py", "a = 1\n'two'\n"), {2: "'two'"})

    def test_where_a_hash_begins_a_comment(self):
        for line, comment in (("#!/bin/sh", None), ("  # a  ", "# a"), ("a#b", None), ("a # b", "# b"), ("a\t# b", "# b"), ('"a # b"', None),
                              ("'a # b'", None), ("'a' # b", "# b"), ("it's # b", "# b"), ('say "a # b', "# b"), ('"a\\" # b" # c', "# c"),
                              ("'a\\' # b", "# b"), ("a \\# b", None), ("nothing", None), ("it's", None),
                              ("'a\\' b ' # c' # d", "# d"), ('"\\"" \' # a\' # b', "# b")):
            with self.subTest(line=line):
                self.assertEqual(self.rules.hash_comment(line, True), comment)

    def test_the_comments_of_rust(self):
        for text, comments in (
                ("a // b\nc", {1: "// b"}), ("\n// a", {2: "// a"}), ('r"a"// b', {1: "// b"}), ("'r' // a", {1: "// a"}), ('"// a" // b', {1: "// b"}), ('"a\\"// b" // c', {1: "// c"}), ('r"a\\" // b', {1: "// b"}),
                ('r#"a" // b"# // c', {1: "// c"}), ('br##"a"# // b"## // c', {1: "// c"}), ("'\"' // a", {1: "// a"}),
                ("'\\'' // a", {1: "// a"}), ("/* a\nb */ c", {1: "/* a", 2: "b */"}), ("/* a /* b */ c\n*/ d // e", {1: "/* a /* b */ c", 2: "*/ // e"}),
                ("/* a // b */ c", {1: "/* a // b */"}), ("/* a //* b */ c */ d", {1: "/* a //* b */ c */"}), ("/* a", {1: "/* a"}),
                ('"open // a', {}), ('r"open // a', {}), ("*/ a // b", {1: "*/ // b"}), ("/* a */ b /* c */", {1: "/* a */ /* c */"}),
                ("fn a<'b>() {} // c", {1: "// c"}), ('/* "a */ // b', {1: '/* "a */ // b'})):
            with self.subTest(text=text):
                self.assertEqual(self.rules.rust_comments(text), comments)

    def test_the_comments_of_python(self):
        for text, comments in (
                ("#!/usr/bin/python3\n# a\nb = 1  # c\n", {2: "# a", 3: "# c"}), ('"""a\n  b"""\n', {1: '"""a', 2: 'b"""'}),
                ('a = "b"\n', {}), ('def a():\n    "b"\n    c("d")\n', {2: '"b"'}), ('a = 1\n"b"\n', {2: '"b"'}),
                ('# a\n\n"b"\n', {1: "# a", 3: '"b"'}), ('if a:\n    b\n"c"\n', {3: '"c"'}), ('a = (1,\n     "b")\n', {})):
            with self.subTest(text=text):
                self.assertEqual(self.rules.python_comments("a.py", text), comments)
        for text in ("a = (", "  a\n b\n", "'''a"):
            with self.subTest(text=text), self.assertRaisesRegex(ValueError, "cannot be read as Python: b.py"):
                self.rules.python_comments("b.py", text)

    def test_the_crates_a_table_names(self):
        for data, names in (
                ({"dependencies": {"a": "1"}, "dev-dependencies": {"b": {"version": "1"}}}, {"a", "b"}),
                ({"target": {"x": {"build-dependencies": {"c": "1"}}}, "workspace": {"dependencies": {"d": "1"}}}, {"c", "d"}),
                ({"dependencies": {"a": {"package": "e"}}}, {"e"}), ({"replace": {"f": {"git": "g"}}}, {"f from elsewhere"}),
                ({"patch": {"crates-io": {"g": {"registry": "h"}}}}, {"g from elsewhere"}),
                ({"dependencies": {"h": {"registry-index": "i"}}}, {"h from elsewhere"}),
                ({"package": {"name": "own"}, "features": {"full": ["a"]}}, set())):
            with self.subTest(data=data):
                self.assertEqual(self.rules.crates_of_table(data), names)
        self.assertEqual(self.rules.crates_of_table({"dependencies": {"own-dependencies": "1"}}), {"own-dependencies"})
        with self.assertRaisesRegex(ValueError, "dependencies is no table"):
            self.rules.crates_of_table({"dependencies": 1})
        self.assertEqual(self.rules.OWN_CRATES, {"maer-sync", "maer-sync-abruf"})

    def test_the_crates_of_a_lock_file(self):
        text = f'name = "a"\nsource = "{self.rules.REGISTRY}"\nname = "b"\nsource = "git+c"\n# name = "d"\n name = "e"\n'
        self.assertEqual(self.rules.crates_of_lock(text), {"a", "b", "one from git+c"})

    def test_a_list_or_a_file_of_patterns_that_is_not_whole_ends_the_run(self):
        read = self.rules.read_patterns
        entries = lambda path: self.rules.read_list(path, "list")
        for reader, text, says in ((entries, None, "the list is missing"), (entries, "", "the list is empty"), (entries, "# a\n\n", "the list is empty"),
                                   (read, None, "the list of patterns is missing"), (read, "never a\n", "holds no access pattern"),
                                   (read, "access a\n", "names no file that is never committed"), (read, "axess a\n", "a line of unknown kind"),
                                   (read, "access (a\nnever b\n", "cannot be read"), (read, "access a\nnever (b\n", "cannot be read"),
                                   (read, "access a\nnever b\nexcept c (d\n", "cannot be read")):
            with self.subTest(text=text, says=says), tempfile.TemporaryDirectory() as work:
                path = os.path.join(work, "a")
                if text is not None:
                    with open(path, "w", encoding="utf-8") as handle:
                        handle.write(text)
                with self.assertRaisesRegex(SystemExit, says):
                    reader(path)
        with tempfile.NamedTemporaryFile("w", encoding="utf-8") as whole:
            whole.write("# a\n\n  \nb # a reason\nc d\n")
            whole.flush()
            self.assertEqual(entries(whole.name), ["b", "c d"])
        with tempfile.NamedTemporaryFile("w", encoding="utf-8") as whole:
            whole.write("# a\n\naccess a b\nexcept c,d e f\nexempt g h i\nnever j\n")
            whole.flush()
            access, exceptions, exempt, never = read(whole.name)
            self.assertEqual(([p.pattern for p in access], [(paths, p.pattern) for paths, p in exceptions], exempt, [p.pattern for p in never]),
                             (["a b"], [({"c", "d"}, "e f")], {"g": "h i"}, ["j"]))
            self.assertTrue(access[0].search("A B") and never[0].search("J") and not exceptions[0][1].search("E F"))

    def test_only_the_head_of_a_file_carries_its_dash(self):
        head = ["Mär — an audio player for self-hosted open ecosystems", "Copyright (C) 2026 Someone — Else",
                "SPDX-License-Identifier: A — B", "Additional terms apply — see LICENSE-ADDITIONAL-TERMS"]
        for mark in ("//", "//!", "#"):
            for line in head:
                with self.subTest(mark=mark, line=line):
                    self.assertTrue(any(known.match(f"{mark} {line}") for known in self.rules.HEADER))
                    self.assertFalse(any(known.match(f"{mark} so {line}") for known in self.rules.HEADER))

    def test_a_path_is_shown_on_one_line(self):
        for path, shown in (("a/ä b.md", "a/ä b.md"), ("a\nb", "'a\\nb'"), ("a\x7fb", "'a\\x7fb'"), ("ä\x1f", "'\\xe4\\x1f'")):
            with self.subTest(path=path):
                self.assertEqual(self.rules.shown(path), shown)

    def test_the_kind_of_a_file(self):
        for path, kind in (("a/b.rs", ".rs"), ("a.b/c", ""), ("a/Dockerfile", "Dockerfile"), (".gitignore", ""), ("a.tar.gz", ".gz")):
            with self.subTest(path=path):
                self.assertEqual(self.rules.kind_of(path), kind)

    def test_the_message_as_the_editor_leaves_it(self):
        scissors = self.rules.SCISSORS
        text = f"One\n# two\nthree\n{scissors}\nfour"
        self.assertEqual(self.rules.stored_message(text, True), "One\nthree")
        self.assertEqual(self.rules.stored_message(text, False), text)
        self.assertEqual(self.rules.stored_message("One\n# two", True), "One")

    def test_a_commit_that_cannot_be_read_whole_is_refused(self):
        clean = b"tree a\nauthor b\n\nOne\n\ntwo\n"
        for answer, says in (((1, b""), "cannot be read"), ((0, clean + b"\0"), "NUL byte"), ((0, clean + b"\xfc"), "no UTF-8"),
                             ((0, b"encoding c\n" + clean), "an encoding of its own")):
            with self.subTest(says=says), mock.patch.object(self.rules, "git_bytes", lambda *_: answer), \
                    self.assertRaisesRegex(SystemExit, says):
                self.rules.commit_of("a")
        with mock.patch.object(self.rules, "git_bytes", lambda *_: (0, clean)):
            self.assertEqual(self.rules.commit_of("a"), ([("tree", "tree a"), ("author", "author b")], "One\n\ntwo\n"))

    def test_a_change_is_asked_against_what_came_before(self):
        rules = self.rules
        for born, against in ((0, "HEAD"), (128, rules.EMPTY_TREE)):
            with self.subTest(born=born), mock.patch.object(rules, "git", lambda *_: (born, "")):
                self.assertEqual(rules.difference(), ["diff-index", "--cached", "-M", "--ignore-submodules=none", against])
        for headers, against in (([("tree", "tree a"), ("parent", "parent b"), ("parent", "parent c")], "b"), ([("tree", "tree a")], rules.EMPTY_TREE)):
            with self.subTest(headers=headers):
                self.assertEqual(rules.difference(headers, "d"), ["diff-tree", "-r", "-M", "--ignore-submodules=none", against, "d"])

    def test_the_paths_of_a_change(self):
        rules = self.rules
        fields = ["R100", "a.md", "b.md", "A", "c.md", "R090", "d.md", "d.rs", "C100", "Cargo.lock", "e.lock", "M", "f.md", ""]
        with mock.patch.object(rules, "git", lambda *_: (0, "\0".join(fields))):
            self.assertEqual(rules.staged_paths([]), [("b.md", "a.md"), ("c.md", None), ("d.rs", None), ("e.lock", None), ("f.md", None)])
        with mock.patch.object(rules, "git", lambda *_: (1, "\0".join(fields))), self.assertRaisesRegex(SystemExit, "cannot be read"):
            rules.staged_paths([])

    def test_a_file_is_read_where_the_change_is(self):
        rules, asked = self.rules, []
        with mock.patch.object(rules, "git_bytes", lambda *args: asked.append(args[-1]) or (0, "ä".encode())):
            self.assertEqual((rules.text_of("a"), rules.text_of("a", "b")), ("ä", "ä"))
        self.assertEqual(asked, [":a", "b:a"])
        for answer in ((1, b"a"), (0, b"a\0"), (0, b"\xfc")):
            with self.subTest(answer=answer), mock.patch.object(rules, "git_bytes", lambda *_: answer):
                self.assertIsNone(rules.text_of("a"))

    def test_the_added_lines_and_their_numbers(self):
        rules, asked = self.rules, []
        diff = b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@ x\n-a\n+b\n++c\rd\n@@ -9,0 +11 @@\n+\xfc\n\\ No newline\n"
        with mock.patch.object(rules, "git_bytes", lambda *args: asked.append(args) or (0, diff)):
            self.assertEqual(rules.added_lines("x", None, ["ask"]), [(1, "b"), (2, "+c\rd"), (11, "\ufffd")])
            rules.added_lines("x", "y", ["ask"])
        self.assertEqual([args[args.index("--") + 1:] for args in asked], [("x",), ("y", "x")])
        for answer in ((1, diff), (0, b"")):
            with self.subTest(rc=answer[0]), mock.patch.object(rules, "git_bytes", lambda *_: answer), \
                    self.assertRaisesRegex(SystemExit, "the staged change of x cannot be read"):
                rules.added_lines("x", None, [])

    def test_a_package_needs_no_approval_of_itself(self):
        rules = self.rules
        files = {"a/Cargo.lock": f'name = "own"\nsource = "{rules.REGISTRY}"\nname = "zz-new"\n', "a/Cargo.toml": '[package]\nname = "own"\n'}
        with mock.patch.object(rules, "text_of", lambda path, rev: files.get(path)):
            self.assertEqual(rules.check_crates({"a/Cargo.lock"}, None), ["a crate without approval in a/: zz-new"])
            self.assertEqual(rules.check_crates({"a/xCargo.lock", "Cargo.lock.md"}, None), [])

    def test_what_a_checkout_holds_as_git_would_store_it(self):
        with tempfile.TemporaryDirectory() as work:
            at = lambda name: os.path.join(work, name)
            for name, mode in (("plain", 0o644), ("run", 0o755), ("others", 0o645)):
                with open(at(name), "w", encoding="utf-8"):
                    pass
                os.chmod(at(name), mode)
            with open(at("text"), "w", encoding="utf-8") as handle:
                handle.write("plain")
            os.symlink("plain", at("link"))
            os.symlink("nowhere", at("dangling"))
            stored = {name: self.rules.stored(at(name)) for name in ("plain", "run", "others", "text", "link", "dangling", "missing")}
        self.assertEqual([stored[name][0] for name in ("plain", "run", "others", "link", "dangling")],
                         ["100644", "100755", "100644", "120000", "120000"])
        self.assertIsNone(stored["missing"])
        self.assertTrue(stored["plain"][1].startswith("e69de29bb2d1"))
        self.assertEqual(stored["link"][1], stored["text"][1])

    def test_a_checkout_that_cannot_be_listed_ends_the_run(self):
        entry = "100644 blob a\tb\0"
        for tree, files in (((1, entry), (0, "")), ((0, ""), (0, "")), ((0, entry), (1, ""))):
            with self.subTest(tree=tree, files=files), \
                    mock.patch.object(self.rules, "git", lambda name, *_: {"ls-tree": tree, "ls-files": files}.get(name, (0, ""))), \
                    self.assertRaisesRegex(SystemExit, "cannot be compared"):
                self.rules.check_checkout("a")

    def test_a_file_that_gains_no_line_is_not_read_as_a_program(self):
        for lines, found in (([], []), ([(1, "a = (")], ["cannot be read as Python: a.py"])):
            with self.subTest(lines=lines), mock.patch.object(self.rules, "text_of", lambda *_: "a = ("), \
                    mock.patch.object(self.rules, "added_lines", lambda *_: lines):
                self.assertEqual(self.rules.check_file("a.py", None, []), found)

    def test_a_question_nobody_knows_is_no_clean_answer(self):
        for args in ([], ["msg"], ["commit"], ["checkout"], ["staged", "a"], ["elsewhere", "a"], ["elsewhere"], ["checkout", "a", "b"], ["msg", "a", "b"],
                     ["commit", "a", "b"]):
            with self.subTest(args=args), mock.patch.object(self.rules.sys, "argv", ["rules.py", *args]), \
                    mock.patch.object(self.rules.sys, "stderr", io.StringIO()) as said:
                self.assertEqual(self.rules.main(), 2)
                self.assertTrue(said.getvalue().startswith("usage: "))

    def test_the_files_other_rules_hold_for(self):
        self.assertEqual([path for path in ("werkzeug/haken/test-haken.sh", "Cargo.lock", "src/contract.rs", "docs/a.md")
                          if self.rules.read_apart(path)], ["werkzeug/haken/test-haken.sh", "Cargo.lock", "src/contract.rs"])

    def test_the_label_of_a_header(self):
        value = 'api_key="' + "q7" * 12 + '"'
        for name, label in (("x-note", "x-note"), ("X-note", "3"), ("x note", "3"), ("-x", "3"), (value, "3")):
            with self.subTest(name=name):
                self.assertEqual(self.rules.header_label(name, 3), label)

    def test_the_headers_of_an_object(self):
        raw = "tree a\nmergetag object b\n type c\n\n d\nauthor e\n\nmessage\nheader f"
        self.assertEqual(self.rules.headers_of(raw), [("tree", "tree a"), ("mergetag", "mergetag object b\ntype c")])
        self.assertEqual(self.rules.headers_of(" a\nb c"), [("", " a"), ("b", "b c")])


if __name__ == "__main__":
    unittest.main()

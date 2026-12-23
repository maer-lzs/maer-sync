# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""Every alternative of every pattern in werkzeug/haken/muster.txt decides a
case of the table in tests/pattern_cases.py.

The fence reads each pattern into its parts and takes one of them away at a
time: an alternative, an optional part, a sign a bracket takes, a repetition.
The table has to tear on every such file, or a part of a pattern could go
without a word. A sign a bracket keeps out is not among them: without it the
pattern refuses more, never less.
"""
import os
import re
import shutil
import subprocess
import tempfile
import unittest

from tests import hookrules, pattern_cases


class Parts:
    """A pattern of the form muster.txt allows, as a tree that can be written
    back: an alternation of sequences of (atom, repetition)."""

    def __init__(self, text):
        self.text, self.pos = text, 0
        self.tree = self.alternation()
        assert self.pos == len(text), text

    def alternation(self):
        branches = [self.sequence()]
        while self.text[self.pos:self.pos + 1] == "|":
            self.pos += 1
            branches.append(self.sequence())
        return ["any", *branches]

    def sequence(self):
        items = []
        while self.pos < len(self.text) and self.text[self.pos] not in "|)":
            items.append([self.atom(), self.repetition()])
        return ["all", *items]

    def atom(self):
        if self.text[self.pos] == "(":
            self.pos += 1
            inside = self.alternation()
            self.pos += 1
            return inside
        if self.text[self.pos] == "[":
            return self.bracket()
        self.pos += 1
        return self.text[self.pos - 1]

    def bracket(self):
        found = re.compile(r"\[(\^?)(\]?[^]]*)\]").match(self.text, self.pos)
        self.pos = found.end()
        members = re.findall(r"\\\\|.-(?!$).|.", found.group(2))
        return ["of", found.group(1), *members]

    def repetition(self):
        found = re.compile(r"[*+?]|\{\d+(,\d*)?\}|").match(self.text, self.pos)
        self.pos = found.end()
        return found.group(0)


def written(node):
    if isinstance(node, str):
        return node
    if node[0] == "of":
        return f"[{node[1]}{''.join(node[2:])}]"
    if node[0] == "all":
        return "".join(written(atom) + repetition for atom, repetition in node[1:])
    return "(" + "|".join(written(branch) for branch in node[1:]) + ")"


def without_one(text):
    """(what is gone, the pattern without it) for every part of a pattern. A
    character a class leaves out is not among them: without it the pattern
    only refuses more."""
    parts, found = Parts(text), []
    whole = lambda: written(parts.tree)[1:-1]

    def visit(node):
        if isinstance(node, str):
            return
        if node[0] in ("any", "of"):
            first = 1 if node[0] == "any" else 2
            if len(node) > first + 1:
                for place in range(first, 0 if node[1] == "^" else len(node)):
                    gone = node.pop(place)
                    # A dash or a bracket keeps its meaning only at its place.
                    if node[0] == "any" or gone not in "-]" or place in (first, len(node)):
                        found.append((f"without {written(gone)}", whole()))
                    node.insert(place, gone)
        if node[0] == "any":
            for branch in node[1:]:
                visit(branch)
        if node[0] == "all":
            for item in node[1:]:
                visit(item[0])
                kept = item[1]
                least = re.match(r"\{(\d+)", kept)
                for other in {"?": ("", "{0}"), "*": ("{0}",), "+": ("",)}.get(kept, ()) if not least else (
                        re.sub(r"\d+", str(int(least.group(1)) + 1), kept, count=1),):
                    item[1] = other
                    found.append((f"{written(item[0])}{kept or 'once'} as {other or 'once'}", whole()))
                item[1] = kept
    visit(parts.tree)
    return found


def read(text):
    """The patterns of the file by kind, each with the number of its line."""
    found = {"access": [], "except": [], "never": []}
    for number, line in enumerate(text.splitlines()):
        kind, _, rest = line.partition(" ")
        if kind in found:
            found[kind].append((number, rest))
    return found


class TheParts(unittest.TestCase):
    def test_every_part_is_taken_away_once(self):
        for pattern, parts in (
                ("a(b|c?)", ["a(c?)", "a(b)", "a(b|c)", "a(b|c{0})"]), ("[^de]f", []), ("[a]", []),
                ("[]e-fg-]{2,}", ["[e-fg-]{2,}", "[]g-]{2,}", "[]e-f-]{2,}", "[]e-fg]{2,}", "[]e-fg-]{3,}"]),
                ("[e-fg]", ["[g]", "[e-f]"]), ("h+i*j{3}", ["hi*j{3}", "h+i{0}j{3}", "h+i*j{4}"]),
                ("(a|(b|c))", ["((b|c))", "(a)", "(a|(c))", "(a|(b))"]), ("(a?b)+", ["(ab)+", "(a{0}b)+", "(a?b)"])):
            with self.subTest(pattern=pattern):
                self.assertEqual([text for _, text in without_one(pattern)], parts)


class Table(unittest.TestCase):
    """The table against the patterns as rules.py reads them, and against the
    same file with one part gone."""

    @classmethod
    def setUpClass(cls):
        cls.rules = hookrules.load()
        cls.path = hookrules.RULES.with_name("muster.txt")
        cls.kinds = read(cls.path.read_text(encoding="utf-8"))
        cls.lines = pattern_cases.lines()

    def loose(self, text):
        return re.compile(text, re.I | re.A)

    def test_every_line_and_every_path_goes_the_way_the_table_says(self):
        rules = self.rules
        for refused, path, line in self.lines:
            with self.subTest(path=path, line=line):
                excepted = any(path in paths and pattern.fullmatch(line) for paths, pattern in rules.EXCEPTIONS)
                self.assertEqual(refused, not excepted and any(pattern.search(line) for pattern in rules.ACCESS))
        self.assertEqual(rules.never_committed([*pattern_cases.NEVER, *pattern_cases.KEPT]), pattern_cases.NEVER)

    def test_the_table_tears_on_every_part_of_an_access_pattern_or_a_path_that_goes(self):
        plain = [line for refused, path, line in self.lines if refused and path is None]
        clean = [line for refused, path, line in self.lines if not refused and path is None]
        for kind, refused, kept in (("access", plain, clean), ("never", pattern_cases.NEVER, pattern_cases.KEPT)):
            patterns = [self.loose(rest) for _, rest in self.kinds[kind]]
            for place, (number, rest) in enumerate(self.kinds[kind]):
                others = patterns[:place] + patterns[place + 1:]
                alone = [case for case in refused if not any(p.search(case) for p in others)]
                with self.subTest(line=number + 1, gone="the whole line"):
                    self.assertTrue(alone)
                self.assertEqual(written(Parts(rest).tree)[1:-1], rest)
                self.assertTrue(all(patterns[place].search(case) for case in alone), "the lever: whole, it refuses them")
                for gone, text in without_one(rest):
                    changed = self.loose(text)
                    with self.subTest(line=number + 1, gone=gone):
                        self.assertFalse(all(changed.search(c) for c in alone) and not any(changed.search(c) for c in kept), text)

    def test_the_table_tears_on_every_part_of_an_exception_that_goes(self):
        access = self.rules.ACCESS
        for place, (number, rest) in enumerate(self.kinds["except"]):
            names, _, pattern = rest.partition(" ")
            paths = names.split(",")
            others = [e for i, e in enumerate(self.rules.EXCEPTIONS) if i != place]

            def tears(paths, pattern):
                compiled = re.compile(pattern)
                return any(refused != (not (path in paths and compiled.fullmatch(line) or any(path in p and q.fullmatch(line) for p, q in others))
                                       and any(p.search(line) for p in access)) for refused, path, line in self.lines)
            self.assertFalse(tears(paths, pattern))
            for path in paths:
                with self.subTest(line=number + 1, gone=path):
                    self.assertTrue(tears([p for p in paths if p != path], pattern))
            for gone, text in without_one(pattern):
                with self.subTest(line=number + 1, gone=gone):
                    self.assertTrue(tears(paths, text), text)

    def test_the_grep_of_the_server_reads_the_patterns_alike(self):
        greps = [["grep"]] + ([["busybox", "grep"]] if shutil.which("busybox") else [])
        for kind, cases in (("access", [(refused, line) for refused, path, line in self.lines if path is None]),
                            ("never", [(True, p) for p in pattern_cases.NEVER] + [(False, p) for p in pattern_cases.KEPT])):
            with tempfile.NamedTemporaryFile("w", encoding="utf-8") as patterns:
                patterns.write("".join(rest + "\n" for _, rest in self.kinds[kind]))
                patterns.flush()
                for grep in greps:
                    done = subprocess.run([*grep, "-niE", "-f", patterns.name], input="".join(line + "\n" for _, line in cases),
                                          capture_output=True, text=True, env={**os.environ, "LC_ALL": "C"})
                    hit = {int(line.split(":", 1)[0]) for line in done.stdout.splitlines()}
                    with self.subTest(grep=grep, kind=kind):
                        self.assertEqual([line for n, (refused, line) in enumerate(cases, 1) if (n in hit) != refused], [], done.stderr)


if __name__ == "__main__":
    unittest.main()

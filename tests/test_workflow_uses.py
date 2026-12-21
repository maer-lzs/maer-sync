# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""That the CI run pulls in no foreign building block unnoticed.

A `uses:` line in a workflow runs code from somewhere else, usually at a
tag that can move. That is a dependency like a crate. The fence reads every
workflow and refuses each `uses:` that has no entry below, with its reason
at the entry, in the block form and in the one-line flow forms of YAML,
compact ones included. What it cannot read (an explicit key, a tag, an
escape in a quoted key, a value as block scalar or over several flow lines)
it refuses with file, line and form instead of guessing. Every search
runs over the structure of a line only: comments, quoted text that is not
a key, and plain text values (also over several lines) are removed first,
so shell text in a run command is never read as YAML. The value of a
uses key itself is never removed.

Measured against PyYAML (YAML 1.1) outside the repository; the Go parser of
the runner (YAML 1.2) was not measured.
"""

import pathlib
import re
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
#: Forgejo runs .forgejo/workflows, the public mirror runs .github/workflows.
WORKFLOW_DIRS = (".forgejo/workflows", ".github/workflows")

#: Allowed building blocks, each with its reason. Empty on purpose: the run
#: fetches its commit with git itself.
ALLOWED = {}

# A key `uses` where YAML can start a key: at the start of a line (after
# indentation and list dashes), or after the opening brace, bracket or a
# comma of a flow collection. The key may be quoted and may have spaces
# before the colon. Inside plain text, such as a one-line run command, the
# word follows other words and is not a key. After a quoted key the value
# may follow the colon directly ({"uses":"a/b"}); after a plain key YAML
# needs a space, since uses:a/b is one plain scalar.
KEY = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)(?:(["'])uses\1\s*:\s*|uses\s*:(?:\s+|$))['"]?([^'"\s#,}\]]*)""")
# A line that opens a block scalar (`run: |`, `script: >-`): the lines below
# it with deeper indentation are text, not keys.
BLOCK = re.compile(r""":\s*[|>][-+0-9]*\s*(?:#.*)?$""")


def _value_below(lines, i):
    for line in lines[i + 1:]:
        text = line.split(" #", 1)[0].strip()
        if text and not text.startswith("#"):
            return text.strip("'\"")
    return ""


def _yaml_lines(text):
    """The lines that carry YAML structure, with their index: block scalar
    text and comment lines are left out."""
    lines, block = text.splitlines(), None
    for i, line in enumerate(lines):
        indent = len(line) - len(line.lstrip(" "))
        if block is not None:
            if not line.strip() or indent > block:
                continue
            block = None
        if line.lstrip().startswith("#"):
            continue
        yield lines, i, line
        if BLOCK.search(line):
            block = indent


QUOTED = re.compile(r""""(?:[^"\\]|\\.)*"|'(?:[^']|'')*'""")
# A quoted scalar is kept when it is a key or the value of a uses key.
AFTER_USES = re.compile(r"""(?:^|[\s{\[,])["']?uses["']?\s*:\s*$""")
# Indentation and list dashes, then an optional key, then the value.
ENTRY = re.compile(r"""^(\s*(?:-\s+)*)((?:"(?:[^"\\]|\\.)*"|'(?:[^']|'')*'|[^\s'"\[\]{},#!&*][^:#\[\]{},]*?)\s*:(?=\s|$)\s*)?(.*)$""")


def _starts_plain(value):
    """Whether YAML reads this value as plain text: it does not start with
    an indicator, and -, ? or : start it only when no space follows."""
    if not value or value[0] in "[]{},#&*!|>'\"%@`":
        return False
    return not (value[0] in "-?:" and (len(value) == 1 or value[1] == " "))


def _structure(line):
    """The line without its comment, with quoted text replaced by '' unless
    it is a key or the value of uses."""
    out, pos = [], 0
    for m in QUOTED.finditer(line):
        before = line[pos:m.start()]
        c = re.search(r"(?:^|\s)#", before)
        if c:
            out.append(before[:c.start()])
            return "".join(out).rstrip()
        out.append(before)
        keep = re.match(r"\s*:", line[m.end():]) or AFTER_USES.search("".join(out))
        out.append(m.group(0) if keep else "''")
        pos = m.end()
    rest = line[pos:]
    c = re.search(r"(?:^|\s)#", rest)
    out.append(rest[:c.start()] if c else rest)
    return "".join(out).rstrip()


def _structures(text):
    """Each line that carries YAML, as (lines, index, structure): plain text
    values of a key or list item in block context are emptied, and so are
    the further lines of such a value. The value of uses is never emptied."""
    depth, plain_from = 0, None
    for lines, i, line in _yaml_lines(text):
        s = _structure(line)
        indent = len(line) - len(line.lstrip(" "))
        if plain_from is not None and depth == 0 and indent > plain_from:
            yield lines, i, ""
            continue
        plain_from = None
        if depth == 0:
            m = ENTRY.match(s)
            key = (m.group(2) or "").strip().rstrip(":").strip().strip("'\"")
            if m and key != "uses" and _starts_plain(m.group(3)):
                s = m.group(1) + (m.group(2) or "")
                plain_from = len(m.group(1))
        depth = max(0, depth + s.count("{") + s.count("[") - s.count("}") - s.count("]"))
        yield lines, i, s


def uses_in(text):
    found = []
    for lines, i, s in _structures(text):
        for m in KEY.finditer(s):
            found.append(m.group(2) or _value_below(lines, i))
    return found


# An anchor (&name), an alias (*name) or a merge key (<<:) where YAML can
# place one: after the start of a line, a space, a list dash, a colon, or
# the brace, bracket or comma of a flow collection. Quoted text and
# comments are removed first, so a shell glob or an ampersand in a quoted
# or block run command is not one.
REFERENCE = re.compile(r"""(?:^|(?<=[\s\[{,:-]))(?:[&*][A-Za-z0-9_.-]+|<<\s*:)""")


def references_in(text):
    found = []
    for _, _, s in _structures(text):
        found += [m.group(0).replace(" ", "") for m in REFERENCE.finditer(QUOTED.sub("''", s))]
    return found


def workflows_under(root):
    files = []
    for d in WORKFLOW_DIRS:
        files += sorted((root / d).glob("*.yml")) + sorted((root / d).glob("*.yaml"))
    return files


# Where YAML can start a node: the start of a line after indentation and
# list dashes, after the colon of a key, or after the brace, bracket or
# comma of a flow collection.
NODE = r"""(?:^\s*(?:-\s+)*|:\s+|[{\[,]\s*)"""
EXPLICIT = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)\?(?:\s|$)""")
TAG = re.compile(NODE + "!")
QUOTED_KEY = re.compile(r""""((?:[^"\\]|\\.)*)"\s*:|'((?:[^']|'')*)'\s*:""")
UNQUOTED_KEY = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)(["']?)uses\1\s*:\s*(.?)""")


def unreadable_in(text):
    """The places this fence cannot read, as (line, form)."""
    found, depth = [], 0
    for _, i, s in _structures(text):
        for m in QUOTED_KEY.finditer(s):
            if (m.group(1) is not None and "\\" in m.group(1)) or (m.group(2) is not None and "''" in m.group(2)):
                found.append((i + 1, "escape in a quoted key"))
        plain = QUOTED.sub("''", s)
        if EXPLICIT.search(plain):
            found.append((i + 1, "explicit key"))
        if TAG.search(plain):
            found.append((i + 1, "tag"))
        for m in UNQUOTED_KEY.finditer(s):
            if m.group(2) in ("|", ">"):
                found.append((i + 1, "block scalar as the value of uses"))
            elif not m.group(2) and (depth > 0 or plain[:m.start(2)].count("{") + plain[:m.start(2)].count("[")
                                     > plain[:m.start(2)].count("}") + plain[:m.start(2)].count("]")):
                found.append((i + 1, "flow value over several lines"))
        depth += plain.count("{") + plain.count("[") - plain.count("}") - plain.count("]")
    return found


def findings_under(root):
    """Everything the fence refuses under root, as "path:line: what"."""
    found = []
    for p in workflows_under(root):
        name, text = p.relative_to(root).as_posix(), p.read_text(encoding="utf-8")
        found += [f"{name}:{line}: {form}" for line, form in unreadable_in(text)]
        found += [f"{name}: {ref}" for ref in references_in(text)]
        found += [f"{name}: {block} without an entry in ALLOWED" for block in uses_in(text) if block not in ALLOWED]
    return found


def _workflows():
    return workflows_under(ROOT)


class NoForeignBuildingBlock(unittest.TestCase):

    def test_something_was_read_at_all(self):
        # A fence over no file passes while measuring nothing.
        self.assertGreater(len(_workflows()), 0,
                           "no workflow found under " + " or ".join(WORKFLOW_DIRS) + ", so this measured nothing")

    def test_the_fence_tears_on_a_uses_line(self):
        # The tear probe: the matcher has to see the forms a workflow writes.
        probe = "steps:\n  - uses: actions/checkout@v4\n    with:\n  - name: x\n    uses: 'other/step@main'\n"
        self.assertEqual(["actions/checkout@v4", "other/step@main"], uses_in(probe))
        self.assertEqual([], uses_in("steps:\n  - name: x\n    run: echo uses: nothing\n"))
        # The one-line flow forms of YAML carry the same building block.
        self.assertEqual(["a/b@v1"], uses_in("steps:\n  - { uses: a/b@v1, with: { x: 1 } }\n"))
        self.assertEqual(["c/d@v2", "e/f@v3"], uses_in("steps: [{ name: y, uses: c/d@v2 }, {uses: 'e/f@v3'}]\n"))

    def test_the_fence_reads_the_other_key_forms(self):
        # Value on the next line, a space before the colon, a quoted key.
        self.assertEqual(["a/b@v1"], uses_in("steps:\n  - uses:\n      a/b@v1\n"))
        self.assertEqual(["a/b@v1"], uses_in("steps:\n  - uses : a/b@v1\n"))
        self.assertEqual(["a/b@v1", "c/d@v2"], uses_in("steps:\n  - \"uses\": a/b@v1\n  - 'uses': c/d@v2\n"))

    def test_a_run_block_is_not_read_but_what_follows_it_is(self):
        probe = ("steps:\n  - run: |\n      echo \"uses: x/y@v1\"\n      uses: z/z@v9\n"
                 "  - uses: k/l@v1\n")
        self.assertEqual(["k/l@v1"], uses_in(probe))

    def test_both_workflow_directories_are_read(self):
        # The public mirror runs .github/workflows, so a block there counts.
        with tempfile.TemporaryDirectory() as d:
            root = pathlib.Path(d)
            (root / ".github" / "workflows").mkdir(parents=True)
            (root / ".github" / "workflows" / "a.yml").write_text("steps:\n  - uses: m/n@v1\n", encoding="utf-8")
            found = workflows_under(root)
            self.assertEqual([".github/workflows/a.yml"], [p.relative_to(root).as_posix() for p in found])
            self.assertEqual(["m/n@v1"], uses_in(found[0].read_text(encoding="utf-8")))

    def test_anchors_aliases_and_merge_keys_are_seen(self):
        # The fence reads keys, not YAML: a building block reached through
        # an anchor, an alias or a merge key would pass it unseen.
        self.assertEqual(["&step"], references_in("steps:\n  - &step\n    uses: a/b@v1\n"))
        self.assertEqual(["*step"], references_in("steps:\n  - *step\n"))
        self.assertEqual(["<<:"], references_in("steps:\n  - <<: *base\n".replace(" *base", "")))
        self.assertEqual(["&b", "*b"], references_in("x: { a: &b 1, c: *b }\n"))

    def test_shell_text_is_no_anchor(self):
        probe = ("steps:\n  - run: |\n      a && b &\n      ls *.txt\n"
                 "  - run: rm -rf \"$W\"/* && echo done\n")
        self.assertEqual([], references_in(probe))

    def test_no_workflow_uses_anchors_aliases_or_merge_keys(self):
        seen = []
        for p in _workflows():
            for ref in references_in(p.read_text(encoding="utf-8")):
                seen.append(f"{p.relative_to(ROOT).as_posix()}: {ref}")
        self.assertEqual([], seen, "anchors, aliases or merge keys, which this fence cannot follow: " + "; ".join(seen))

    def test_every_uses_line_has_an_entry(self):
        ohne = []
        for p in _workflows():
            for block in uses_in(p.read_text(encoding="utf-8")):
                if block not in ALLOWED:
                    ohne.append(f"{p.relative_to(ROOT).as_posix()}: {block}")
        self.assertEqual([], ohne, "uses: without an entry in ALLOWED: " + "; ".join(ohne))


class EveryYamlForm(unittest.TestCase):
    """The forms YAML offers for a key: the compact ones are read, the ones
    this fence cannot read are refused with their place."""

    def test_a_compact_flow_key_is_read(self):
        self.assertEqual(["a/b@v1"], uses_in('steps:\n  - {"uses":"a/b@v1"}\n'))
        self.assertEqual(["a/b@v1"], uses_in("steps:\n  - {'uses':'a/b@v1'}\n"))
        self.assertEqual(["a/b@v1"], uses_in('steps:\n  - {"uses":a/b@v1}\n'))
        self.assertEqual(["a/b@v1"], uses_in('steps:\n  - {name: x,"uses":"a/b@v1"}\n'))

    def test_every_key_on_a_line_is_read(self):
        self.assertEqual(["a/b@v1", "c/d@v2"], uses_in('steps: [{uses: a/b@v1}, {"uses":"c/d@v2"}]\n'))

    def test_an_explicit_key_is_refused(self):
        self.assertEqual([(2, "explicit key")], unreadable_in("steps:\n  - ? uses\n    : a/b@v1\n"))
        self.assertEqual([(2, "explicit key")], unreadable_in("steps:\n  - { ? uses : a/b@v1 }\n"))

    def test_a_tag_is_refused(self):
        self.assertEqual([(2, "tag")], unreadable_in("steps:\n  - !!str uses: a/b@v1\n"))
        self.assertEqual([(2, "tag")], unreadable_in("steps:\n  - !!map {uses: a/b@v1}\n"))

    def test_an_escape_in_a_quoted_key_is_refused(self):
        self.assertEqual([(2, "escape in a quoted key")], unreadable_in('steps:\n  - "u\\x73es": a/b@v1\n'))
        self.assertEqual([(2, "escape in a quoted key")], unreadable_in('steps:\n  - "\\u0075ses": a/b@v1\n'))
        self.assertEqual([(2, "escape in a quoted key")], unreadable_in("steps:\n  - 'us''es': a/b@v1\n"))

    def test_a_value_of_uses_this_fence_cannot_read_is_refused(self):
        self.assertEqual([(2, "block scalar as the value of uses")], unreadable_in("steps:\n  - uses: >-\n      a/b@v1\n"))
        self.assertEqual([(2, "block scalar as the value of uses")], unreadable_in("steps:\n  - uses: |-\n      a/b@v1\n"))
        self.assertEqual([(2, "flow value over several lines")], unreadable_in("steps:\n  - { uses:\n      a/b@v1 }\n"))

    def test_both_directories_refuse_the_same_forms(self):
        forms = ['{"uses":"a/b@v1"}', "? uses\n    : a/b@v1", "!!str uses: a/b@v1", '"u\\x73es": a/b@v1', "uses: >-\n      a/b@v1"]
        for d in WORKFLOW_DIRS:
            for form in forms:
                with self.subTest(directory=d, form=form), tempfile.TemporaryDirectory() as t:
                    root = pathlib.Path(t)
                    (root / d).mkdir(parents=True)
                    (root / d / "a.yml").write_text("steps:\n  - " + form + "\n", encoding="utf-8")
                    self.assertTrue(findings_under(root), "not refused under " + d)

    def test_a_refusal_names_file_line_and_form(self):
        with tempfile.TemporaryDirectory() as t:
            root = pathlib.Path(t)
            (root / ".forgejo" / "workflows").mkdir(parents=True)
            (root / ".forgejo" / "workflows" / "a.yml").write_text("on: push\nsteps:\n  - !!str uses: a/b@v1\n", encoding="utf-8")
            self.assertIn(".forgejo/workflows/a.yml:3: tag", findings_under(root))

    def test_the_fence_tears_on_a_copy_of_a_real_workflow(self):
        # Each refused form, appended as a step to the repository's own
        # workflow in a throwaway copy, has to turn the fence red.
        real = _workflows()[0]
        base = real.read_text(encoding="utf-8").rstrip("\n") + "\n"
        for step in ['      - {"uses":"a/b@v1"}', "      - ? uses\n        : a/b@v1", "      - !!str uses: a/b@v1",
                     '      - "u\\x73es": a/b@v1', "      - uses: >-\n          a/b@v1"]:
            with self.subTest(step=step), tempfile.TemporaryDirectory() as t:
                root = pathlib.Path(t)
                (root / ".forgejo" / "workflows").mkdir(parents=True)
                (root / ".forgejo" / "workflows" / real.name).write_text(base + step + "\n", encoding="utf-8")
                self.assertTrue(findings_under(root), "the copy with this step passed")

    def test_shell_text_is_not_refused(self):
        probe = ("steps:\n  - run: test ! -f x\n  - run: test -n \"$a\" || echo a?b\n  - run: printf '\\n'\n"
                 "  - run: |\n      test ! -f x && echo a?b\n      printf '\\n' \"\\t\"\n")
        self.assertEqual([], unreadable_in(probe))
        self.assertEqual([], uses_in(probe))

    def test_text_that_only_looks_like_a_key_is_not_read(self):
        # {uses:a/b@v1} is one plain scalar to YAML, not a key.
        self.assertEqual([], uses_in("steps:\n  - {uses:a/b@v1}\n"))
        self.assertEqual([], uses_in('steps:\n  - {run: "x uses:y"}\n  - run: echo "uses":z\n'))

    def test_the_forms_read_today_stay_readable(self):
        probe = ("steps:\n  - uses: a/b@v1\n  - { uses: c/d@v2 }\n  - uses:\n      e/f@v3\n"
                 "  - uses : g/h@v4\n  - \"uses\": i/j@v5\n  - uses: # c\n      k/l@v6\n")
        self.assertEqual(["a/b@v1", "c/d@v2", "e/f@v3", "g/h@v4", "i/j@v5", "k/l@v6"], uses_in(probe))
        self.assertEqual([], unreadable_in(probe))

    def test_no_workflow_uses_a_form_this_fence_cannot_read(self):
        self.assertEqual([], findings_under(ROOT), "workflow forms or building blocks this fence refuses")


class ValuesAreText(unittest.TestCase):
    """The value of a key or list item that is plain or quoted text is text:
    no search treats a bracket, comma or quote in it as YAML structure."""

    def test_shell_text_in_a_plain_value_is_not_refused(self):
        for probe in ("steps:\n  - run: echo ok && [ ! -f x ]\n",
                      'steps:\n  - run: echo "a, uses:>b"\n',
                      "steps:\n  - run: echo a, !b\n",
                      "steps:\n  - run: ls [ ? ]\n",
                      "args:\n  - a && [ ! -f x ]\n",
                      "steps:\n  - run: echo don't [ ! -f x ]\n"):
            with self.subTest(probe=probe):
                self.assertEqual([], unreadable_in(probe))

    def test_quoted_text_is_not_structure(self):
        self.assertEqual([], unreadable_in("steps:\n  - name: 'a {uses: |b'\n"))
        self.assertEqual([], uses_in('steps:\n  - run: "echo {uses: a/b@v1}"\n'))
        self.assertEqual([], uses_in("steps:\n  - name: 'x, uses: c/d'\n"))

    def test_a_plain_value_over_several_lines_is_text(self):
        self.assertEqual([], unreadable_in("steps:\n  - run: test -d y &&\n      [ ! -f x ]\n"))
        self.assertEqual([], references_in("steps:\n  - run: echo a &&\n      ls *.txt\n"))

    def test_a_comment_is_not_structure(self):
        probe = "steps:\n  - uses: a/b@v1  # not [ ! a tag ], no ? key, no &anchor\n"
        self.assertEqual([], unreadable_in(probe))
        self.assertEqual([], references_in(probe))
        self.assertEqual(["a/b@v1"], uses_in(probe))

    def test_the_value_of_uses_itself_is_never_emptied(self):
        self.assertEqual(["a/b@v1", "c/d@v2"], uses_in("steps:\n  - uses: a/b@v1\n  - name: x\n    uses: c/d@v2\n"))
        self.assertEqual(["e/f@v3"], uses_in("steps:\n  - uses: e/f@v3\n      # a comment below\n"))

    def test_structure_in_a_value_is_still_refused(self):
        # A value that starts a flow collection or carries a tag is YAML, not text.
        self.assertEqual([(2, "tag")], unreadable_in("steps:\n  - run: [ ! -f x ]\n"))
        self.assertEqual([(2, "tag")], unreadable_in("steps:\n  - uses: !!str a/b@v1\n"))
        self.assertEqual([(1, "tag")], unreadable_in("steps: [{name: x, uses: !!str a/b@v1}]\n"))
        self.assertEqual([(2, "explicit key")], unreadable_in("steps:\n  - { ? uses : a/b@v1 }\n"))
        self.assertEqual(["a/b@v1"], uses_in("steps:\n  - run: {uses: a/b@v1}\n"))


if __name__ == "__main__":
    unittest.main()

# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""That the CI run pulls in no foreign building block unnoticed.

A `uses:` line in a workflow runs code from somewhere else, usually at a
tag that can move. That is a dependency like a crate. The fence reads every
workflow and refuses each `uses:` that has no entry below, with its reason
at the entry, in the block form and in the one-line flow forms of YAML.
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
# word follows other words and is not a key.
KEY = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)(["']?)uses\1\s*:(?:\s+|$)['"]?([^'"\s#,}\]]*)""")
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


def uses_in(text):
    found = []
    for lines, i, line in _yaml_lines(text):
        for m in KEY.finditer(line):
            found.append(m.group(2) or _value_below(lines, i))
    return found


# An anchor (&name), an alias (*name) or a merge key (<<:) where YAML can
# place one: after the start of a line, a space, a list dash, a colon, or
# the brace, bracket or comma of a flow collection. Quoted text and
# comments are removed first, so a shell glob or an ampersand in a quoted
# or block run command is not one.
REFERENCE = re.compile(r"""(?:^|(?<=[\s\[{,:-]))(?:[&*][A-Za-z0-9_.-]+|<<\s*:)""")
QUOTED = re.compile(r""""(?:[^"\\]|\\.)*"|'(?:[^']|'')*'""")


def references_in(text):
    found = []
    for _, _, line in _yaml_lines(text):
        plain = QUOTED.sub("''", line).split(" #", 1)[0]
        found += [m.group(0).replace(" ", "") for m in REFERENCE.finditer(plain)]
    return found


def workflows_under(root):
    files = []
    for d in WORKFLOW_DIRS:
        files += sorted((root / d).glob("*.yml")) + sorted((root / d).glob("*.yaml"))
    return files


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


if __name__ == "__main__":
    unittest.main()

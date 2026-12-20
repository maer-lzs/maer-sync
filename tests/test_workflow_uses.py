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
WORKFLOWS = ROOT / ".forgejo" / "workflows"

#: Allowed building blocks, each with its reason. Empty on purpose: the run
#: fetches its commit with git itself.
ALLOWED = {}

# A key `uses:` at the start of a line, after a list dash, or after the
# opening brace or a comma of a flow mapping. Text inside a run command
# never matches: there the word follows other words.
USES = re.compile(r"""(?:^|[{,]|^\s*-)\s*uses:\s*['"]?([^'"\s#,}\]]+)""")


def uses_in(text):
    return [m.group(1) for line in text.splitlines() for m in USES.finditer(line)]


def _workflows():
    return sorted(WORKFLOWS.glob("*.yml")) + sorted(WORKFLOWS.glob("*.yaml"))


class NoForeignBuildingBlock(unittest.TestCase):

    def test_something_was_read_at_all(self):
        # A fence over no file passes while measuring nothing.
        self.assertGreater(len(_workflows()), 0,
                           "no workflow found under .forgejo/workflows, so this measured nothing")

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

    def test_every_uses_line_has_an_entry(self):
        ohne = []
        for p in _workflows():
            for block in uses_in(p.read_text(encoding="utf-8")):
                if block not in ALLOWED:
                    ohne.append(f"{p.relative_to(ROOT).as_posix()}: {block}")
        self.assertEqual([], ohne, "uses: without an entry in ALLOWED: " + "; ".join(ohne))


if __name__ == "__main__":
    unittest.main()

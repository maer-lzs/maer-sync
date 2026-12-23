# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The fetch container is hardened as the service is.

Both containers of `compose.yaml` run code of this repository against
answers from outside; the fetch program reads answers of public sources.
The keys that keep a process from gaining privileges and from forking
without end stand at the service and stand at the fetch program too.
"""
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
KEYS = ("no-new-privileges:true", "pids_limit:")


def service_block(name, text=None):
    """The lines of one service, comments left out."""
    if text is None:
        text = (ROOT / "compose.yaml").read_text(encoding="utf-8")
    lines = text.splitlines()
    start = lines.index(f"  {name}:")
    block = []
    for line in lines[start + 1:]:
        if line and not line.startswith("   ") and not line.lstrip().startswith("#"):
            break
        if not line.lstrip().startswith("#"):
            block.append(line)
    return "\n".join(block)


class ComposeTests(unittest.TestCase):
    def test_the_service_carries_the_keys(self):
        # First: without it the case below could pass on a reader that
        # finds nothing anywhere.
        block = service_block("maer-sync")
        for k in ("no-new-privileges:true", "pids_limit:"):
            self.assertIn(k, KEYS)
            self.assertIn(k, block)

    def test_the_fetch_container_is_hardened_as_the_service(self):
        block = service_block("maer-sync-abruf")
        self.assertIn("mem_limit:", block)
        missing = [k for k in KEYS if k not in block]
        self.assertEqual(missing, [])

    def test_a_key_counts_only_in_its_own_service_and_outside_comments(self):
        text = ("services:\n  one:\n    # pids_limit: 5\n    image: x\n"
                "# a comment at the margin ends no service\n    mem_limit: 5\n"
                "  two:\n    pids_limit: 5\n")
        self.assertIn("mem_limit:", service_block("one", text))
        self.assertNotIn("pids_limit:", service_block("one", text))
        self.assertIn("pids_limit:", service_block("two", text))


if __name__ == "__main__":
    unittest.main()

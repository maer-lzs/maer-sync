# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The fence on known advisories against the crates in Cargo.lock.

The advisories live in werkzeug/haken/advisories.txt with their id, the
date of the lookup and the source. Every crate in Cargo.lock that has an
entry must be at or above the first fixed version, and every entry must
still name a crate in Cargo.lock, so an entry cannot outlive its subject.
"""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
ADVISORIES = ROOT / "werkzeug" / "haken" / "advisories.txt"
LOCK = ROOT / "Cargo.lock"
FIELDS = 6


def version(text):
    """A version as a tuple of numbers; a pre-release part is cut off."""
    return tuple(int(part) for part in text.split("-", 1)[0].split("."))


def advisories():
    entries = []
    for line in ADVISORIES.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = [field.strip() for field in line.split(" | ")]
        entries.append(fields)
    return entries


def locked():
    text = LOCK.read_text(encoding="utf-8")
    pairs = re.findall(r'^name = "([^"]+)"\nversion = "([^"]+)"', text, re.M)
    found = {}
    for name, number in pairs:
        found.setdefault(name, []).append(number)
    return found


class AdvisoryTests(unittest.TestCase):
    def test_the_lists_can_be_read(self):
        self.assertTrue(ADVISORIES.is_file(), "werkzeug/haken/advisories.txt is missing")
        self.assertTrue(LOCK.is_file(), "Cargo.lock is missing")
        self.assertGreater(len(locked()), 0, "no crate was read from Cargo.lock")
        self.assertGreater(len(advisories()), 0, "the list of advisories is empty")

    def test_every_entry_is_complete(self):
        broken = []
        for fields in advisories():
            if len(fields) != FIELDS or not all(fields):
                broken.append(" | ".join(fields))
                continue
            crate, fixed, ident, date, source, reason = fields
            if not re.fullmatch(r"RUSTSEC-\d{4}-\d{4}", ident) \
                    or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", date) \
                    or not source.startswith("https://"):
                broken.append(" | ".join(fields))
        self.assertEqual(broken, [], "entries without id, date of lookup or source")

    def test_no_locked_version_is_below_its_fix(self):
        lock = locked()
        below = []
        for crate, fixed, ident, *_ in advisories():
            for number in lock.get(crate, []):
                if version(number) < version(fixed):
                    below.append(f"{crate} {number} < {fixed} ({ident})")
        self.assertEqual(below, [], "crates in Cargo.lock below a fixed version")

    def test_every_entry_names_a_locked_crate(self):
        lock = locked()
        gone = [f"{crate} ({ident})" for crate, _, ident, *_ in advisories() if crate not in lock]
        self.assertEqual(gone, [], "advisories for crates that are not in Cargo.lock")


if __name__ == "__main__":
    unittest.main()

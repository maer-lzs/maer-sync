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
# Every lock file in this tree: the fetch program has one of its own, which can
# fall behind alone. The folder ziel/ holds build output and is left out.
LOCKS = sorted(p for p in ROOT.rglob("Cargo.lock") if "ziel" not in p.relative_to(ROOT).parts)
FIELDS = 6


def version(text):
    """A version that can be compared; a pre-release is below its release."""
    core, _, pre = text.split("+", 1)[0].partition("-")
    return tuple(int(part) for part in core.split(".")), pre == ""


def advisories():
    entries = []
    for line in ADVISORIES.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = [field.strip() for field in line.split(" | ")]
        entries.append(fields)
    return entries


def locked(lock):
    text = lock.read_text(encoding="utf-8")
    pairs = re.findall(r'^name = "([^"]+)"\nversion = "([^"]+)"', text, re.M)
    found = {}
    for name, number in pairs:
        found.setdefault(name, []).append(number)
    return found


def below_the_fix(locks, entries):
    """[file: crate version < fixed (id)] over all lock files; `locks` maps a name to its crates."""
    return [f"{name}: {crate} {number} < {fixed} ({ident})"
            for name, crates in sorted(locks.items())
            for crate, fixed, ident, *_ in entries
            for number in crates.get(crate, []) if version(number) < version(fixed)]


def all_locked():
    return {str(lock.relative_to(ROOT)): locked(lock) for lock in LOCKS}


class AdvisoryTests(unittest.TestCase):
    def test_the_lists_can_be_read(self):
        self.assertTrue(ADVISORIES.is_file(), "werkzeug/haken/advisories.txt is missing")
        self.assertEqual(sorted(all_locked()), ["Cargo.lock", "abruf/Cargo.lock"], "other lock files than expected")
        for name, crates in all_locked().items():
            self.assertGreater(len(crates), 0, f"no crate was read from {name}")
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
        self.assertEqual(below_the_fix(all_locked(), advisories()), [], "crates below a fixed version")

    def test_one_file_that_falls_behind_is_named(self):
        entries = [["left", "1.2.3", "RUSTSEC-2026-0001"]]
        locks = {"Cargo.lock": {"left": ["1.2.3"]}, "abruf/Cargo.lock": {"left": ["1.2.2"]}}
        self.assertEqual(below_the_fix(locks, entries), ["abruf/Cargo.lock: left 1.2.2 < 1.2.3 (RUSTSEC-2026-0001)"])

    def test_a_pre_release_of_the_fix_counts_as_below(self):
        entries = [["left", "1.2.3", "RUSTSEC-2026-0001"]]
        for number, hit in (("1.2.3-rc.1", True), ("1.2.3", False), ("1.2.3+build", False), ("1.2.4-rc.1", False), ("1.10.0", False)):
            with self.subTest(number=number):
                self.assertEqual(bool(below_the_fix({"Cargo.lock": {"left": [number]}}, entries)), hit)

    def test_every_entry_names_a_locked_crate(self):
        names = {crate for crates in all_locked().values() for crate in crates}
        gone = [f"{crate} ({ident})" for crate, _, ident, *_ in advisories() if crate not in names]
        self.assertEqual(gone, [], "advisories for crates that are in no lock file")


if __name__ == "__main__":
    unittest.main()

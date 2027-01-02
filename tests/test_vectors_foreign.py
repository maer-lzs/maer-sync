# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""No vector carries the favourite list of an archive.org account.

The answers under `vektoren/katalog/` are real answers of archive.org, cut
to one title. The `collection` field of such an answer can name favourite
lists of single accounts (`fav-` and the name of the account): names of people
that no reader needs and no expectation reads. The vectors keep the
collections of the source only.
"""
import pathlib
import tempfile
import unittest

from tests import gitquery

ROOT = pathlib.Path(__file__).resolve().parent.parent


def favourite_lists(root):
    """(files read, files that name a favourite list or cannot be read)"""
    names = sorted(p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file())
    closed = gitquery.unreadable(root, names)
    unread = {line.split(": cannot be read")[0] for line in closed}
    return names, closed + [n for n in names if n not in unread
                            and '"fav-' in (root / n).read_text(encoding="utf-8")]


class VectorTests(unittest.TestCase):
    def test_no_vector_carries_a_favourite_list(self):
        read, found = favourite_lists(ROOT / "vektoren")
        # A fence that reads nothing says nothing.
        self.assertGreater(len(read), 100, f"only {len(read)} vector files were read")
        # The files only, never the names they carry.
        self.assertEqual(found, [], f"{len(found)} vector files name a favourite list")

    def test_a_favourite_list_is_found_at_any_depth(self):
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            (root / "katalog" / "otr").mkdir(parents=True)
            (root / "katalog" / "otr" / "a.json").write_text('{"collection": ["x", "fav-somebody"]}', encoding="utf-8")
            (root / "katalog" / "otr" / "b.json").write_text('{"collection": ["favourites"]}', encoding="utf-8")
            (root / "c.json").write_bytes('{"collection": ["fav-somebody"]}'.encode("utf-16"))
            read, found = favourite_lists(root)
        self.assertEqual(len(read), 3)
        self.assertEqual([line.split(":")[0] for line in found], ["c.json", "katalog/otr/a.json"])


if __name__ == "__main__":
    unittest.main()

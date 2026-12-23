# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""That the documentation stands in English and German, page for page.

The README and every page in docs/ (the folder itself, not below it) exist twice, `name.md` and
`name.de.md`, with the same outline: the same headings at the same levels in
the same order. A section added to one language and not to the other is the
fault this fence is for; it would not show anywhere else, because each page
reads well on its own.

The house rule for published prose rides along: no dash as punctuation in
these pages, neither the long nor the short one.
"""
import pathlib
import re
import shutil
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent

DASHES = ("—", "–")


def _outline(path):
    """The heading levels and nothing else, outside fenced code. A heading
    starts at the margin, so an indented line is none."""
    levels, fenced = [], False
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("```"):
            fenced = not fenced
        m = re.match(r"(#{1,6}) \S", line)
        if m and not fenced:
            levels.append(len(m.group(1)))
    return levels


def _pages(root):
    """The English pages, and the German ones, by what their names say."""
    pages = [root / "README.md", root / "README.de.md", *sorted((root / "docs").glob("*.md"))]
    german = [p for p in pages if p.name.endswith(".de.md")]
    return [p for p in pages if p not in german], german


def faults(root):
    """Everything that parts the two languages, one line each."""
    found, (english, german) = [], _pages(root)
    name = lambda p: p.relative_to(root).as_posix()
    readme = (root / "README.md").read_text(encoding="utf-8")
    for en in english:
        if en.parent != root and name(en) not in readme:
            found.append(f"{name(en)}: the README does not lead there")
        de = en.with_name(en.stem + ".de.md")
        if not de.is_file():
            found.append(f"{name(en)}: no German page")
        elif _outline(en) != _outline(de):
            found.append(f"{name(en)}: its headings differ from the German page")
    for de in german:
        if not de.with_name(de.name[:-len(".de.md")] + ".md").is_file():
            found.append(f"{name(de)}: no English page")
    for page in (p for p in english + german if p.is_file()):
        for n, line in enumerate(page.read_text(encoding="utf-8").splitlines(), 1):
            if any(d in line for d in DASHES):
                found.append(f"{name(page)}:{n}: a dash")
    return found


class TwoLanguages(unittest.TestCase):

    def test_the_outline_of_a_page_is_its_headings_in_order(self):
        with tempfile.TemporaryDirectory() as work:
            page = pathlib.Path(work) / "a.md"
            page.write_text("# A\n## B\n####### none\n#none\n # none\n```sh\n# none\n```\n### C\n## D\n", encoding="utf-8")
            self.assertEqual(_outline(page), [1, 2, 3, 2])

    def test_the_pages_say_the_same_in_both_languages(self):
        english, german = _pages(ROOT)
        self.assertGreater(len(english), 1, "no page in docs/ was read")
        self.assertGreater(len(german), 1, "no German page in docs/ was read")
        self.assertEqual(faults(ROOT), [])

    def test_each_fault_is_named(self):
        # One page in both languages, clean first, then with one fault each.
        def write(path, text):
            return lambda root: (root / path).write_text(text, encoding="utf-8")
        cases = {
            "docs/a.md: no German page": lambda root: (root / "docs/a.de.md").unlink(),
            "README.md: no German page": lambda root: (root / "README.de.md").unlink(),
            "docs/a.de.md: no English page": lambda root: (root / "docs/a.md").unlink(),
            "docs/a.md: its headings differ from the German page": write("docs/a.de.md", "# A\n\ntext\n"),
            "docs/a.md: the README does not lead there": write("README.md", "# R\n"),
            "docs/a.de.md:3: a dash": write("docs/a.de.md", "# A\n\neins \u2014 zwei\n## B\n"),
            "README.md:3: a dash": write("README.md", "# R\n\n[a](docs/a.md) \u2013 b\n"),
        }
        with tempfile.TemporaryDirectory() as work:
            for fault, make in {"": lambda root: None, **cases}.items():
                with self.subTest(fault=fault):
                    root = pathlib.Path(work) / "tree"
                    (root / "docs").mkdir(parents=True)
                    write("README.md", "# R\n\n[a](docs/a.md)\n")(root)
                    write("README.de.md", "# R\n")(root)
                    write("docs/a.md", "# A\n\n    # code\n\t# code\n```\n# code\n```\n## B\n")(root)
                    write("docs/a.de.md", "# A\n## B\n")(root)
                    make(root)
                    self.assertEqual(faults(root), [fault] if fault else [])
                    shutil.rmtree(root)


if __name__ == "__main__":
    unittest.main()

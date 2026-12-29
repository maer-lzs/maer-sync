# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""That the licence is here, and that every file says which one it is.

This repository was split out of the app's and arrived without a licence at
all, while twenty-two of its files carried a header naming one. Nobody
noticed, because nothing measured it: the app has a fence for this and the
service did not, which is exactly why the two could drift apart.

Every header makes three promises, and all three are checked here: a
copyright holder, an SPDX identifier, and additional terms in a file of that
name. A header promising terms that are not there is the fault this fence was
built for.

**Rule 7 runs through the whole file.** A copy that cannot answer a question
abstains with its reason; a copy that CAN answer and finds nothing goes red.
Both halves are needed: abstaining everywhere hides real faults, and asking
everywhere turns an image or an unpacked archive red for carrying what it was
meant to carry. The first version of this fence got that wrong in its own
first run, in the very class it was written against.

Exemptions carry their reason at the entry, not in a list somewhere else. An
exemption whose reason has to be reconstructed is an exemption nobody reviews.
"""
import pathlib
import tempfile
import unittest
from unittest import mock

from tests import gitquery

ROOT = pathlib.Path(__file__).resolve().parent.parent

#: Both licence files. A repository whose headers name a licence, with no
#: licence text in it, says "all rights reserved" to anyone reading it as law,
#: and the opposite in every header.
LICENCE_FILES = ("LICENSE", "LICENSE-ADDITIONAL-TERMS")

#: Where source lives. Named positively: a negative list would quietly read
#: `.venv` once somebody installs one. `vektoren` is among them because a
#: generator of vectors is source; the JSON files beside it are not gathered
#: and carry an exemption with its reason. `abruf` is the fetch program, a
#: package of its own.
SOURCE_DIRS = ("tests", "src", "werkzeug", "vektoren", "abruf")

#: Files outside those folders, or without a suffix the collection knows,
#: that are source too, each named on purpose. The workflow calls the gate,
#: so it belongs to the measurement.
ROOT_FILES = ("Dockerfile", "compose.yaml", "Cargo.toml", "abruf/Cargo.toml", ".forgejo/workflows/ci.yml",
              ".github/ISSUE_TEMPLATE/bug.yml", ".github/ISSUE_TEMPLATE/idea.yml",
              ".github/ISSUE_TEMPLATE/question.yml", ".github/ISSUE_TEMPLATE/config.yml")

#: Exempt, each with the reason at the entry — not in a list elsewhere.
EXEMPT = {
    "werkzeug/haken/advisories.txt": "a list the advisory fence reads; it carries the header as comment lines",
    "werkzeug/haken/commit-msg": "a git hook, whose name git fixes without a suffix; it carries the header, "
                                 "the collection only knows suffixes",
    "werkzeug/haken/pre-commit": "a git hook, whose name git fixes without a suffix; it carries the header, "
                                 "the collection only knows suffixes",
    "werkzeug/haken/pre-push": "a git hook, whose name git fixes without a suffix; it carries the header, "
                               "the collection only knows suffixes",
    "werkzeug/meldung/maer-sync-meldung.service": "a systemd unit, whose suffix systemd fixes; it carries the header "
                                                  "as comment lines, the collection only knows its suffixes",
    "werkzeug/meldung/maer-sync-meldung.timer": "a systemd timer, whose suffix systemd fixes; it carries the header "
                                                "as comment lines, the collection only knows its suffixes",
    "werkzeug/haken/crates.txt": "a list the hooks read; it carries the header as comment lines",
    "werkzeug/haken/muster.txt": "the patterns the hooks and the gate on the server read; it carries the header as comment lines",
    ".gitattributes": "one line for git and the reason it stands there; the LICENSE file covers it",
    ".gitignore": "a list of patterns, and comments in it would be read as patterns",
    "README.md": "prose about the service; the LICENSE file covers the repository",
    "README.de.md": "the German twin of the README, prose about the service; the LICENSE file covers the repository",
    "SECURITY.md": "prose about reporting a security problem; the LICENSE file covers the repository",
    "CONTRACT.md": "byte-identical in both repositories with a fence on each side, "
                   "so a header here is a change to the app's repository too",
    "Cargo.lock": "cargo writes this file; a header would be rewritten away, and the "
                  "pins it holds are checked by the fence on Cargo.toml instead",
    "abruf/Cargo.lock": "cargo writes this file; a header would be rewritten away. It starts as a copy of "
                        "the service's Cargo.lock, so the shared crates have the same versions",
    "abruf/FREMDTEILE.md": "a table of the third-party crates of the fetch program; the LICENSE file covers it",
    "abruf/regale.json": "the theme shelves the fetch program reads, kept equal to the copy in the vectors; "
                         "JSON has no comment to put a header in",
    "LICENSE": "it is the licence",
    "LICENSE-ADDITIONAL-TERMS": "it is the additional terms",
    "vektoren/README.md": "prose about the vectors next to them; the LICENSE file covers it",
    "werkzeug/README.md": "prose about the build harness; the LICENSE file covers it",
    "vektoren/abdruecke.json": "numbers, and JSON has no comment to put a header in; "
                               "where they come from is stated in the README beside them",
    "vektoren/rahmen.json": "numbers, and JSON has no comment to put a header in; "
                            "where they come from is stated in the README beside them",
    "vektoren/schreiben.json": "numbers, and JSON has no comment to put a header in; "
                               "where they come from is stated in the README beside them",
    "vektoren/zeichen.json": "numbers, and JSON has no comment to put a header in; "
                             "where they come from is stated in the README beside them",
    "vektoren/sitzungen.json": "numbers, and JSON has no comment to put a header in; "
                               "where they come from is stated in the README beside them",
    "vektoren/rueckkehr.json": "numbers, and JSON has no comment to put a header in; "
                               "where they come from is stated in the README beside them",
    "vektoren/kopf-und-schluessel.json": "numbers, and JSON has no comment to put a header in; "
                                          "where they come from is stated in the README beside them",
    "vektoren/protokoll.json": "which line each refusal leaves, measured off the real "
                              "application, and JSON has no comment to put a header in; "
                              "its generator is stated in the README beside it",
    "vektoren/befehle.json": "exit codes and sentences of the operator commands, measured "
                            "off the real CLI, and JSON has no comment to put a header in; "
                            "its generator is stated in the README beside it",
    "vektoren/abweisung.json": "what a close code becomes on the wire, measured off a "
                              "running uvicorn, and JSON has no comment to put a header "
                              "in; its generator and its one condition are stated in the "
                              "README beside it",
    "vektoren/horcher.json": "close codes and deliveries measured off the running socket, "
                             "and JSON has no comment to put a header in; how it was "
                             "produced is stated in the README beside it",
    "vektoren/wege-v6.json": "the cases of wege.json that contract version 6 answers otherwise, each with its reason; "
        "JSON has no comment to put a header in, the LICENSE file covers it",
    "vektoren/wege.json": "answers measured off the running application, and JSON has no "
                          "comment to put a header in; how it was produced, and what it "
                          "pins, is stated in the README beside it",
    "vektoren/faelle-v6.json": "expected answers of contract version 6, written from the contract text by a second author "
        "and not from this code; JSON has no comment to put a header in, the LICENSE file covers it",
    "vektoren/sign-in-v6.json": "the derivation vectors of contract version 6, delivered with the contract and computed twice "
        "independently, not measured off this service; JSON has no comment to put a header in, the LICENSE file covers it",
    "vektoren/noise-nk.json": "somebody else's published numbers, copied verbatim; a "
                              "header would alter the bytes whose whole value is that "
                              "nobody touched them, and JSON has no comments to put one in",
    "vektoren/noise-nkhfs.json": "the vectors of the hybrid handshake, computed by two ML-KEM implementations "
        "that are not this service; JSON has no comment to put a header in, the LICENSE file covers it",
}

#: Exempt by folder, each with the reason at the entry: a folder of recorded
#: answers holds dozens of files of one kind, and listing each would hide the
#: one reason they share.
EXEMPT_UNDER = {
    "docs/": "pages of prose about setting up and running the service, each in English and German; "
             "the LICENSE file covers the repository, as for the README they were cut from",
    "abruf/lizenzen/": "the licence files of the third-party crates of the fetch program, copied unchanged "
                       "from each published crate; a header would alter another author's licence text",
    "vektoren/katalog/": "answers of the catalog sources, recorded and cut to one record, and the rows "
                         "expected from them; JSON, RDF and CSV have no comment to put a header in, a "
                         "header would alter recorded bytes, and where they come from is stated in "
                         "vektoren/README.md and in each answer's _quelle",
}

SPDX = "SPDX-License-Identifier"
COPYRIGHT = "Copyright (C)"
TERMS = "LICENSE-ADDITIONAL-TERMS"
HEAD_LINES = 10


def _sources(root=ROOT):
    """Every file this repository calls its own, measured rather than listed."""
    found = []
    for directory in SOURCE_DIRS:
        for pattern in ("*.py", "*.rs", "*.sh", "Dockerfile"):
            found.extend(p for p in (root / directory).rglob(pattern)
                         if "__pycache__" not in p.parts and "ziel" not in p.relative_to(root).parts)
    found.extend(root / name for name in ROOT_FILES if (root / name).is_file())
    return sorted(set(found))


def _head(path):
    return path.read_text(encoding="utf-8").splitlines()[:HEAD_LINES]


def header_faults(root=ROOT):
    """What the headers of the sources lack. Unreadable is a finding, not a
    skip: this copy can read its own files."""
    found = []
    for p in _sources(root):
        name = p.relative_to(root).as_posix()
        if name in EXEMPT:
            continue
        try:
            head = _head(p)
        except (OSError, UnicodeDecodeError) as error:
            found.append(f"{name}: could not be read ({type(error).__name__})")
            continue
        for what, mark in (("an SPDX identifier", SPDX), ("a copyright holder", COPYRIGHT),
                           ("the additional terms", TERMS)):
            if not any(mark in line for line in head):
                found.append(f"{name}: its header is missing {what}")
    return found


def undecided(tracked, root=ROOT):
    """The tracked files that are neither checked for a header nor exempt, so
    nothing says why they carry none."""
    gathered = {p.relative_to(root).as_posix() for p in _sources(root)}
    return sorted(name for name in tracked
                  if name not in gathered and name not in EXEMPT
                  and not any(name.startswith(prefix) for prefix in EXEMPT_UNDER))


def _claims_a_licence(root=ROOT):
    """Whether this copy can be asked for a licence file at all.

    Rule 7, and the reason it is a function rather than an assumption: a
    checkout and an image both carry the sources AND the licence, so both can
    be asked. An unpacked fragment that carries neither cannot — and calling
    that a failure would make the fence red for a copy that never promised
    anything.

    The question is answered by the copy's OWN content, not by a proxy: if a
    file here carries a licence header, this copy makes a claim about a
    licence, and then the licence has to be here. Asking `README.md` instead
    would be a stand-in for the thing itself.
    """
    return any(SPDX in line for p in _sources(root) for line in _head(p))


class TheLicenceIsHere(unittest.TestCase):

    def setUp(self):
        if not _claims_a_licence():
            raise unittest.SkipTest(
                "no file here carries a licence header, so this copy makes no "
                "claim a licence file could answer for")

    def test_the_licence_files_exist_and_are_not_empty(self):
        self.assertEqual(LICENCE_FILES, ("LICENSE", TERMS))
        for name in LICENCE_FILES:
            p = ROOT / name
            self.assertTrue(p.is_file(), f"{name} is missing, while the headers here name it")
            # Size, not readability: a file truncated to nothing is perfectly
            # readable and says nothing.
            self.assertGreater(p.stat().st_size, 0, f"{name} exists but is empty")

    def test_the_licence_is_the_one_the_headers_name(self):
        # A LICENSE file carrying some other licence would leave every header
        # lying, and nothing else would notice.
        text = (ROOT / "LICENSE").read_text(encoding="utf-8")
        self.assertIn("GNU GENERAL PUBLIC LICENSE", text)
        self.assertIn("Version 3", text)

    def test_the_additional_terms_are_terms_under_that_licence(self):
        # The fourth header line points here by name. If this file ever stops
        # being terms under the GPL, every header points at something else.
        text = (ROOT / TERMS).read_text(encoding="utf-8")
        self.assertIn("GNU GPL Version 3, Section 7", text)
        # Section 10 forbids further restrictions; the terms say so themselves,
        # and that sentence is what keeps them compatible.
        self.assertIn("may\nnot be removed", text)


class EveryFileNamesItsLicence(unittest.TestCase):

    def test_something_was_read_at_all(self):
        # Rule 7's second half, first and on its own. A fence over an empty
        # list passes every other assertion here while measuring nothing.
        self.assertGreater(len(_sources()), 0,
                           "the header check found no files — it measured nothing, "
                           "so its silence is not a result")

    def test_every_source_file_carries_a_complete_header(self):
        self.assertEqual([], header_faults(), "incomplete licence headers")

    def test_a_header_that_lacks_a_promise_is_named(self):
        whole = [f"# {COPYRIGHT} 2026 Somebody", f"# {SPDX}: GPL-3.0-or-later", f"# see {TERMS}"]
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            for path, lines in {"src/whole.rs": whole, "werkzeug/x/no_holder.sh": whole[1:],
                                "tests/no_licence.py": whole[::2], "abruf/Dockerfile": whole[:2],
                                "tests/late.py": ["#"] * HEAD_LINES + whole}.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text("\n".join(lines) + "\n", encoding="utf-8")
            (root / "tests" / "latin.py").write_bytes("# für\n".encode("latin-1"))
            found = header_faults(root)
        self.assertEqual(found, [
            "abruf/Dockerfile: its header is missing the additional terms",
            "tests/late.py: its header is missing an SPDX identifier",
            "tests/late.py: its header is missing a copyright holder",
            "tests/late.py: its header is missing the additional terms",
            "tests/latin.py: could not be read (UnicodeDecodeError)",
            "tests/no_licence.py: its header is missing an SPDX identifier",
            "werkzeug/x/no_holder.sh: its header is missing a copyright holder"])

    def test_a_copy_claims_a_licence_by_its_own_headers(self):
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            (root / "src").mkdir()
            (root / "src" / "a.rs").write_text("// nothing\n", encoding="utf-8")
            self.assertFalse(_claims_a_licence(root))
            (root / "src" / "b.rs").write_text(f"// {SPDX}: GPL-3.0-or-later\n", encoding="utf-8")
            self.assertTrue(_claims_a_licence(root))

    def test_sources_are_gathered_from_every_folder_and_nothing_built_is(self):
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            own = ["abruf/a.py", "src/a.py", "tests/a.py", "vektoren/a.py", "werkzeug/a.py"]
            for path in [*own, "abruf/ziel/b.py", "tests/__pycache__/b.py", "elsewhere/b.py"]:
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text("x\n", encoding="utf-8")
            self.assertEqual([p.relative_to(root).as_posix() for p in _sources(root)], own)
            self.assertEqual(len(header_faults(root)), 3 * len(own))
            with mock.patch.dict(EXEMPT, {"src/a.py": "a reason"}):
                self.assertEqual(len(header_faults(root)), 3 * (len(own) - 1))

    def test_every_exemption_names_a_file_that_is_here(self):
        # The other direction, and the quiet one: an exemption for a file that
        # no longer exists stops exempting anything and starts being a note
        # nobody can check. It also hides a rename.
        #
        # Only a working copy can be asked. An image carries the sources
        # without the repository's own files — `.gitignore` is not there, and
        # its absence says nothing about the exemption.
        if not gitquery.is_a_checkout():
            raise unittest.SkipTest("not a checkout, so the repository's own files are not here")
        names = gitquery.tracked()
        gone = [name for name in EXEMPT if name not in names]
        gone += [prefix for prefix in EXEMPT_UNDER if not any(name.startswith(prefix) for name in names)]
        self.assertEqual([], gone, "exemptions without a tracked file")

    def test_every_tracked_file_is_checked_or_exempt(self):
        """An unseen file is an exemption with no entry at all, so a new kind
        of file has to be decided about. This asks what is TRACKED, over the
        whole repository: the case speaks at `git add` and not before."""
        self.assertEqual([], undecided(gitquery.tracked()),
                         "tracked files that are neither checked for a header nor exempt")

    def test_a_file_nobody_decided_about_is_named(self):
        known = ["tests/test_license.py", "README.md", "docs/setup.md", ".forgejo/workflows/ci.yml"]
        new = ["Makefile", "abruf/notes.toml", "src/table.csv", "tests/vectors/new.json"]
        self.assertEqual(undecided(known + new), new)

    def test_every_exemption_carries_a_reason(self):
        bare = [name for name, reason in {**EXEMPT, **EXEMPT_UNDER}.items() if not reason.strip()]
        self.assertEqual([], bare, "exemptions without a reason at the entry")


if __name__ == "__main__":
    unittest.main()

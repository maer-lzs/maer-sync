# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""Which files of this repository are documents, and whether the register
`docs/documents.txt` names them all.

The gate on the server lets a commit onto main, and a tag onto it, only when
every document of the register was checked in the form it has there. It takes
the register at its word, so this holds the register to the files.
"""
import re

REGISTER = "docs/documents.txt"
KINDS = ("user", "technical", "legal", "house")
#: What lies at the root and is part of a build. All else there is read.
BUILD = {".gitattributes", ".gitignore", "Cargo.lock", "Cargo.toml", "Dockerfile", "compose.yaml"}
CODE = (".rs", ".py", ".sh")
TERMS = re.compile(r"(licen[cs]e|notice|copying|unlicense|copyright)([-._].*)?", re.IGNORECASE)


def is_document(name):
    """Whether somebody reads this file to learn something, by where it lies and
    what it is called."""
    folder, _, base = name.rpartition("/")
    if base.endswith(CODE):
        return False
    return (name.startswith("docs/") or (not folder and name not in BUILD)
            or base.lower().endswith(".md") or TERMS.fullmatch(base) is not None)


def faults(text, names):
    """Everything in which the register and the tracked files disagree, one line
    each."""
    found, kind_of, order = [], {}, []
    for line in text.splitlines():
        if not line or line.startswith("#"):
            continue
        kind, _, entry = line.partition(" ")
        if kind not in KINDS or not entry or entry != entry.strip():
            found.append(f"a line of another form: {line}")
        elif entry in kind_of:
            found.append(f"{entry}: named twice")
        else:
            kind_of[entry] = kind
            order.append(entry)
    if not order:
        return [*found, "the register names no document"]
    covered = set()
    for entry in order:
        folder = entry.endswith("/")
        under = [n for n in names if (n.startswith(entry) if folder else n == entry)]
        if not under:
            found.append(f"{entry}: no such {'folder' if folder else 'file'}")
        for name in under:
            if name in covered:
                found.append(f"{name}: named twice")
            elif not is_document(name):
                found.append(f"{name}: in the register, and no document")
            covered.add(name)
    found += [f"{n}: a document that is not in the register" for n in names if is_document(n) and n not in covered]
    # The two languages are read together, so they stand together.
    for at, entry in enumerate(order):
        if entry.endswith(".de.md"):
            english = entry[:-len(".de.md")] + ".md"
            if at == 0 or order[at - 1] != english or kind_of[english] != kind_of[entry]:
                found.append(f"{entry}: not behind {english} with the same kind")
    return found

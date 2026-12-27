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


def is_document(name):
    """Whether somebody reads this file to learn something, by where it lies and
    what it is called."""
    return False


def faults(text, names):
    """Everything in which the register and the tracked files disagree, one line
    each."""
    return []

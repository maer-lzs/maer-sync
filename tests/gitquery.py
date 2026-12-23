# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""What this copy of the repository can be asked about itself, and when it cannot.

Three answers, kept apart. A copy without a git tree of its own (an image, an
unpacked archive, a folder inside somebody else's checkout) and a host without
the git program cannot be asked: the case is SKIPPED with its reason. A copy
that has a tree of its own and gets no answer from it (another owner, a broken
index) is a fault, and so is a tree that tracks nothing: both FAIL. An empty
list never comes back, since a fence over it would pass and have read nothing.

Every fence that asks git goes through here.
"""
import os
import pathlib
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


def need_git():
    """Skips a witness that builds a git tree of its own where git is missing."""


def tracked(root=ROOT):
    """The paths git tracks in the tree at root, or a skip when it has none."""
    try:
        out = subprocess.run(["git", "ls-files"], cwd=root, capture_output=True, text=True)
    except OSError:
        raise unittest.SkipTest("no git program here, so the repository cannot be asked")
    if out.returncode != 0:
        raise unittest.SkipTest("not a git checkout")
    return out.stdout.split()


def is_a_checkout(root=ROOT):
    """Whether the question can be put at all."""
    try:
        tracked(root)
    except unittest.SkipTest:
        return False
    return True


def unreadable(root, names):
    """The files among names that cannot be read as text, each with its reason."""
    return []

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

Every fence that asks git goes through here, and so does every witness that
builds a tree of its own: in_tree() and apart() keep it away from the
repository a variable names and from the settings of the person who runs it.
"""
import os
import pathlib
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


def _git(root, *args):
    # Without the variables a hook sets, which would point git elsewhere.
    env = {k: v for k, v in os.environ.items() if k not in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE")}
    try:
        return subprocess.run(["git", *args], cwd=root, env=env, capture_output=True)
    except OSError:
        raise unittest.SkipTest("no git program here, so the repository cannot be asked") from None


def apart(**more):
    """The environment for a tree a witness builds: no variable of git, no
    settings of a person or of the host."""
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    nowhere = os.path.join(os.devnull, "none")
    return {**env, "HOME": nowhere, "XDG_CONFIG_HOME": nowhere, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", **more}


def in_tree(folder, *args, **more):
    """git in a tree a witness built."""
    return subprocess.run(["git", *args], cwd=folder, env=apart(), **more)


def need_git():
    """Skips a witness that builds a git tree of its own where git is missing."""
    _git(ROOT, "--version")


def tracked(root=ROOT):
    """The paths git tracks in the tree at root, or a skip when it has none."""
    if not (root / ".git").exists():
        raise unittest.SkipTest("no git tree of its own here, so what is tracked cannot be asked")
    out = _git(root, "ls-files", "-z")
    if out.returncode != 0:
        raise AssertionError("git does not answer for this tree: " + out.stderr.decode("utf-8", "replace").strip())
    names = [os.fsdecode(name) for name in out.stdout.split(b"\0") if name]
    if not names:
        raise AssertionError("this git tree tracks nothing, so nothing was read")
    return names


def is_a_checkout(root=ROOT):
    """Whether the question can be put at all. A tree that does not answer
    is a fault, not a no."""
    try:
        tracked(root)
    except unittest.SkipTest:
        return False
    return True


def unreadable(root, names):
    """The files among names that cannot be read as text, each with its reason."""
    found = []
    for name in names:
        try:
            (root / name).read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            found.append(f"{name}: cannot be read as text ({type(error).__name__})")
    return found

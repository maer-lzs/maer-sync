# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The rules of the hooks (werkzeug/haken/rules.py) for the fences, so a fence
over the stock and the hook over a change cannot drift apart."""
import importlib.util
import os
import pathlib
import unittest

from tests import gitquery

ROOT = pathlib.Path(__file__).resolve().parent.parent
RULES = ROOT / "werkzeug" / "haken" / "rules.py"


def load():
    """Only a copy without a git tree skips, since rules.py asks git for the
    top of the repository while it loads; in a git tree a rules.py that does
    not load fails the fence."""
    if not gitquery.is_a_checkout():
        raise unittest.SkipTest("no git tree here, and rules.py asks git for the top of the repository")
    spec = importlib.util.spec_from_file_location("haken_rules", RULES)
    module = importlib.util.module_from_spec(spec)
    here = os.getcwd()
    try:
        os.chdir(ROOT)
        spec.loader.exec_module(module)
    except (OSError, SystemExit) as error:
        raise AssertionError(f"rules.py does not load in this git tree: {error}") from error
    finally:
        os.chdir(here)
    return module

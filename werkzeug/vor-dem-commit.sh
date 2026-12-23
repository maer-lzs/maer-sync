#!/bin/sh
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# vor-dem-commit.sh: the gate before a commit. It adds the tree first and
# measures then, since a fence asks what git tracks and would otherwise
# measure another state than the one that is committed. The measurement is
# werkzeug/tor.sh, the same one a push and the CI run take.
#
# Exit 0 and "clear to commit" only when every step was measured and is green
# and the tree is still the one that was added.
set -eu
cd "$(dirname "$0")/.."

git add -A
mkdir -p ziel
log=ziel/gate-last-run.log
if ! werkzeug/tor.sh "$log"; then
    tail -n 25 "$log"
    grep '^FAIL' "$log.gate" || true
    if grep -qE 'failed to download|download of .* failed|failed to query|failed to get' "$log"; then
        echo "The crates are missing. Get them with:" >&2
        echo "  werkzeug/bau.sh fetch --locked" >&2
        echo "  werkzeug/bau.sh fetch --locked --manifest-path abruf/Cargo.toml" >&2
    fi
    echo "HOLD: the gate is red; the whole run is in $log and $log.gate" >&2
    exit 1
fi
tail -n 6 "$log"

# The second column says what differs from the index; an untracked file has
# question marks in both.
changed="$(git status --porcelain --untracked-files=all | grep -v '^[^ ?] ' || true)"
if [ -n "$changed" ]; then
    echo "HOLD: the tree changed during the run, so something else was measured:" >&2
    echo "$changed" >&2
    exit 1
fi
git diff --cached --stat -- Cargo.toml Cargo.lock abruf/Cargo.toml abruf/Cargo.lock
echo "clear to commit"

#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# tor.sh <log>: the measurement of this checkout, one definition for
# werkzeug/push.sh and for the CI run (.forgejo/workflows/ci.yml). Runs the
# Rust witnesses of the service and of the fetch program in the pinned
# image, the fences of the repository and the witnesses of the hooks into
# <log>, and the witnesses of the gate on the server into <log>.gate, so
# each ends with its own line "cases: N, failures: 0". Exit 0 only when
# every step is green; counting the cases stays with the caller.
set -u
log="${1:-}"
[ -n "$log" ] || { echo "usage: werkzeug/tor.sh <log>" >&2; exit 2; }
cd "$(dirname "$0")/.." || exit 2
rc=0
werkzeug/bau.sh test --locked > "$log" 2>&1 || rc=1
# The fetch program is a package of its own with its own lock file.
werkzeug/bau.sh test --locked --manifest-path abruf/Cargo.toml >> "$log" 2>&1 || rc=1
python3 -m unittest discover -s tests -t . >> "$log" 2>&1 || rc=1
bash werkzeug/haken/test-haken.sh >> "$log" 2>&1 || rc=1
bash werkzeug/haken/test-server.sh > "$log.gate" 2>&1 || rc=1
exit $rc

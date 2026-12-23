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
#
# The steps need nothing of each other and run side by side. Each writes a
# file of its own, and they are put together in a fixed order at the end,
# followed by one line per step: "step <name>: exit <code>, <seconds> s".
# A step that takes longer than GATE_STEP_LIMIT seconds is stopped and red.
set -u
log="${1:-}"
[ -n "$log" ] || { echo "usage: werkzeug/tor.sh <log>" >&2; exit 2; }
cd "$(dirname "$0")/.." || exit 2
limit="${GATE_STEP_LIMIT:-600}"
parts="$(mktemp -d)" || exit 2
trap 'rm -rf "$parts"' EXIT

step() {
    local name="$1" begin rc=0
    shift
    begin=$(date +%s)
    timeout --kill-after=10 "$limit" "$@" > "$parts/$name.log" 2>&1 || rc=$?
    echo "$rc $(($(date +%s) - begin))" > "$parts/$name.result"
}

step service werkzeug/bau.sh test --locked &
# The fetch program is a package of its own with its own lock file.
step fetch werkzeug/bau.sh test --locked --manifest-path abruf/Cargo.toml &
step fences python3 -m unittest discover -s tests -t . &
step hooks bash werkzeug/haken/test-haken.sh &
step gate bash werkzeug/haken/test-server.sh &
wait

rc=0
cat "$parts"/{service,fetch,fences,hooks}.log > "$log" || rc=1
cat "$parts/gate.log" > "$log.gate" || rc=1
for name in service fetch fences hooks gate; do
    # A step without a result was not measured, and that is not green.
    read -r code seconds < "$parts/$name.result" || { code=125; seconds=0; }
    [ "$code" = 0 ] || rc=1
    echo "step $name: exit $code, $seconds s" >> "$log"
done
exit $rc

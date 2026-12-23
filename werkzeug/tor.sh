#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# tor.sh <log>: the measurement of this checkout, one definition for
# werkzeug/push.sh, for werkzeug/vor-dem-commit.sh and for the CI run
# (.forgejo/workflows/ci.yml). Runs the Rust witnesses of the service and of
# the fetch program in the pinned image, the fences of the repository and the
# witnesses of the hooks into <log>, and the witnesses of the gate on the
# server into <log>.gate.
#
# The steps need nothing of each other and run side by side. Each writes a
# file of its own, and they are put together in a fixed order at the end,
# followed by one line per step: "step <name>: exit <code>, <seconds> s,
# <count> cases". A step that takes longer than GATE_STEP_LIMIT seconds is
# stopped and red, and so is one that counts no case, whatever its exit code:
# it measured nothing. Exit 0 and the last line "cases in all: <count>" come
# only when every step is green.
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

# The cases a step measured, after the last lines of its program. A case that
# left itself out was not measured.
count() {
    case "$1" in
        service|fetch) awk '/^test result: ok\. [0-9]+ passed/ { n += $4 } END { print n + 0 }' "$2" ;;
        fences) awk '/^Ran [0-9]+ tests? in / { n = $2 }
                     /^OK \(.*skipped=[0-9]+/ { sub(/.*skipped=/, ""); n -= $0 + 0 }
                     END { print n + 0 }' "$2" ;;
        hooks|gate) awk '/^cases: [0-9]+, failures: 0$/ { n = $2 } END { print n + 0 }' "$2" ;;
    esac
}

# MAER_SYNC_GATE: a case of the service that this host cannot run is red here
# instead of leaving itself out.
step service env MAER_SYNC_GATE=1 werkzeug/bau.sh test --locked &
# The fetch program is a package of its own with its own lock file.
step fetch werkzeug/bau.sh test --locked --manifest-path abruf/Cargo.toml &
step fences python3 -m unittest discover -s tests -t . &
step hooks bash werkzeug/haken/test-haken.sh &
step gate bash werkzeug/haken/test-server.sh &
wait

rc=0
all=0
cat "$parts"/{service,fetch,fences,hooks}.log > "$log" || rc=1
cat "$parts/gate.log" > "$log.gate" || rc=1
for name in service fetch fences hooks gate; do
    # A step without a result was not measured, and that is not green.
    read -r code seconds < "$parts/$name.result" || { code=125; seconds=0; }
    cases="$(count "$name" "$parts/$name.log")"
    [ "$code" = 0 ] && [ "${cases:-0}" -gt 0 ] || rc=1
    all=$((all + ${cases:-0}))
    echo "step $name: exit $code, $seconds s, ${cases:-0} cases" >> "$log"
done
[ "$rc" -ne 0 ] || echo "cases in all: $all" >> "$log" || rc=1
exit $rc

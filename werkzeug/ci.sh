#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# ci.sh: what the CI run does with the commit it fetched. The gate runs in a
# copy under a folder that this job and werkzeug/bau.sh see under the same path
# (CI_SHARED), both logs are shown, and the copy goes whatever came of it.
# The result of werkzeug/tor.sh is the result of the run: it is green only when
# every step was measured.
set -u
cd "$(dirname "$0")/.." || exit 2
# The folder this stands in is copied whole, so it has to be the repository.
[ -e .git ] && [ -f werkzeug/tor.sh ] || { echo "ci.sh: $PWD is not the top of the repository; nothing is copied" >&2; exit 2; }
copy="${CI_SHARED:-/arbeit}/lauf-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
trap 'rm -rf "$copy"' EXIT
rm -rf "$copy" && cp -a . "$copy" || { echo "ci.sh: the commit cannot be copied to $copy" >&2; exit 2; }
rc=0
"$copy/werkzeug/tor.sh" "$copy/tor.log" || rc=1
cat "$copy/tor.log" "$copy/tor.log.gate" || rc=1
exit $rc

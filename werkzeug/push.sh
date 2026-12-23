#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# push.sh <branch>: the one command for every push. Measures the commit the
# branch names now, runs the Rust witnesses in the pinned image, the fences
# of the repository and the witnesses of the hooks and of the gate on the
# server in this checkout, which
# has to be exactly that commit, writes the note of the run, and pushes that commit
# by its hash, so a later commit on the branch cannot ride along.
# Each question to origin has ORIGIN_LIMIT seconds (120), the push itself, which
# the gate on the server reads through, five times as long.
# PUSH_AFTER_RUN runs a command after the note is written; it exists for the
# witnesses of the hooks.
set -u
# git shows each object as it is stored and as the push sends it; rules.py and
# the gate on the server do the same.
unset GIT_SHALLOW_FILE GIT_REPLACE_REF_BASE
export GIT_NO_REPLACE_OBJECTS=1 GIT_GRAFT_FILE=/dev/null/none
limit="${ORIGIN_LIMIT:-120}"
# origin <seconds> <git arguments>...: git against origin, with an end.
origin() {
    local seconds="$1" rc=0
    shift
    timeout --foreground "$seconds" git "$@" || rc=$?
    [ "$rc" -ne 124 ] || echo "push.sh: origin did not answer within $seconds s" >&2
    return "$rc"
}
# asked <exit code> <reason>: ends the script after a question that failed.
# A limit that ran out has been named already.
asked() { [ "$1" -eq 124 ] || echo "push.sh: $2" >&2; exit 1; }
branch="${1:-}"
[ -n "$branch" ] || { echo "usage: werkzeug/push.sh <branch>" >&2; exit 2; }
[ "$branch" != main ] || { echo "push.sh: main moves only through a release" >&2; exit 1; }
root="$(git rev-parse --show-toplevel)" || exit 2
cd "$root" || exit 2
sha="$(git rev-parse --verify -q "refs/heads/$branch^{commit}")" || { echo "push.sh: no branch $branch" >&2; exit 1; }
tree="$(git rev-parse "$sha^{tree}")"
# The run measures this checkout, so it has to be exactly the commit: HEAD
# at the branch, nothing changed, nothing untracked. Ignored build output
# under ziel/ stays as a cache.
[ "$(git rev-parse HEAD)" = "$sha" ] || { echo "push.sh: HEAD is not $branch; switch to it first" >&2; exit 1; }
[ "$(git rev-parse --is-shallow-repository)" = false ] \
    || { echo "push.sh: the history of this clone is cut short; get the rest: git fetch --unshallow origin" >&2; exit 1; }
# The hooks are a setting of the clone and do not travel with it: a clone
# without them pushes nothing, and every commit the push carries meets the
# rules of the hooks here, also one made where they were not set.
hooks="$(git config --get core.hooksPath)"
[ -n "$hooks" ] || { echo "push.sh: this clone has no hooks; set them: git config core.hooksPath werkzeug/haken" >&2; exit 1; }
case "$hooks" in /*) ;; *) hooks="$root/$hooks";; esac
[ -x "$hooks/pre-commit" ] && [ -x "$hooks/pre-push" ] && [ -f "$hooks/rules.py" ] \
    || { echo "push.sh: the hooks at $hooks are not whole" >&2; exit 1; }
# Byte for byte, since git can be told to look away from a file.
same_as_commit() { why="$(python3 -I "$hooks/rules.py" checkout "$sha" 2>&1)"; }
same_as_commit || { echo "push.sh: the tree has changes that are not committed; nothing is run or pushed: $why" >&2; exit 1; }
at="$(origin "$limit" ls-remote origin "refs/heads/$branch")" || asked $? "origin does not answer"
at="${at%%[!0-9a-f]*}"
if [ -n "$at" ] && git cat-file -e "$at^{commit}" 2>/dev/null; then range=("$at..$sha"); else range=("$sha" --not --remotes=origin); fi
commits="$(git rev-list "${range[@]}")" || { echo "push.sh: the commits of the push cannot be listed" >&2; exit 1; }
for commit in $commits; do
    why="$(python3 -I "$hooks/rules.py" commit "$commit" 2>&1)" \
        || { echo "push.sh: commit $(git rev-parse --short "$commit") breaks the rules of the hooks: $why" >&2; exit 1; }
done
# The digest of the contract in a commit. Asked before the push, which moves
# the dev this clone knows. A clone that knows none cannot tell.
digest() { git show "$1:src/contract.rs" 2>/dev/null | sed -n 's/^pub const DIGEST: &str = "\([0-9a-f]\{64\}\)";$/\1/p'; }
contract="$(digest "$sha")"
base="$(git merge-base "$sha" refs/remotes/origin/dev 2>/dev/null)"
if [ -z "$base" ]; then contract=unknown; elif [ "$contract" = "$(digest "$base")" ]; then contract=""; fi
log="$(mktemp)"
trap 'rm -f "$log" "$log.gate"' EXIT

# The gate counts what each of its steps measured, and names the count of all
# in its last line only when every step is green.
rc=0
werkzeug/tor.sh "$log" || rc=1
cases="$(sed -n 's/^cases in all: \([0-9][0-9]*\)$/\1/p' "$log" | tail -1)"
tail -5 "$log"
if [ "$rc" -ne 0 ] || [ -z "${cases:-}" ] || [ "$cases" -eq 0 ]; then
    mkdir -p "$root/ziel" && cat "$log" "$log.gate" > "$root/ziel/push-last-run.log"
    echo "push.sh: the full log of the run is in ziel/push-last-run.log" >&2
    echo "push.sh: the run is not green at $(git rev-parse --short "$sha") (rc $rc, cases ${cases:-none}); nothing is pushed" >&2
    exit 1
fi
# The run measured what lay in this checkout while it ran. The note is for the
# commit, so both still have to be the same.
if [ "$(git rev-parse HEAD)" != "$sha" ] || ! same_as_commit; then
    echo "push.sh: the checkout changed during the run, so something else was measured; nothing is noted or pushed: ${why:-}" >&2
    exit 1
fi
# The notes of the runs are one history for every clone: what origin holds
# comes in first, and a note this clone made for a commit another one noted
# too gives way. Without that the push of the notes is no fast forward.
there="$(origin "$limit" ls-remote origin refs/notes/lauf)" || asked $? "origin does not answer"
if [ -n "$there" ]; then
    origin "$limit" fetch -q origin "+refs/notes/lauf:refs/notes/lauf-origin" || asked $? "the notes of origin cannot be fetched"
    git notes --ref=lauf merge -q -s theirs refs/notes/lauf-origin \
        || { echo "push.sh: the notes of origin cannot be taken in" >&2; exit 1; }
fi
git notes --ref=lauf add -f -m "kind=final result=green cases=$cases tree=$tree" "$sha" || exit 1
[ -n "${PUSH_AFTER_RUN:-}" ] && bash -c "$PUSH_AFTER_RUN"
LAUF_PUSH=1 origin $((limit * 5)) push origin "$sha:refs/heads/$branch" refs/notes/lauf || exit 1
remote="$(origin "$limit" ls-remote origin "refs/heads/$branch")" || asked $? "origin does not answer, so what it holds is not known"
remote="${remote%%[!0-9a-f]*}"
[ "$remote" = "$sha" ] || { echo "push.sh: origin holds $remote for $branch, not $sha" >&2; exit 1; }
case "$contract" in
    "") ;;
    unknown) echo "whether the contract changed is not known: this clone has no origin/dev to compare with; get it: git fetch origin dev" ;;
    *) echo "the contract changed: every app that keeps a copy of CONTRACT.md takes over the same bytes, digest $contract" ;;
esac
echo "pushed $(git rev-parse --short "$sha") to $branch with $cases cases"

#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# test-server.sh: the witnesses of the gate on the server (server-tor.sh).
# Builds a bare repository that holds the gate as its pre-receive hook and
# the patterns beside it, as Forgejo will hold them, and pushes to it from a
# clone without hooks, as a foreign clone would. Each case names the reason
# it expects: a refusal for another reason counts as a failure. The last
# cases hold rules.py and the gate to the same verdicts on the same lines.
# Prints one line per case; exits non-zero when any case goes the wrong way
# or could not be run.
# The parts run side by side, each in a copy of one base; PARTS="<name> ..."
# runs these alone.
set -u
HAKEN="$(cd "$(dirname "$0")" && pwd)"
SOURCE="$(cd "$HAKEN/../.." && pwd)"
GIT="$(command -v git)" || { echo "not measured: no git program"; exit 2; }
command -v python3 >/dev/null || { echo "not measured: no python3"; exit 2; }
[ -s "$HAKEN/server-tor.sh" ] || { echo "not measured: no server-tor.sh"; exit 2; }
[ -s "$HAKEN/muster.txt" ] || { echo "not measured: no muster.txt"; exit 2; }
AUTHOR_NAME=lzs
AUTHOR_MAIL=352619651+maer-lzs@users.noreply.github.com

TOP="$(mktemp -d "${TMPDIR:-/tmp}/tor-zeugen.XXXXXX")" && [ -d "$TOP" ] \
    || { echo "not measured: no temporary directory"; exit 2; }
trap 'rm -rf "$TOP"' EXIT
WORK="$TOP/base"; mkdir "$WORK"
ORIGIN="$WORK/origin.git"
REPO="$WORK/repo"
"$GIT" init -q --bare "$ORIGIN"
# Forgejo receives with fsck (transfer.fsckObjects in its own git config), so
# the witness server does too: a case it lets through, Forgejo would receive.
"$GIT" --git-dir="$ORIGIN" config transfer.fsckObjects true
"$GIT" init -q -b dev "$REPO"
mkdir "$WORK/no-hooks"
cd "$REPO" || exit 2
"$GIT" config user.name "$AUTHOR_NAME"
"$GIT" config user.email "$AUTHOR_MAIL"
"$GIT" config core.hooksPath "$WORK/no-hooks"
"$GIT" remote add origin "$ORIGIN"
echo "witness repository of the server gate" > .wegwerf
mkdir -p tests werkzeug/haken src docs
cp "$HAKEN/crates.txt" "$HAKEN/muster.txt" werkzeug/haken/
echo "base" > docs/base.md
# Pages that carried a value before there was a gate; a case moves them.
{ printf 'api_key = "%s"\n' "$(printf 'q%.0s' $(seq 20))"; seq 20; } > docs/older.txt
cp docs/older.txt docs/older
mkdir third && echo "terms of somebody else" > third/LICENSE
printf '%s\n' "# read before a release" "user docs/base.md" "legal third/" "house docs/documents.txt" > docs/documents.txt
"$GIT" add -A && "$GIT" commit -q -m "Base of the witness repository"
# doc_lines <rev>: what a note says of each document of the register there. One
# that is not there gets a sum nothing has.
doc_lines() {
    local path none
    none="$(printf '3%.0s' $(seq 40))"
    "$GIT" show "$1:docs/documents.txt" | sed -n 's/^[a-z][a-z]* //p' | while IFS= read -r path; do
        echo "$("$GIT" rev-parse -q --verify "$1:${path%/}" || echo "$none") holds $path"
    done
}
# checked [rev] [read] [since]: the note that all documents were checked there.
checked() {
    local rev="${1:-HEAD}"
    doc_note "$rev" "read=$("$GIT" rev-parse "${2:-$rev}")
since=${3:-none}
$(doc_lines "$rev")"
}
doc_note() { "$GIT" notes --ref=documents add -f -m "$2" "$1" 2> /dev/null; }
"$GIT" notes --ref=lauf add -m "kind=final result=green cases=1 tree=$("$GIT" rev-parse "HEAD^{tree}")" HEAD && checked
# The base goes up before the gate is in place, and so does a branch that a
# case deletes later.
"$GIT" branch -q main && "$GIT" branch -q gone
"$GIT" push -q origin dev main gone refs/notes/lauf refs/notes/documents || { echo "not measured: the base cannot be pushed"; exit 2; }
# Two old commits that only refs/pull/* keeps, as Forgejo keeps the heads of
# pull requests after a history is rewritten: one by another author, one
# with an access value. They go up before the gate, off every branch.
# (add_line is defined further down, so plain git here.)
"$GIT" checkout -q -b old-one
echo "an old line" > docs/old-one.md && "$GIT" add docs/old-one.md
"$GIT" commit -q -m "An old commit" --author="somebody <somebody@example.org>"
OLD_AUTHOR="$("$GIT" rev-parse HEAD)"
"$GIT" checkout -q dev && "$GIT" checkout -q -b old-two
printf 'api_key = "%s"\n' "$(printf 'q%.0s' $(seq 20))" > docs/old-two.txt && "$GIT" add docs/old-two.txt
"$GIT" commit -q -m "Another old commit"
OLD_VALUE="$("$GIT" rev-parse HEAD)"
# Both are children of the base, or the cases below measure the base.
[ "$("$GIT" rev-parse "$OLD_AUTHOR^")" = "$("$GIT" rev-parse dev)" ] \
    && [ "$("$GIT" rev-parse "$OLD_VALUE^")" = "$("$GIT" rev-parse dev)" ] \
    || { echo "not measured: the old heads were not made"; exit 2; }
"$GIT" checkout -q dev && "$GIT" branch -q -D old-one old-two
"$GIT" push -q origin "$OLD_AUTHOR:refs/pull/1/head" "$OLD_VALUE:refs/pull/2/head" \
    || { echo "not measured: the old heads cannot be pushed"; exit 2; }
cp "$HAKEN/server-tor.sh" "$ORIGIN/hooks/pre-receive"
chmod 755 "$ORIGIN/hooks/pre-receive"
cp "$HAKEN/muster.txt" "$ORIGIN/hooks/pre-receive.muster"

# Values built at run time, so this file carries none of the forms it tests.
TOKVAL="$(printf 'q%.0s' $(seq 20))"
HEX40="$(printf 'e%.0s' $(seq 40))"
HEX64="$(printf 'd%.0s' $(seq 64))"
L_TOKEN="$(printf 'api_key = "%s"' "$TOKVAL")"
L_HEX="$(printf 'const X: &str = "%s";' "$HEX40")"
L_AUTH="$(printf '%s: Bearer %s' Authorization "$TOKVAL")"
L_DIGEST="$(printf 'pub const DIGEST: &str = "%s";' "$HEX64")"
L_LOCK="$(printf 'checksum = "%s"' "$HEX64")"
L_SHORT="$(printf 'token = "%s"' short)"
HEX64_UPPER="$(printf 'D%.0s' $(seq 64))"
L_DIGEST_UPPER="$(printf 'pub const DIGEST: &str = "%s";' "$HEX64_UPPER")"
L_LOCK_UPPER="$(printf 'checksum = "%s"' "$HEX64_UPPER")"

# What rules.py says of the head commit of the witness clone. It refuses with
# a sentence of its own; an end without one is no refusal but a crash.
rules_verdict() {
    if python3 -I "$HAKEN/rules.py" commit HEAD > /dev/null 2>"$WORK/rules"; then echo accepted
    elif grep -q "^refused: " "$WORK/rules" && ! grep -q "^Traceback" "$WORK/rules"; then echo refused
    else echo crashed; fi
}

# The tools of the gate, each failing when its arguments hold what BREAK says.
mkdir "$WORK/broken"
for tool in git grep awk sed tr wc cat mv; do
    printf '#!/bin/bash\ncase "%s $*" in $BREAK) exit "${BREAK_WITH:-2}" ;; esac\nexec %s "$@"\n' "$tool" "$(command -v "$tool")" > "$WORK/broken/$tool"
    chmod 755 "$WORK/broken/$tool"
done
export BREAK=none BREAK_WITH=2

failures=0
cases=0
verdict() {
    local want="$1" got="$2" name="$3"
    cases=$((cases + 1))
    if [ "$got" = "$want" ]; then
        echo "ok   $want  $name"
    else
        echo "FAIL want $want, got $got: $name"; sed 's/^/     /' "$WORK/out" | head -4
        failures=$((failures + 1))
    fi
}

# What a push came to: accepted when the gate spoke and let it through,
# refused:<reason> when it refused, unknown otherwise (no word of the gate).
# The gate writes "tor: checked" when it lets a push through and
# "tor: refused: <reason>: <detail>" for each refusal.
push_result() {
    "$GIT" push --no-verify "$@" > "$WORK/out" 2>&1
    local rc=$?
    if [ $rc -eq 0 ] && grep -q "tor: checked" "$WORK/out"; then
        echo accepted
    elif [ $rc -ne 0 ] && grep -q "tor: refused" "$WORK/out"; then
        echo "refused:$(sed -n 's/.*tor: refused: \([a-z -]*\).*/\1/p' "$WORK/out" | head -1 | sed 's/ *$//')"
    else
        echo "unknown(rc $rc)"
    fi
}

note() {
    local result="$1" rev="${2:-HEAD}" tree="${3:-}"
    [ -n "$tree" ] || tree="$("$GIT" rev-parse "$rev^{tree}")"
    "$GIT" notes --ref=lauf add -f -m "kind=final result=$result cases=1 tree=$tree" "$rev"
}

add_line() {
    mkdir -p "$(dirname "$1")"
    printf '%s\n' "$2" >> "$1"
    "$GIT" add -A
    "$GIT" commit -q -m "${3:-Witness case}"
}

fresh() {
    "$GIT" fetch -q origin
    "$GIT" checkout -q -B "${1:-dev}" "origin/${1:-dev}"
}

# raw_commit <tree> <message> <headers> <parent>...: a commit object written
# by hand with headers of its own after the committer, which git commit
# cannot add; fsck lets such headers through.
raw_commit() {
    local tree="$1" message="$2" headers="$3" stamp parents="" p
    shift 3
    for p in "$@"; do parents="${parents}parent $p"$'\n'; done
    stamp="$(date +%s) +0000"
    printf 'tree %s\n%sauthor %s <%s> %s\ncommitter %s <%s> %s\n%s\n\n%s\n' \
        "$tree" "$parents" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" \
        "$headers" "$message" | "$GIT" hash-object -t commit -w --stdin
}

# raw_tag <name> <commit> <message> <headers>: an annotated tag object of the
# agreed tagger written by hand, with headers of its own after the tagger.
raw_tag() {
    printf 'object %s\ntype commit\ntag %s\ntagger %s <%s> %s +0000\n%s\n\n%s\n' \
        "$2" "$1" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$(date +%s)" "$4" "$3" \
        | "$GIT" hash-object -t tag -w --stdin
}

# detail <text>: the refusal names this place, and the value never shows.
detail() {
    if grep -qF -e "$1" "$WORK/out" && ! grep -qF -e "$TOKVAL" "$WORK/out"; then echo named; else echo "not named"; fi
}

TRACKED="werkzeug/haken/muster.txt"
# rules.py refused for the named reason, or something else.
rules_reason() {
    if python3 -I "$HAKEN/rules.py" commit HEAD > /dev/null 2>"$WORK/out"; then echo accepted
    elif grep -q "$1" "$WORK/out"; then echo refused
    else echo "other"; fi
}
gate_alone() {
    local new; new="$("$GIT" rev-parse HEAD)"
    printf '%s %s refs/heads/dev\n%s %s refs/notes/lauf' "$old" "$new" 0 "$("$GIT" rev-parse refs/notes/lauf)" \
        | PATH="$WORK/broken:$PATH" GIT_DIR="$ORIGIN" GIT_ALTERNATE_OBJECT_DIRECTORIES="$REPO/.git/objects" \
          "$ORIGIN/hooks/pre-receive" > "$WORK/out" 2>&1
    if [ $? -eq 0 ]; then echo accepted; elif grep -q "tor: refused: " "$WORK/out"; then echo refused; else echo "unknown"; fi
}
# direct <refs>: the gate over these updates, which end without a line end.
direct() {
    printf '%s' "$1" | PATH="$WORK/broken:$PATH" GIT_DIR="$ORIGIN" GIT_ALTERNATE_OBJECT_DIRECTORIES="$REPO/.git/objects" \
        "$ORIGIN/hooks/pre-receive" > "$WORK/out" 2>&1
    if [ $? -eq 0 ]; then echo accepted; else echo "refused:$(sed -n 's/^tor: refused: \([a-z -]*\): .*/\1/p' "$WORK/out" | sort -u | paste -sd, -)"; fi
}

# with_notes <updates>: the same push, which brings the notes of the clone too.
with_notes() {
    printf '%s\n0 %s refs/notes/lauf\n0 %s refs/notes/documents' "$1" "$("$GIT" rev-parse refs/notes/lauf)" "$("$GIT" rev-parse refs/notes/documents)"
}

part_first() {
# S1 first: a clean commit with the note of a green run goes through, and the
# gate said so. When it does not, every refusal below could be a broken gate.
fresh
add_line docs/clean.md "a clean line" "Add a clean line"
note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S1 a clean commit with the note of a green run"
}

part_rules() {
fresh; add_line docs/s2.txt "$L_TOKEN"; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S2 an access value in an added line"

fresh; add_line src/contract.rs "$L_DIGEST" "Hold the contract to its digest"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S3 the digest line in src/contract.rs"
fresh; add_line Cargo.lock "$L_LOCK" "Pin a crate"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S3 a checksum line in Cargo.lock"

# The two exceptions are exact: the same lines in capitals are access values
# for the gate and for rules.py alike.
fresh; add_line src/contract.rs "$L_DIGEST_UPPER" "Hold the contract to its digest"; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S3 the digest line in capitals"
verdict refused "$(rules_verdict)" "S3 rules.py refuses the digest line in capitals"
fresh; add_line Cargo.lock "$L_LOCK_UPPER" "Pin a crate"; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S3 a checksum line in capitals"
verdict refused "$(rules_verdict)" "S3 rules.py refuses a checksum line in capitals"

fresh; add_line src/other.rs "$L_DIGEST"; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S4 the digest line in another file"

fresh; add_line docs/s5.md "a line"
"$GIT" commit -q --amend --no-edit --author="somebody <somebody@example.org>"
note green
verdict "refused:the author" "$(push_result origin dev refs/notes/lauf)" "S5 another author"

fresh; add_line docs/s6.md "a line" "$(printf 'Add a line\n\nCo-Authored-By: Somebody <somebody@example.org>')"
note green
verdict "refused:a trailer" "$(push_result origin dev refs/notes/lauf)" "S6 an attribution trailer in the message"
# Each form of a trailer, and what begins like one, through both.
closing() {
    local want="$1" line="$2" got branch="closing-$cases"
    fresh; "$GIT" checkout -q -b "$branch"; add_line docs/s6.md "a clean line" "$(printf 'Add a line\n\n%s' "$line")"; note green
    verdict "$want" "$(push_result origin "$branch" refs/notes/lauf)" "S6 the last line: $line"
    if python3 -I "$HAKEN/rules.py" commit HEAD > /dev/null 2> "$WORK/out"; then got=accepted
    elif grep -q "attribution trailer" "$WORK/out"; then got="refused:a trailer"; else got=other; fi
    verdict "$want" "$got" "S6 rules.py: the last line: $line"
}
for line in "co-authored-by: Someone <a@example.org>" "Signed-off-by: Claude <a@example.org>" "Claude-Session: one" \
    "Generated with [a tool](https://example.org)" "Generated with http://example.org" "generated with https://example.org" \
    "* Generated with Claude"; do closing "refused:a trailer" "$line"; done
for line in "Signed-off-by: Someone <a@example.org>" "Generated with care" "The rows are generated with [a tool]" "Name the co-authored-by line"; do
    closing accepted "$line"
done

fresh
verdict "refused:deletes dev" "$(push_result origin :dev)" "S7 the deletion of dev"
fresh; "$GIT" commit -q --amend -m "A rewritten head"; note green
verdict "refused:not a fast-forward" "$(push_result --force origin dev refs/notes/lauf)" "S7 a push to dev that is not a fast-forward"
verdict accepted "$(push_result origin :gone)" "S7 the deletion of another branch"
fresh main; add_line docs/release.md "a release line" "Cut a release"; note green; checked
verdict accepted "$(push_result origin main refs/notes/lauf refs/notes/documents)" "S7 a clean commit on main with its notes (the protection of the branch is a setting of the server)"
"$GIT" tag -a -m "A release" v0.0.1 main
verdict accepted "$(push_result origin v0.0.1)" "S7 a tag (the protection of tags is a setting of the server)"

fresh; add_line docs/s8.md "a line without a note"
verdict "refused:no note of a green run" "$(push_result origin dev)" "S8 a head without a note"
fresh; add_line docs/s8.md "a line with a red note"; note red
verdict "refused:no note of a green run" "$(push_result origin dev refs/notes/lauf)" "S8 a head with the note of a red run"
fresh; add_line docs/s8.md "a line whose note names another tree"; note green HEAD "$("$GIT" rev-parse HEAD^^{tree})"
verdict "refused:no note of a green run" "$(push_result origin dev refs/notes/lauf)" "S8 a head whose green note names another tree"
# A run without cases is no green run, whatever its note says.
fresh; add_line docs/s8.md "a line whose green note counts no cases"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=0 tree=$("$GIT" rev-parse HEAD^{tree})" HEAD
verdict "refused:no note of a green run" "$(push_result origin dev refs/notes/lauf)" "S8 a head whose green note counts no cases"
fresh; add_line docs/s8.md "a line whose green note is of another kind"
"$GIT" notes --ref=lauf add -f -m "kind=trial result=green cases=1 tree=$("$GIT" rev-parse HEAD^{tree})" HEAD
verdict "refused:no note of a green run" "$(push_result origin dev refs/notes/lauf)" "S8 a head whose green note is not of the final run"
fresh; add_line docs/s8.md "a line whose green note names no count"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green tree=$("$GIT" rev-parse HEAD^{tree})" HEAD
verdict "refused:no note of a green run" "$(push_result origin dev refs/notes/lauf)" "S8 a head whose green note names no count"

fresh
add_line docs/s9.md "first" "Add the first line"
add_line docs/s9.txt "$L_TOKEN" "Add the second line"
add_line docs/s9.md "third" "Add the third line"
note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S9 the middle of three commits breaks a rule"
}

part_alike() {
# S10: rules.py and the gate read the same lines alike. Each line goes up on
# a branch of its own, with a green note, and rules.py reads the same commit.
same() {
    local path="$1" line="$2" name="$3" branch="case-$cases"
    fresh
    "$GIT" checkout -q -b "$branch"
    add_line "$path" "$line" "Add a witness line"
    note green
    local gate clone
    gate="$(push_result origin "$branch" refs/notes/lauf)"
    gate="${gate%%:*}"
    clone="$(rules_verdict)"
    [ "$clone" != crashed ] || { cp "$WORK/rules" "$WORK/out"; gate="$gate, and rules.py crashed"; }
    verdict "$clone" "$gate" "S10 rules.py $clone, the gate alike: $name"
    "$GIT" checkout -q dev
}
same docs/a.txt "$L_TOKEN" "a named value in quotes"
same docs/b.rs "$L_HEX" "forty hex digits in quotes"
same docs/c.txt "$L_AUTH" "an authorization header"
same src/contract.rs "$L_DIGEST" "the digest line in its file"
same src/d.rs "$L_DIGEST" "the digest line elsewhere"
same Cargo.lock "$L_LOCK" "a checksum in the lock file"
same docs/e.toml "$L_LOCK" "a checksum elsewhere"
same docs/f.txt "$L_SHORT" "a short value"
same docs/i.txt "$(printf 'one\r%s' "$L_TOKEN")" "a value behind a lone carriage return"
same Cargo.lock "$(printf '%s\r' "$L_LOCK")" "a checksum with something behind it that does not show"
same werkzeug/haken/test-haken.sh "$L_TOKEN" "a value in a file the patterns exempt"

# S11: both read their patterns from the one file. A line no pattern knows
# goes through both; once the file knows it, both refuse it.
LEVER="ZEUGE123456X"
same docs/g.txt "$LEVER" "a line no pattern knows"
echo "access zeuge[0-9]{6}x" >> werkzeug/haken/muster.txt
"$GIT" add -A && "$GIT" commit -q -m "Teach the patterns a witness form"
note green
"$GIT" push -q --no-verify origin dev refs/notes/lauf > "$WORK/out" 2>&1 \
    || { echo "not measured: the lever of S11 cannot be pushed"; sed 's/^/     /' "$WORK/out" | head -4; exit 2; }
echo "access zeuge[0-9]{6}x" >> "$ORIGIN/hooks/pre-receive.muster"
fresh; "$GIT" checkout -q -b lever
add_line docs/h.txt "$LEVER" "Add a witness line"
note green
gate="$(push_result origin lever refs/notes/lauf)"
clone="$(rules_verdict)"
verdict refused "$clone" "S11 rules.py reads the pattern the file was taught"
verdict "refused:an access value" "$gate" "S11 the gate reads the pattern the file was taught"

# S12: without whole patterns the gate lets nothing in and rules.py reads
# nothing, each with a sentence that says why. The same push goes through
# once the file is whole again, so the refusals came from the file.
cp "$INSTALLED" "$WORK/installed.kept"
cp "$TRACKED" "$WORK/tracked.kept"
fresh; add_line docs/s12.md "a clean line" "Add a clean line"; note green
: > "$INSTALLED"
verdict "refused:no patterns" "$(push_result origin dev refs/notes/lauf)" "S12 the gate with an empty file of patterns"
rm -f "$INSTALLED"
verdict "refused:no patterns" "$(push_result origin dev refs/notes/lauf)" "S12 the gate without a file of patterns"
{ cat "$WORK/installed.kept"; echo "allow everything"; } > "$INSTALLED"
verdict "refused:no patterns" "$(push_result origin dev refs/notes/lauf)" "S12 the gate with a line of unknown kind"
: > "$TRACKED"
verdict refused "$(rules_reason "holds no access pattern")" "S12 rules.py with an empty file of patterns"
rm -f "$TRACKED"
verdict refused "$(rules_reason "list of patterns is missing")" "S12 rules.py without a file of patterns"
{ cat "$WORK/tracked.kept"; echo "allow everything"; } > "$TRACKED"
verdict refused "$(rules_reason "unknown kind")" "S12 rules.py with a line of unknown kind"
cp "$WORK/installed.kept" "$INSTALLED"
cp "$WORK/tracked.kept" "$TRACKED"
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S12 the gate takes the same push once the file is whole"
verdict accepted "$(rules_verdict)" "S12 rules.py takes the same commit once the file is whole"
}

part_new() {
# S13: what is new. A commit that only refs/pull/* still reaches is new, for
# every rule: brought back onto a branch it is checked like any other. The
# lever first: the old count (--not --all) saw nothing new here, the new one
# sees the commit.
verdict 0 "$("$GIT" --git-dir="$ORIGIN" rev-list "$OLD_AUTHOR" --not --all | wc -l | tr -d ' ')" \
    "S13 the lever: counted with --not --all the old commit is not new"
verdict 1 "$("$GIT" --git-dir="$ORIGIN" rev-list "$OLD_AUTHOR" --not --branches --tags | wc -l | tr -d ' ')" \
    "S13 the lever: counted with --not --branches --tags it is"
fresh; "$GIT" checkout -q -B back-one "$OLD_AUTHOR"; note green
verdict "refused:the author" "$(push_result origin back-one refs/notes/lauf)" "S13 a branch onto an old commit of another author, kept only under refs/pull"
fresh; "$GIT" checkout -q -B back-two "$OLD_VALUE"; note green
verdict "refused:an access value" "$(push_result origin back-two refs/notes/lauf)" "S13 a branch onto an old commit with an access value, kept only under refs/pull"
"$GIT" checkout -q dev

# S14: the committer is held to the same identity as the author.
fresh; add_line docs/s14.md "a line"
GIT_COMMITTER_NAME=somebody GIT_COMMITTER_EMAIL=somebody@example.org "$GIT" commit -q --amend --no-edit
note green
verdict "refused:the committer" "$(push_result origin dev refs/notes/lauf)" "S14 another committer"

# S15: a tag that brings new commits brings them through every rule.
fresh; add_line docs/s15.txt "$L_TOKEN" "Add a line under a tag"; "$GIT" tag s15-value
verdict "refused:an access value" "$(push_result origin refs/tags/s15-value)" "S15 a tag on a new commit with an access value"
fresh; add_line docs/s15.md "a line" "Add a line under a tag"
"$GIT" commit -q --amend --no-edit --author="somebody <somebody@example.org>"; "$GIT" tag s15-author
verdict "refused:the author" "$(push_result origin refs/tags/s15-author)" "S15 a tag on a new commit of another author"

# S16: a new annotated tag carries the agreed tagger; a known commit under it
# is not new.
fresh
GIT_COMMITTER_NAME=somebody GIT_COMMITTER_EMAIL=somebody@example.org "$GIT" tag -a -m "A tag" s16-other origin/dev
verdict "refused:the tagger" "$(push_result origin refs/tags/s16-other)" "S16 an annotated tag of another tagger"
"$GIT" tag -a -m "A tag" s16-agreed origin/dev
verdict accepted "$(push_result origin refs/tags/s16-agreed)" "S16 an annotated tag of the agreed tagger on a known commit"

# S17: refs outside heads and tags pass; Forgejo writes refs/pull itself.
fresh; add_line docs/s17.md "a line"
"$GIT" commit -q --amend --no-edit --author="somebody <somebody@example.org>"
verdict accepted "$(push_result origin HEAD:refs/pull/3/head)" "S17 a head under refs/pull of another author passes"
verdict "refused:the author" "$(push_result origin HEAD:refs/heads/from-pull)" "S17 the same commit onto a branch is new and refused"

# S18: a step the gate cannot measure refuses the push. Called directly, with
# a commit that does not exist, as a broken push would hand it over.
printf '%s %s refs/heads/nowhere\n' 0000000000000000000000000000000000000000 "$(printf '1%.0s' $(seq 40))" \
    | GIT_DIR="$ORIGIN" "$ORIGIN/hooks/pre-receive" > "$WORK/out" 2>&1
rc=$?
got="unknown(rc $rc)"
[ $rc -ne 0 ] && grep -q "tor: refused: not measurable" "$WORK/out" && got="refused:not measurable"
verdict "refused:not measurable" "$got" "S18 a commit the gate cannot read"
}

part_tags() {
# S19 to S27: a new tag object is read as well as the commits it brings. Its
# message meets the rules of a commit message, and a tag whose target is no
# commit is refused, whether light or annotated, nested or not.
TAGMSG="$WORK/tagmsg"
fresh
printf 'A release\n\n%s\n' "$L_TOKEN" > "$TAGMSG"; "$GIT" tag -a -F "$TAGMSG" s19 origin/dev
verdict "refused:an access value" "$(push_result origin refs/tags/s19)" "S19 an annotated tag with an access value in its message"
printf 'A release\n\nCo-Authored-By: Somebody <somebody@example.org>\n' > "$TAGMSG"; "$GIT" tag -a -F "$TAGMSG" s20 origin/dev
verdict "refused:a trailer" "$(push_result origin refs/tags/s20)" "S20 an annotated tag with an attribution trailer in its message"
BLOB="$(printf '%s\n' "$L_TOKEN" | "$GIT" hash-object -w --stdin)"
TREE="$(printf '100644 blob %s\tvalue.txt\n' "$BLOB" | "$GIT" mktree)"
"$GIT" tag -a -m "A tree" s21 "$TREE"
verdict "refused:not a commit" "$(push_result origin refs/tags/s21)" "S21 an annotated tag on a tree"
"$GIT" tag -a -m "A blob" s22 "$BLOB"
verdict "refused:not a commit" "$(push_result origin refs/tags/s22)" "S22 an annotated tag on a blob"
"$GIT" tag s23 "$BLOB"
verdict "refused:not a commit" "$(push_result origin refs/tags/s23)" "S23 a light tag on a blob"
"$GIT" tag s24 "$TREE"
verdict "refused:not a commit" "$(push_result origin refs/tags/s24)" "S24 a light tag on a tree"
"$GIT" tag -a -m "Inner" s25-inner "$TREE"; "$GIT" tag -a -m "Outer" s25 s25-inner
verdict "refused:not a commit" "$(push_result origin refs/tags/s25)" "S25 an annotated tag on an annotated tag on a tree"
"$GIT" tag -a -m "A clean release" s26 origin/dev
verdict accepted "$(push_result origin refs/tags/s26)" "S26 an annotated tag with a clean message on a known commit"
verdict accepted "$(push_result origin refs/tags/s26:refs/tags/s27)" "S27 a tag object the server holds, under a new name"
}

part_objects() {
# S28, S29: the message of a new commit meets the patterns of access values;
# the word alone is no value.
fresh; add_line docs/s28.md "a line" "$(printf 'Add a line\n\n%s' "$L_TOKEN")"; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S28 an access value in the message of a commit"
fresh; add_line docs/s29.md "a line" "Rotate the token of the service"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S29 the word token without a value in the message of a commit"

# S30 to S35: the access values are read in the whole raw object, its
# headers too, not only in its message. The attribution trailers stay a rule
# of the message.
fresh
S30="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add a commit with a note" "x-note $L_TOKEN" "$("$GIT" rev-parse HEAD)")"
[ -n "$S30" ] || { echo "not measured: the commit of S30 cannot be written"; exit 2; }
"$GIT" reset -q --hard "$S30"; note green
verdict 1 "$("$GIT" cat-file commit HEAD | grep -c '^x-note ')" "S30 the lever: the object carries the header"
verdict 0 "$("$GIT" log -1 --format=%B HEAD | grep -c 'x-note')" "S30 the lever: its message does not"
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S30 an access value in a header of a new commit"
verdict named "$(detail "header x-note")" "S30 the refusal names the header, not the value"
verdict 1 "$(grep -c "header x-note *$" "$WORK/out")" "S30 the refusal gives the name of the header alone"

fresh
S31="$(raw_tag s31 "$("$GIT" rev-parse origin/dev)" "A release" "x-note $L_TOKEN")"
[ -n "$S31" ] || { echo "not measured: the tag of S31 cannot be written"; exit 2; }
"$GIT" update-ref refs/tags/s31 "$S31"
verdict "refused:an access value" "$(push_result origin refs/tags/s31)" "S31 an access value in a header of a new annotated tag"
verdict named "$(detail "header x-note")" "S31 the refusal names the header, not the value"

# S32: a merge commit carries the tag it merged in a mergetag header, one
# line of the tag per line of the header, so its message lies in the header.
fresh; add_line docs/s32.md "a side line" "Add a side line"; SIDE="$("$GIT" rev-parse HEAD)"
"$GIT" reset -q --hard origin/dev
EMBEDDED="$(printf 'object %s\ntype commit\ntag s32\ntagger %s <%s> %s +0000\n\nA release\n%s' \
    "$SIDE" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$(date +%s)" "$L_TOKEN" | sed '1s/^/mergetag /; 2,$s/^/ /')"
S32="$(raw_commit "$("$GIT" rev-parse "$SIDE^{tree}")" "Merge the side" "$EMBEDDED" "$("$GIT" rev-parse HEAD)" "$SIDE")"
[ -n "$S32" ] || { echo "not measured: the commit of S32 cannot be written"; exit 2; }
"$GIT" reset -q --hard "$S32"; note green
verdict 0 "$("$GIT" log -1 --format=%B HEAD | grep -c 'api_key')" "S32 the lever: the merged tag is not in the message"
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S32 an access value in the tag a merge commit carries"

# S33, S34: headers of their own pass when they carry no value, a long block
# without quotes as a signature carries it among them; a header named like
# a trailer is no trailer.
B64="$(printf 'QUJD%.0s' $(seq 16))"
fresh
S33="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add a commit with notes" "$(printf 'x-note harmless\nx-sig %s\n %s' "$B64" "$B64")" "$("$GIT" rev-parse HEAD)")"
"$GIT" reset -q --hard "$S33"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S33 headers of their own without a value"
fresh
S34="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add a commit with a named header" "co-authored-by Somebody <somebody@example.org>" "$("$GIT" rev-parse HEAD)")"
"$GIT" reset -q --hard "$S34"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S34 a header named like a trailer is no trailer"

# S35: every message of a chain of tags is read, not only the outer one.
fresh
TAGMSG="$WORK/tagmsg"
printf 'An inner release\n\n%s\n' "$L_TOKEN" > "$TAGMSG"; "$GIT" tag -a -F "$TAGMSG" s35-inner origin/dev
"$GIT" tag -a -m "A clean release" s35 s35-inner 2>/dev/null
"$GIT" --git-dir="$ORIGIN" cat-file -e "$("$GIT" rev-parse s35-inner)" 2>/dev/null && got=known || got=absent
verdict absent "$got" "S35 the lever: the server does not hold the inner tag"
verdict "refused:an access value" "$(push_result origin refs/tags/s35)" "S35 an access value in the message of an inner tag"
}

part_headers() {
# S36 to S40: the patterns read the whole header line, its name too, since
# every pattern begins with its key word. A name that is no plain name is
# given by its number, so a value inside the name never shows. The added
# header is the fifth: tree, parent, author and committer come first.
header_case() {
    local case="$1" line="$2" what="$3"
    fresh
    local commit
    commit="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add a commit with a header" "$line" "$("$GIT" rev-parse HEAD)")"
    [ -n "$commit" ] || { echo "not measured: the commit of $case cannot be written"; exit 2; }
    "$GIT" reset -q --hard "$commit"; note green
    verdict 1 "$("$GIT" cat-file commit HEAD | grep -cF -e "$line")" "$case the lever: the object carries the header"
    if "$GIT" fsck --no-progress > /dev/null 2>&1; then got=green; else got=red; fi
    verdict green "$got" "$case the lever: fsck takes the object"
    verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "$case $what"
    verdict named "$(detail "header 5")" "$case the refusal gives the header by its number, not the value"
}
header_case S36 "$L_TOKEN" "an access value in a header whose name is the key word"
header_case S37 "$(printf 'api_key="%s"' "$TOKVAL")" "an access value in a header that is all name"
header_case S38 "$(printf '%s: Bearer %s' authorization "$TOKVAL")" "an authorization value in a header"
header_case S39 "$(printf 'password: "%s"' "$TOKVAL")" "a password in a header"

fresh
S40="$(raw_tag s40 "$("$GIT" rev-parse origin/dev)" "A release" "$(printf 'api_key="%s"' "$TOKVAL")")"
[ -n "$S40" ] || { echo "not measured: the tag of S40 cannot be written"; exit 2; }
"$GIT" update-ref refs/tags/s40 "$S40"
verdict "refused:an access value" "$(push_result origin refs/tags/s40)" "S40 an access value in a header of a tag that is all name"
verdict named "$(detail "s40 header 5")" "S40 the refusal gives the header by its number, not the value"

# S41: a name of plain form that meets a pattern itself is given by its
# number too. No pattern of muster.txt meets a bare word, so the witness
# brings a pattern of its own for this one case and puts back the file the
# gate held before.
fresh
S41="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add a commit with a probe header" "zz-probe harmless" "$("$GIT" rev-parse HEAD)")"
[ -n "$S41" ] || { echo "not measured: the commit of S41 cannot be written"; exit 2; }
"$GIT" reset -q --hard "$S41"; note green
cp "$ORIGIN/hooks/pre-receive.muster" "$WORK/muster.saved" || { echo "not measured: the patterns cannot be saved"; exit 2; }
{ cat "$WORK/muster.saved"; echo "access zz-probe"; } > "$ORIGIN/hooks/pre-receive.muster"
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S41 a header name of plain form that meets a pattern"
if grep -qF "header 5" "$WORK/out" && ! grep -qF "zz-probe" "$WORK/out"; then got=numbered; else got="not numbered"; fi
verdict numbered "$got" "S41 the refusal gives that header by its number, not its name"
cp "$WORK/muster.saved" "$ORIGIN/hooks/pre-receive.muster"
cmp -s "$WORK/muster.saved" "$ORIGIN/hooks/pre-receive.muster" \
    || { echo "not measured: the patterns were not put back"; exit 2; }
# The lever is a commit of its own, so it is new whatever came of the case.
fresh
S41B="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add another commit with a probe header" "zz-probe harmless" "$("$GIT" rev-parse HEAD)")"
[ -n "$S41B" ] || { echo "not measured: the lever commit of S41 cannot be written"; exit 2; }
"$GIT" reset -q --hard "$S41B"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S41 the lever: with the patterns the gate held before, the same header goes through"
}

# S54: every line and every path of the table (tests/pattern_cases.py) goes the
# way it says, through both gates, all of them in one push. With a word behind
# it the part asks the gate alone.
part_table() {
    local round want path short head
    declare -A rules=() gate=() heads=()
    fresh; "$GIT" checkout -q -b table
    python3 -I "$SOURCE/tests/pattern_cases.py" "$WORK/table" > "$WORK/rows" && [ -s "$WORK/rows" ] \
        || { echo "not measured: the table cannot be read"; exit 2; }
    for round in $(cut -f1 "$WORK/rows" | sort -un); do
        cp -r "$WORK/table/$round/." . && "$GIT" add -A -f && "$GIT" commit -q -m "Add a round of the table" || exit 2
        heads["$("$GIT" rev-parse HEAD)"]=$round
        [ -z "${1:-}" ] || continue
        python3 -I "$HAKEN/rules.py" commit HEAD > /dev/null 2> "$WORK/said"
        while IFS= read -r path; do rules["$round $path"]=refused; done \
            < <(sed -n 's/^refused: an access value: \(.*\):[0-9]*$/\1/p; s/^refused: a file that is never committed: //p' "$WORK/said")
        grep -v '^refused: an access value: \|^refused: a file that is never committed: ' "$WORK/said" && { echo "not measured: another reason in the table"; exit 2; }
    done
    note green
    push_result origin table refs/notes/lauf > /dev/null
    while read -r short path; do
        head="$("$GIT" rev-parse "$short")"; gate["${heads["$head"]} $path"]=refused
    done < <(sed -n 's/.*tor: refused: an access value: //p; s/.*tor: refused: a file that is never committed: //p' "$WORK/out" | sed 's/ *$//')
    while IFS=$'\t' read -r round want path; do
        [ -n "${1:-}" ] || verdict "$want" "${rules["$round $path"]:-accepted}" "S54${1:-} rules.py: $path in round $round"
        verdict "$want" "${gate["$round $path"]:-accepted}" "S54${1:-} the gate: $path in round $round"
    done < "$WORK/rows"
}

part_files() {
# S42: a renamed file is read against its source, and as a new file when its
# kind changes. The page carried a value before the gate was there.
moved() {
    local want="$1" to="$2" line="$3" name="$4" from="${5:-docs/older.txt}" branch="moved-$cases"
    fresh; "$GIT" checkout -q -b "$branch"
    "$GIT" mv "$from" "$to"
    [ -z "$line" ] || printf '%s\n' "$line" >> "$to"
    "$GIT" add -A && "$GIT" commit -q -m "Move a page"; note green
    verdict R "$("$GIT" diff --name-status -M HEAD~ HEAD | cut -c1)" "S42 the lever: git sees $name as a rename"
    verdict "$want" "$(push_result origin "$branch" refs/notes/lauf)" "S42 $name"
    verdict "${want%%:*}" "$(rules_verdict)" "S42 rules.py: $name"
    "$GIT" checkout -q dev
}
moved accepted docs/moved.txt "" "a page that only moved"
moved accepted docs/moved.txt "a clean line" "a page that moved and gained a clean line"
moved "refused:an access value" docs/moved.txt "$L_AUTH" "a page that moved and gained a value"
moved "refused:an access value" docs/moved.cfg "" "a page that moved to another kind"
moved "refused:an access value" docs/Dockerfile "" "a page without an ending that became a Dockerfile" docs/older

# S43: what cannot be read is not clean. A NUL byte hides what stands behind
# it from the tools here, and an attribute of the same push could ask git to
# show no difference at all.
bytes() {
    local want="$1" clone="$2" name="$3" branch="bytes-$cases"
    fresh; "$GIT" checkout -q -b "$branch"
    printf "$4" > docs/bytes.txt
    [ -z "${5:-}" ] || printf '%s\n' "$5" > .gitattributes
    "$GIT" add -A && "$GIT" commit -q -m "Add a page"; note green
    verdict "$want" "$(push_result origin "$branch" refs/notes/lauf)" "S43 $name"
    verdict "$clone" "$(rules_verdict)" "S43 rules.py: $name"
    "$GIT" checkout -q dev
}
bytes "refused:not readable" refused "a page with a NUL byte" "a\\0b\n$L_TOKEN\n"
bytes "refused:not readable" refused "a NUL byte far behind the start" "$(printf 'x%.0s' $(seq 9000))\n\\0$L_TOKEN\n"
bytes "refused:an access value" refused "an attribute that hides the difference" "$L_TOKEN\n" "docs/bytes.txt -diff"
bytes "refused:an access value" refused "a value behind bytes that are no UTF-8" "\\374 $L_TOKEN\n"
fresh; printf 'a\0b\n' > docs/gone.txt; "$GIT" add -A; "$GIT" commit -q -m "Add a page"
verdict refused "$(rules_verdict)" "S43 the lever: the page about to go holds a NUL byte"
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" HEAD:refs/heads/with-nul
"$GIT" rm -q docs/gone.txt; "$GIT" commit -q -m "Drop the page"; note green
verdict accepted "$(push_result origin HEAD:refs/heads/with-nul refs/notes/lauf)" "S43 the commit that drops such a page"
# Only what a commit adds is read, not what it takes away.
fresh; printf 'one\n%s\ntwo\n' "$L_TOKEN" > docs/value.txt; "$GIT" add -A; "$GIT" commit -q -m "Add a page"
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" HEAD:refs/heads/with-value
printf 'one\ntwo\n' > docs/value.txt; "$GIT" commit -q -a -m "Take the line out"; note green
verdict accepted "$(push_result origin HEAD:refs/heads/with-value refs/notes/lauf)" "S43 the commit that takes a value out"
verdict accepted "$(rules_verdict)" "S43 rules.py: the commit that takes a value out"
"$GIT" checkout -q -f dev
}

part_notes() {
# S45: all that makes a note green stands on one line of it.
fresh; add_line docs/s45.md "a line whose note mixes two runs"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=3 tree=$("$GIT" rev-parse "HEAD^^{tree}")
kind=final result=red cases=3 tree=$("$GIT" rev-parse "HEAD^{tree}")" HEAD
verdict "refused:no note of a green run" "$(push_result origin dev refs/notes/lauf)" "S45 a green line for another tree beside a red one for this"
note green; "$GIT" notes --ref=lauf append -m "kind=final result=red cases=3 tree=other" HEAD
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S45 a green line for this tree beside a red one for another"

# With many notes git keeps them in folders named after the first digits.
fresh; add_line docs/s45.md "a line whose note lies in a folder"; note green; S45="$("$GIT" rev-parse HEAD)"
inner="$(printf '100644 blob %s\t%s\n' "$("$GIT" notes --ref=lauf list "$S45")" "${S45:2}" | "$GIT" mktree)"
outer="$(printf '040000 tree %s\t%s\n' "$inner" "${S45:0:2}" | "$GIT" mktree)"
"$GIT" update-ref refs/notes/lauf "$("$GIT" commit-tree -p refs/notes/lauf -m "Notes in folders" "$outer")"
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S45 a note in a folder of the notes"

# A note the server already holds counts for a branch that comes after it.
fresh; add_line docs/s45.md "a line whose note went ahead"; note green
"$GIT" push -q --no-verify origin refs/notes/lauf 2>/dev/null
verdict accepted "$(push_result origin dev)" "S45 a branch whose note the server already holds"

# S46: a pattern the tools cannot read finds nothing, so no push goes through.
fresh; add_line docs/s46.md "a clean line"; note green
cp "$ORIGIN/hooks/pre-receive.muster" "$WORK/muster.whole"
cp "$TRACKED" "$WORK/tracked.whole"
for broken in "access (token" "except docs/s46.md (token"; do
    { cat "$WORK/muster.whole"; echo "$broken"; } > "$ORIGIN/hooks/pre-receive.muster"
    verdict "refused:no patterns" "$(push_result origin dev refs/notes/lauf)" "S46 the gate with a pattern nobody can read: ${broken%% *}"
    { cat "$WORK/tracked.whole"; echo "$broken"; } > "$TRACKED"
    verdict refused "$(rules_reason "cannot be read")" "S46 rules.py with a pattern nobody can read: ${broken%% *}"
done
# Each fault of the file ends the gate at once, with the one reason that fits.
faulty() {
    local reason="$1" name="$2"
    push_result origin dev refs/notes/lauf > /dev/null
    verdict "1 no patterns" "$(grep -c "tor: refused: " "$WORK/out") $(grep -qF "tor: refused: no patterns: $reason" "$WORK/out" && echo "no patterns")" "S46 the gate names the fault: $name"
}
INSTALLED_AT="hooks/pre-receive.muster"
rm -f "$ORIGIN/$INSTALLED_AT"; faulty "$INSTALLED_AT is missing or holds no access pattern" "no file"
grep -v '^access ' "$WORK/muster.whole" > "$ORIGIN/$INSTALLED_AT"; faulty "$INSTALLED_AT is missing or holds no access pattern" "no access pattern"
grep -v '^never ' "$WORK/muster.whole" > "$ORIGIN/$INSTALLED_AT"; faulty "$INSTALLED_AT names no file that is never committed" "no file that is never committed"
{ cat "$WORK/muster.whole"; echo "axess token"; } > "$ORIGIN/$INSTALLED_AT"; faulty "a line of unknown kind in $INSTALLED_AT" "a kind nobody knows"
{ cat "$WORK/muster.whole"; echo "access (token"; } > "$ORIGIN/$INSTALLED_AT"; faulty "an access pattern in $INSTALLED_AT cannot be read" "a broken access pattern"
{ cat "$WORK/muster.whole"; echo "never (token"; } > "$ORIGIN/$INSTALLED_AT"; faulty "a pattern of files in $INSTALLED_AT cannot be read" "a broken pattern of files"
{ cat "$WORK/muster.whole"; echo "except docs/s46.md (token"; } > "$ORIGIN/$INSTALLED_AT"; faulty "an exception in $INSTALLED_AT cannot be read" "a broken exception"
# The last line counts without a line end, and a backslash is part of a pattern.
{ cat "$WORK/muster.whole"; printf 'access zeuge\\[x'; } > "$ORIGIN/$INSTALLED_AT"
fresh; add_line docs/s46.md 'zeuge[x'; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S46 a pattern with a backslash on a last line without an end"
cp "$WORK/muster.whole" "$ORIGIN/hooks/pre-receive.muster"; cp "$WORK/tracked.whole" "$TRACKED"
}

part_tools() {
# S47: every step whose tool fails refuses the push. The gate is called
# directly, with the objects of the clone beside those of the server and with
# one tool that fails when its arguments hold a given text. The first call has
# no broken tool and passes, so every refusal below comes from the tool.
printf 'one\n' > docs/s47.md; "$GIT" add -A
"$GIT" commit -q -m "Add a page"; add_line src/contract.rs "$L_DIGEST" "Hold the contract to its digest"; note green
verdict accepted "$(gate_alone)" "S47 the lever: with whole tools the push goes through"
for BREAK in 'git for-each-ref*' 'git rev-list*' 'git rev-parse --is-shallow*' 'sed */^author*' 'sed */^committer*' 'sed 1,/*' 'git cat-file commit*' 'git cat-file blob*:docs*' \
    'git cat-file blob*:src*' 'git *--name-status*' 'git *--text*' 'git ls-tree*' 'awk */^@@/*' 'awk *header-names*' 'tr *' 'wc *' \
    'grep *access*/lines' 'grep *access*/message' 'grep *access*/header.*' 'grep *co-authored-by*' 'grep -vxE*lines' 'mv *' 'cat '; do
    verdict refused "$(gate_alone)" "S47 a failing tool: $BREAK"
done
BREAK=none
"$GIT" tag -a -m "A release" s47 HEAD; checked
tag_alone() {
    printf '%s %s refs/tags/s47\n0 %s refs/notes/lauf\n0 %s refs/notes/documents\n' 0 \
        "$("$GIT" rev-parse s47)" "$("$GIT" rev-parse refs/notes/lauf)" "$("$GIT" rev-parse refs/notes/documents)" \
        | PATH="$WORK/broken:$PATH" GIT_DIR="$ORIGIN" GIT_ALTERNATE_OBJECT_DIRECTORIES="$REPO/.git/objects" \
          "$ORIGIN/hooks/pre-receive" > "$WORK/out" 2>&1
    if [ $? -eq 0 ]; then echo accepted; elif grep -q "tor: refused: " "$WORK/out"; then echo refused; else echo "unknown"; fi
}
verdict accepted "$(tag_alone)" "S47 the lever: with whole tools the tag goes through"
for BREAK in 'git cat-file tag*' 'sed *tagger*' 'sed *1,/*' 'sed *object*' 'git cat-file -t*'; do
    verdict refused "$(tag_alone)" "S47 a failing tool under a tag: $BREAK"
done
BREAK=none
}

part_answers() {
# S44: a message git shows only up to a NUL byte. The server of the witnesses
# refuses such a commit before the gate sees it, so the gate is called directly.
fresh
S44="$(printf 'tree %s\nparent %s\nauthor %s <%s> %s +0000\ncommitter %s <%s> %s +0000\n\nAdd a line\0\n%s\n' \
    "$("$GIT" rev-parse "HEAD^{tree}")" "$("$GIT" rev-parse HEAD)" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$(date +%s)" \
    "$AUTHOR_NAME" "$AUTHOR_MAIL" "$(date +%s)" "$L_TOKEN" | "$GIT" hash-object -t commit -w --stdin --literally)"
[ -n "$S44" ] || { echo "not measured: the commit of S44 cannot be written"; exit 2; }
"$GIT" reset -q --hard "$S44"; note green
verdict 0 "$("$GIT" log -1 --format=%B HEAD | grep -c api_key)" "S44 the lever: git does not show what stands behind it"
got="$(gate_alone)"
grep -q "tor: refused: not readable" "$WORK/out" && got="$got:not readable"
verdict "refused:not readable" "$got" "S44 a commit with a NUL byte in its message"
verdict refused "$(rules_verdict)" "S44 rules.py: a commit with a NUL byte in its message"

# S48: a call without a ref checks nothing and says so. The last line of the
# updates counts without its line end as well (S47 leaves it out).
got="$(GIT_DIR="$ORIGIN" "$ORIGIN/hooks/pre-receive" 2>&1 < /dev/null)" && got="accepted: $got"
case "$got" in "tor: refused: not measurable"*) got="refused:not measurable" ;; esac
verdict "refused:not measurable" "$got" "S48 a call without any ref"

# S50: each of these is caught by one check alone, so the reason is asked too.
fresh; old="$("$GIT" rev-parse origin/dev)"
add_line docs/s50.md "a clean line"; note green
S50="$old $("$GIT" rev-parse HEAD) refs/heads/dev
0 $("$GIT" rev-parse refs/notes/lauf) refs/notes/lauf"
verdict accepted "$(direct "$S50")" "S50 the lever: with whole tools the push goes through"
BREAK_WITH=0
BREAK='awk *header-names*'; verdict "refused:not measurable" "$(direct "$S50")" "S50 a tool that says nothing about the headers and ends well"
BREAK_WITH=2
BREAK='awk *"parent"*'
case "$(direct "$S50")" in refused:*"not measurable"*) got=named ;; *) got="not named" ;; esac
verdict named "$got" "S50 the first parent cannot be read"
BREAK=none
"$GIT" tag -a -m "A release" s50 origin/dev
verdict accepted "$(direct "0 $("$GIT" rev-parse s50) refs/tags/s50")" "S50 the lever: with whole tools the tag goes through"
BREAK='git cat-file -t *[0-9a-f]'; verdict "refused:not measurable" "$(direct "0 $("$GIT" rev-parse s50) refs/tags/s50")" "S50 the kind of a tag cannot be read"
BREAK=none
verdict "refused:not measurable" "$(direct "0 $(printf '1%.0s' $(seq 40)) refs/tags/nowhere")" "S50 a tag on nothing"
# The tag points at a commit the server holds, so no step of a commit fails in
# its place.
for BREAK in 'sed 1,/*' 'sed *object*' 'git cat-file tag*'; do
    verdict "refused:not measurable" "$(direct "0 $("$GIT" rev-parse s50) refs/tags/s50")" "S50 a failing tool under a tag alone: $BREAK"
done
BREAK='sed /^$/q*'; verdict "refused:not measurable" "$(direct "$S50")" "S50 the headers cannot be cut off"
BREAK=none
# A tag object the server holds is not read again under another name.
"$GIT" -c user.name=somebody tag -a -m "A release" old-tag origin/dev
verdict "refused:the tagger" "$(direct "0 $("$GIT" rev-parse old-tag) refs/tags/old-tag")" "S50 the lever: the tag is by somebody else"
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" refs/tags/old-tag:refs/tags/old-tag
verdict accepted "$(direct "0 $("$GIT" rev-parse old-tag) refs/tags/another-name")" "S50 a tag object the server holds, under another name"
verdict accepted "$(direct "$("$GIT" rev-parse old-tag) $(printf '0%.0s' $(seq 40)) refs/tags/old-tag")" "S50 a tag that goes"
"$GIT" --git-dir="$ORIGIN" update-ref -d refs/tags/old-tag; "$GIT" tag -d old-tag > /dev/null
# What the caller sets for git moves no answer, and nothing stays behind.
fresh; add_line docs/s50.md "a clean line"; note green; checked; CLEAN="$(with_notes "$old $("$GIT" rev-parse HEAD) refs/heads/main")"
mkdir "$WORK/left"
for name in GIT_LITERAL_PATHSPECS GIT_GLOB_PATHSPECS GIT_NOGLOB_PATHSPECS GIT_ICASE_PATHSPECS GIT_SHALLOW_FILE GIT_REPLACE_REF_BASE \
    GIT_DIFF_OPTS GIT_EXTERNAL_DIFF GIT_ATTR_SOURCE; do
    verdict accepted "$(export "$name=1" TMPDIR="$WORK/left"; direct "$CLEAN")" "S50 a clean page while the caller sets $name"
done
verdict "" "$(ls -A "$WORK/left")" "S50 the gate leaves nothing in the temporary folder"
# A commit only a tag of the server reaches is not new on a branch.
fresh; add_line docs/s50.txt "$L_TOKEN"; note green; HELD="$("$GIT" rev-parse HEAD)"
HELD="0 $HELD refs/heads/from-a-tag
0 $("$GIT" rev-parse refs/notes/lauf) refs/notes/lauf"
verdict "refused:an access value" "$(direct "$HELD")" "S50 the lever: the commit is new"
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" HEAD:refs/tags/held
verdict accepted "$(direct "$HELD")" "S50 a branch at a commit a tag of the server holds"
"$GIT" --git-dir="$ORIGIN" update-ref -d refs/tags/held; fresh
NUL_TAG="$(printf 'object %s\ntype commit\ntag nul\ntagger %s <%s> 1 +0000\n\nA release\0\n%s\n' "$old" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$L_TOKEN" \
    | "$GIT" hash-object -t tag -w --stdin --literally)"
[ -n "$NUL_TAG" ] || { echo "not measured: the tag of S50 cannot be written"; exit 2; }
verdict "refused:not readable" "$(direct "0 $NUL_TAG refs/tags/nul")" "S50 a tag with a NUL byte in its message"
verdict "refused:no temporary directory" "$(TMPDIR="$WORK/nowhere" direct "$S50")" "S50 no place for the files of the gate"
# A line that is no text falls out of what grep prints in a locale of UTF-8.
fresh; add_line src/contract.rs "$(printf '\374 %s' "$L_TOKEN")"; note green
S50="$old $("$GIT" rev-parse HEAD) refs/heads/dev
0 $("$GIT" rev-parse refs/notes/lauf) refs/notes/lauf"
verdict "refused:an access value" "$(LC_ALL=C.UTF-8 direct "$S50")" "S50 a value behind bytes that are no UTF-8, in a file with an exception"
# git takes a path that starts with a colon for a pattern.
fresh; add_line ":value.txt" "$L_TOKEN"; note green
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S50 a value in a file whose name reads like a pattern"
verdict refused "$(rules_verdict)" "S50 rules.py: a value in a file whose name reads like a pattern"
}

part_stored() {
# S51: the gate reads the objects the push brings, whatever else the
# repository holds that would show git something different in their place.
alone() {
    direct "$old $("$GIT" rev-parse "${1:-HEAD}") refs/heads/dev
0 $("$GIT" rev-parse refs/notes/lauf) refs/notes/lauf"
}
fresh; "$GIT" checkout -q -B main origin/main
add_line docs/s51.txt "$L_TOKEN"; S51="$("$GIT" rev-parse HEAD)"
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" "$S51:refs/pull/51/head"
STAND_IN="$("$GIT" --git-dir="$ORIGIN" -c user.name="$AUTHOR_NAME" -c user.email="$AUTHOR_MAIL" commit-tree -p "$S51~" -m "A stand in" "$S51~^{tree}")"
"$GIT" --git-dir="$ORIGIN" update-ref "refs/replace/$S51" "$STAND_IN"
verdict "refused:an access value" "$(push_result origin main)" "S51 a commit for which the server holds a replacement"
"$GIT" --git-dir="$ORIGIN" update-ref -d "refs/replace/$S51"
echo "$S51" > "$ORIGIN/info/grafts"
add_line docs/s51.md "a clean line"
verdict "refused:an access value" "$(push_result origin main)" "S51 a commit whose child the server ties elsewhere"
echo "$("$GIT" rev-parse HEAD)" > "$ORIGIN/info/grafts"
verdict "refused:an access value" "$(push_result origin main)" "S51 a parent the server leaves out"
rm -f "$ORIGIN/info/grafts"
got="$(GIT_DIFF_OPTS=--unified=30 direct "$old $S51 refs/heads/main")"
verdict "refused:an access value" "$got" "S51 the lever: the commit is refused with settings of the caller too"
"$GIT" rev-parse HEAD > "$WORK/cut"
verdict "refused:an access value" "$(GIT_SHALLOW_FILE="$WORK/cut" direct "0 $("$GIT" rev-parse HEAD) refs/heads/main")" "S51 a history the caller cuts short"
"$GIT" rev-parse HEAD~2 > "$ORIGIN/shallow"
verdict "refused:not measurable" "$(direct "0 $("$GIT" rev-parse HEAD) refs/heads/main")" "S51 a server whose own history is cut short"
rm -f "$ORIGIN/shallow"
"$GIT" --git-dir="$ORIGIN" update-ref -d refs/pull/51/head
fresh
verdict "refused:a replacement" "$(push_result origin "HEAD:refs/replace/$old")" "S51 a replacement of an object"
"$GIT" --git-dir="$ORIGIN" update-ref "refs/replace/$old" "$OLD_AUTHOR"
verdict accepted "$(push_result origin ":refs/replace/$old")" "S51 the deletion of a replacement"
S51="$(raw_commit "$("$GIT" rev-parse HEAD^{tree})" "Add a commit" "encoding UTF-7" "$("$GIT" rev-parse HEAD)")"
"$GIT" reset -q --hard "$S51"; note green
verdict "refused:not readable" "$(push_result origin dev refs/notes/lauf)" "S51 a commit whose message is in another encoding"
verdict refused "$(rules_verdict)" "S51 rules.py: a commit whose message is in another encoding"

fresh; "$GIT" update-index --add --cacheinfo "160000,$("$GIT" rev-parse HEAD),docs/other"
"$GIT" commit -q -m "Take in another repository"; note green
for lever in none all; do
    "$GIT" --git-dir="$ORIGIN" config submodule.other.path docs/other; "$GIT" --git-dir="$ORIGIN" config submodule.other.ignore "$lever"
    verdict "refused:not measurable" "$(push_result origin dev refs/notes/lauf)" "S51 the commit of another repository, server setting $lever"
done
"$GIT" --git-dir="$ORIGIN" config --remove-section submodule.other
}

part_names() {
# S52: a path is compared as a whole. Neither one with a line break, of which
# one line is an exempt file, nor one that lists files is that file.
named() {
    local want="$1" path="$2" line="$3" name="$4" branch="named-$cases"
    fresh; "$GIT" checkout -q -b "$branch"
    mkdir -p "$(dirname "$path")"; printf '%s\n' "$line" > "$path"
    "$GIT" add -A && "$GIT" commit -q -m "Add a file"; note green
    verdict "$want" "$(push_result origin "$branch" refs/notes/lauf)" "S52 $name"
    verdict "${want%%:*}" "$(rules_verdict)" "S52 rules.py: $name"
    "$GIT" checkout -q -f dev
}
named "refused:a path with a control character" "$(printf 'docs/a\ntests/data.txt')" "$L_TOKEN" "a path of two lines"
named "refused:a path with a control character" "$(printf 'docs/a\rb.md')" "a clean line" "a path with a carriage return"
named "refused:an access value" "Cargo.lock,abruf/Cargo.lock" "$L_LOCK" "a path that reads like a list of files"
named accepted "docs/märchen, zwei.md" "a clean line" "a path with an umlaut, a comma and a space"
named accepted 'docs/a\tb.md' "a clean line" "a path with a backslash"
named "refused:an access value" 'docs/c\td.md' "$L_TOKEN" "a value under a path with a backslash"
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" "+named-$((cases - 4)):refs/heads/backslash"
fresh; "$GIT" checkout -q -B backslash "named-$((cases - 4))"; verdict 1 "$("$GIT" ls-tree -r --name-only HEAD | grep -cF 'a\\tb.md')" "S52 the lever: the path with a backslash is there"
"$GIT" mv 'docs/a\tb.md' 'docs/e\tf.md'; "$GIT" commit -q -m "Rename the page"
"$GIT" rm -q 'docs/e\tf.md'; "$GIT" commit -q -m "Drop the page"; note green
verdict accepted "$(push_result origin backslash refs/notes/lauf)" "S52 a path with a backslash that is renamed and dropped"
"$GIT" checkout -q -f dev

# S53: a file no commit may carry goes away again. Which ones they are is in the
# table of the patterns.
"$GIT" --git-dir="$ORIGIN" fetch -q "$REPO" "+$(fresh; echo x > .env; "$GIT" add -A; "$GIT" commit -q -m "Add a file"; "$GIT" rev-parse HEAD):refs/heads/with-env"
"$GIT" rm -q .env; "$GIT" commit -q -m "Drop the file"; note green
verdict accepted "$(push_result origin HEAD:refs/heads/with-env refs/notes/lauf)" "S53 the commit that drops such a file"
}

part_merges() {
# S58: a commit without a parent is read whole.
fresh; "$GIT" checkout -q --orphan alone; "$GIT" rm -q -r -f --cached .; "$GIT" commit -q --allow-empty -m "Begin with nothing"; note green
verdict accepted "$(push_result origin alone refs/notes/lauf)" "S58 a first commit that holds nothing"
printf 'a clean line\n' > docs/first.md; "$GIT" add docs/first.md; "$GIT" commit -q --amend -m "Begin with a page"; note green
verdict accepted "$(push_result origin +alone:refs/heads/alone-too refs/notes/lauf)" "S58 a first commit with a clean page"
printf '%s\n' "$L_TOKEN" > docs/first.md; "$GIT" add docs/first.md; "$GIT" commit -q --amend -m "Begin with a value"; note green
verdict "refused:an access value" "$(push_result origin +alone:refs/heads/alone-three refs/notes/lauf)" "S58 a first commit with a value"
verdict refused "$(rules_verdict)" "S58 rules.py: a first commit with a value"
"$GIT" checkout -q -f dev

# S57: what a merge itself adds stands in neither of the commits it joins.
fresh; add_line docs/side.md "a side line" "Add a side line"; SIDE="$("$GIT" rev-parse HEAD)"
"$GIT" reset -q --hard origin/dev; add_line docs/main.md "a main line" "Add a main line"
"$GIT" merge -q --no-ff --no-commit "$SIDE"; "$GIT" commit -q -m "Merge the side"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S57 the lever: a merge that adds nothing"
verdict accepted "$(rules_verdict)" "S57 the lever: rules.py: a merge that adds nothing"
fresh; add_line docs/side.md "another side line" "Add a side line"; SIDE="$("$GIT" rev-parse HEAD)"
"$GIT" reset -q --hard origin/dev; add_line docs/main.md "another main line" "Add a main line"
"$GIT" merge -q --no-ff --no-commit "$SIDE"; printf '%s\n' "$L_TOKEN" >> docs/base.md; "$GIT" add -A; "$GIT" commit -q -m "Merge the side"; note green
verdict 3 "$("$GIT" rev-list --parents -1 HEAD | wc -w | tr -d ' ')" "S57 the lever: the commit joins two"
verdict "refused:an access value" "$(push_result origin dev refs/notes/lauf)" "S57 a value that comes in with the merge itself"
verdict named "$(detail "$("$GIT" rev-parse --short HEAD) docs/base.md")" "S57 the refusal names the merge"
verdict refused "$(rules_verdict)" "S57 rules.py: a value that comes in with the merge itself"
}

part_moves() {
# S55: what an exempt file or an exception let through is read anew when the
# file moves to another name.
fresh; "$GIT" checkout -q -b exempt-moves
{ printf '%s\n' "$L_TOKEN"; seq 20; } >> werkzeug/haken/test-haken.sh; "$GIT" add -A; "$GIT" commit -q -m "Fill the exempt file"; note green
verdict accepted "$(push_result origin exempt-moves refs/notes/lauf)" "S55 the lever: the exempt file may hold the line"
"$GIT" mv werkzeug/haken/test-haken.sh docs/moved.txt; "$GIT" commit -q -m "Move the file"; note green
verdict "refused:an access value" "$(push_result origin exempt-moves refs/notes/lauf)" "S55 an exempt file under another name"
verdict refused "$(rules_verdict)" "S55 rules.py: an exempt file under another name"
"$GIT" reset -q --hard HEAD~; "$GIT" push -q --no-verify origin :exempt-moves
fresh; "$GIT" checkout -q -b lock-moves
{ printf '%s\n' "$L_LOCK"; seq 20; } > Cargo.lock; "$GIT" add -A; "$GIT" commit -q -m "Pin the crates"; note green
verdict accepted "$(push_result origin lock-moves refs/notes/lauf)" "S55 the lever: the lock file may hold a checksum"
"$GIT" mv Cargo.lock docs/old.lock; "$GIT" commit -q -m "Move the lock file"; note green
verdict "refused:an access value" "$(push_result origin lock-moves refs/notes/lauf)" "S55 a lock file under another name"
verdict refused "$(rules_verdict)" "S55 rules.py: a lock file under another name"
"$GIT" checkout -q -f dev
}

part_silence() {
# S56: git that ends well and says nothing is no answer. A push of main, which
# needs no note, shows it.
fresh; add_line docs/s56.txt "$L_TOKEN"
S56="$old $("$GIT" rev-parse HEAD) refs/heads/main"
verdict "refused:an access value" "$(direct "$S56")" "S56 the lever: with whole answers the value is found"
BREAK_WITH=0
for BREAK in 'git rev-list*' 'git cat-file commit*' 'git cat-file blob*' 'git *--name-status*' 'git *--text*'; do
    verdict "refused:not measurable" "$(direct "$S56")" "S56 no answer: $BREAK"
done
BREAK=none; BREAK_WITH=2
fresh; note green
verdict accepted "$(direct "0 $old refs/heads/another-name-for-main
0 $("$GIT" rev-parse refs/notes/lauf) refs/notes/lauf")" "S56 a branch at a commit the server holds brings none"
"$GIT" commit -q --allow-empty -m "A commit that changes nothing"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S56 a commit without a change"
fresh; : > docs/empty.md; "$GIT" add -A; "$GIT" commit -q -m "Add an empty page"; chmod 755 docs/base.md; "$GIT" commit -qam "Change a mode"; note green
verdict accepted "$(push_result origin dev refs/notes/lauf)" "S56 an empty file and a change of mode"
}

part_documents() {
# S57: main and a new tag take a commit only when every document of the
# register was checked as it stands there, and no code changed after it was read.
local LAUF=refs/notes/lauf DOCS=refs/notes/documents READ line got zero file text
zero="$(printf '0%.0s' $(seq 40))"
fresh; add_line src/one.rs "// code" "Add code"; READ="$("$GIT" rev-parse HEAD)"
add_line docs/base.md "a corrected line" "Correct a page"; note green; checked HEAD "$READ" "$("$GIT" rev-parse "$READ^")"
S57="$old $("$GIT" rev-parse HEAD) refs/heads/main"
verdict accepted "$(direct "$(with_notes "$S57")")" "S57 the lever: all is checked, and only a document changed after the code was read"
verdict accepted "$(direct "$(with_notes "0 $("$GIT" rev-parse HEAD) refs/tags/light")")" "S57 a light tag on it"
"$GIT" tag -a -m "A release" s57 HEAD; "$GIT" tag -a -m "A release" s57-outer s57
verdict accepted "$(direct "$(with_notes "0 $("$GIT" rev-parse s57-outer) refs/tags/s57-outer")")" "S57 a tag on a tag on it"
verdict "refused:no note of checked documents" "$(direct "$S57
0 $("$GIT" rev-parse $LAUF) $LAUF")" "S57 main without the note"
verdict "refused:no note of checked documents" "$(direct "0 $("$GIT" rev-parse s57-outer) refs/tags/s57-outer
0 $("$GIT" rev-parse $LAUF) $LAUF")" "S57 a tag without the note"
verdict "refused:no note of checked documents" "$(direct "$S57
0 $("$GIT" rev-parse $LAUF) $LAUF
1 $zero $DOCS")" "S57 a push that takes the notes away"
verdict "refused:no note of a green run" "$(direct "$S57
0 $("$GIT" rev-parse $DOCS) $DOCS")" "S57 main without the note of a green run"
verdict accepted "$(direct "$old $("$GIT" rev-parse HEAD) refs/heads/dev
0 $("$GIT" rev-parse $LAUF) $LAUF")" "S57 dev without the note"
verdict accepted "$(direct "0 $("$GIT" rev-parse HEAD) refs/heads/another
0 $("$GIT" rev-parse $LAUF) $LAUF")" "S57 another branch without the note"
# Every step whose tool fails, and every one that ends well and says nothing.
for BREAK in 'git ls-tree*' 'git cat-file blob*:docs/documents.txt' "git cat-file blob $("$GIT" rev-parse $DOCS)*" 'git rev-parse *:docs/base.md' 'git rev-parse *:third' \
    'git diff-tree *--name-only*' 'git merge-base*' 'git cat-file -t*' 'tr *' 'grep *entries*' 'grep *note-lines*'; do
    got="$(direct "$(with_notes "$S57")")"; case "$got" in refused:?*) got=refused ;; esac
    verdict refused "$got" "S57 a failing tool: $BREAK"
done
BREAK_WITH=0
for BREAK in 'git cat-file blob*:docs/documents.txt' "git cat-file blob $("$GIT" rev-parse $DOCS)*" 'git rev-parse *:docs/base.md' 'git cat-file -t*' 'git diff-tree *--name-only*'; do
    got="$(direct "$(with_notes "$S57")")"; case "$got" in refused:?*) got=refused ;; esac
    verdict refused "$got" "S57 no answer: $BREAK"
done
BREAK=none; BREAK_WITH=2

# Each fault of a note, with its reason and what it is about.
WHOLE="$("$GIT" notes --ref=documents show HEAD)"
told() { # told <reason> <detail> <name>
    got="$(direct "$(with_notes "$S57")")"
    grep -qF -e "$2" "$WORK/out" || got="$got, and not about $2"
    verdict "refused:$1" "$got" "S57 $3"
}
faulty_note() { doc_note HEAD "$3"; told "$1" "$2" "$4"; }
edited() { printf '%s\n' "$WHOLE" | sed "$1"; }
other="$(printf '3%.0s' $(seq 40))"
faulty_note "a document nobody checked" docs/base.md "$(edited '/docs.base/d')" "a document the note leaves out"
faulty_note "a document nobody checked" third/ "$(edited '/third/d')" "a folder the note leaves out"
faulty_note "a document nobody checked" docs/documents.txt "$(edited '/documents.txt/d')" "the register itself left out"
faulty_note "a document nobody checked" docs/base.md "$(edited "/docs.base/s/^[0-9a-f]*/$other/")" "a document in another form"
faulty_note "the note of the documents" docs/base.md "$WHOLE
$(edited '/docs.base/!d')" "a document named twice"
faulty_note "the note of the documents" docs/base.md "$WHOLE
$(edited "/docs.base/!d; s/^[0-9a-f]*/$other/")" "a document named twice, once in another form"
faulty_note "the note of the documents" src/one.rs "$WHOLE
$("$GIT" rev-parse HEAD:src/one.rs) holds src/one.rs" "something the register does not name"
faulty_note "the note of the documents" "a line of another form" "$(edited '/docs.base/s/ holds / fine /')" "a verdict nobody knows"
faulty_note "the note of the documents" "a line of another form" "$WHOLE
and a word on top" "a line of another form"
faulty_note "the note of the documents" "a line of another form" "$(edited '/docs.base/s/^.//')" "a sum that is too short"
faulty_note "the note of the documents" "read" "$(edited 1d)" "no commit up to which the code was read"
faulty_note "the note of the documents" "read" "$(edited '1s/=.*/=main/')" "a name in the place of that commit"
faulty_note "the note of the documents" "read" "$(edited "1s/=.*/=$other/")" "a commit nobody has"
faulty_note "the note of the documents" "read" "$(edited "1s/=.*/=$("$GIT" rev-parse "HEAD^{tree}")/")" "a tree in the place of that commit"
faulty_note "the note of the documents" "since" "$(edited 2d)" "no word on the last check"
faulty_note "the note of the documents" "since" "$(edited "2s/=.*/=$("$GIT" rev-parse HEAD)/")" "a last check that comes after the reading"
faulty_note "the note of the documents" "since" "$(edited "2s/=.*/=$other/")" "a last check nobody has"
side="$("$GIT" commit-tree -p "$old" -m "Beside it" "HEAD^{tree}")"
faulty_note "the note of the documents" "read" "$(edited "1s/=.*/=$side/")" "code that was read on another line"
blob="$(printf '%s\n\0\n' "$WHOLE" | "$GIT" hash-object -w --stdin)"
"$GIT" notes --ref=documents add -f -C "$blob" HEAD 2> /dev/null
told "not readable" "$("$GIT" rev-parse --short HEAD)" "a note with a NUL byte"
doc_note HEAD "$(edited 's/ holds docs/ corrected docs/')"
verdict accepted "$(direct "$(with_notes "$S57")")" "S57 a document that was corrected and checked"

# With many notes git keeps them in folders.
doc_note HEAD "$WHOLE"; line="$("$GIT" rev-parse HEAD)"
inner="$(printf '100644 blob %s\t%s\n' "$("$GIT" notes --ref=documents list "$line")" "${line:2}" | "$GIT" mktree)"
outer="$(printf '040000 tree %s\t%s\n' "$inner" "${line:0:2}" | "$GIT" mktree)"
"$GIT" update-ref $DOCS "$("$GIT" commit-tree -p $DOCS -m "Notes in folders" "$outer")"
verdict accepted "$(direct "$(with_notes "$S57")")" "S57 a note in a folder of the notes"

# What changes after the check, on a commit of its own that takes the old note along.
later() { # later <reason> <detail> <name>: the commit as it stands, with a note that fits its documents
    "$GIT" add -A; "$GIT" commit -q -m "A later change"; note green; checked HEAD "$READ"
    S57="$old $("$GIT" rev-parse HEAD) refs/heads/main"; told "$1" "$2" "$3"; "$GIT" reset -q --hard "$line"
}
"$GIT" rm -q --cached docs/older.txt; rm docs/older.txt; later "changed after it was read" docs/older.txt "a page outside the register that goes"
echo "// more" >> src/one.rs; later "changed after it was read" src/one.rs "code changed after it was read"
echo "// new" > src/two.rs; later "changed after it was read" src/two.rs "code added after it was read"
"$GIT" mv src/one.rs src/moved.rs; later "changed after it was read" src/moved.rs "code moved after it was read"
"$GIT" mv src/one.rs third/one.rs; later "changed after it was read" src/one.rs "code moved into a folder of documents"
"$GIT" rm -q src/one.rs; later "changed after it was read" src/one.rs "code taken away after it was read"
chmod 755 src/one.rs; later "changed after it was read" src/one.rs "code whose mode changed after it was read"
echo "user docs/older.txt" >> docs/documents.txt; later "changed after it was read" docs/documents.txt "the register changed after the code was read"
echo "user docs/gone.md" >> docs/documents.txt; "$GIT" commit -qam "Name a page that is not there"; READ="$("$GIT" rev-parse HEAD)"
echo "a line" >> docs/base.md; later "the register of documents" docs/gone.md "a register that names a page nobody has"
"$GIT" checkout -q -f "$line"; READ="$line"
for text in "" "# nothing here" "nice docs/base.md" "$("$GIT" show HEAD:docs/documents.txt)
user docs/base.md" "user docs/base.md" "$("$GIT" show HEAD:docs/documents.txt)
user third"; do
    printf '%s\n' "$text" > docs/documents.txt; "$GIT" commit -qam "Another register"; READ="$("$GIT" rev-parse HEAD)"
    note green; checked HEAD; S57="$old $READ refs/heads/main"
    told "the register of documents" "$("$GIT" rev-parse --short HEAD)" "a register that does not hold: $(printf '%s' "$text" | tail -1)"
    "$GIT" reset -q --hard "$line"
done
"$GIT" rm -q docs/documents.txt; "$GIT" commit -q -m "No register"; note green
doc_note HEAD "$WHOLE"; S57="$old $("$GIT" rev-parse HEAD) refs/heads/main"
told "the register of documents" "$("$GIT" rev-parse --short HEAD)" "a commit without a register"
"$GIT" reset -q --hard "$line"

# A document and a licence that change after the check bring a commit without a
# note of its own; the old note does not stand for them, wherever it is put.
for file in docs/base.md third/LICENSE; do
    echo "a late line" >> "$file"; "$GIT" commit -qam "A late change"; note green
    S57="$old $("$GIT" rev-parse HEAD) refs/heads/main"
    "$GIT" notes --ref=documents remove HEAD 2> /dev/null
    told "no note of checked documents" "$("$GIT" rev-parse --short HEAD)" "the note stands at the commit before: $file"
    doc_note HEAD "$WHOLE"
    told "a document nobody checked" "${file%LICENSE}" "the note of the commit before, put here: $file"
    "$GIT" reset -q --hard "$line"
done

# Through a real push, and with the note already there.
"$GIT" checkout -q -B main "$line"; doc_note HEAD "$WHOLE"; note green
verdict accepted "$(push_result origin main $LAUF $DOCS)" "S57 main and its notes in one push"
add_line docs/base.md "once more" "Correct a page again"; note green
"$GIT" push -q --no-verify origin $LAUF 2> /dev/null
verdict "refused:no note of checked documents" "$(push_result origin main)" "S57 the next commit without a note of its own"
"$GIT" tag -a -m "Too early" too-early HEAD
verdict "refused:no note of checked documents" "$(push_result origin too-early)" "S57 a tag beside what main holds"
checked HEAD "$line"; "$GIT" push -q --no-verify origin $DOCS 2> /dev/null
verdict accepted "$(push_result origin main)" "S57 the note went ahead"
verdict accepted "$(push_result origin too-early)" "S57 the tag, once the note is there"
S57="$old $("$GIT" rev-parse HEAD) refs/heads/main"
verdict accepted "$(direct "$S57")" "S57 the lever: the server holds both notes"
verdict "refused:no note of checked documents" "$(direct "$S57
$("$GIT" rev-parse $DOCS) $zero $DOCS")" "S57 a push that takes away the notes the server holds"
"$GIT" checkout -q -f dev
}

part_busybox() {
# S49: the server has the tools of BusyBox, whose grep differs from the one a
# clone has. The rules hold with them too.
if command -v busybox > /dev/null; then
    cp "$INSTALLED" "$WORK/muster.whole"
    for tool in grep awk sed tr wc cat mv rm mktemp; do
        printf '#!/bin/sh\nexec busybox %s "$@"\n' "$tool" > "$WORK/broken/$tool"; chmod 755 "$WORK/broken/$tool"
    done
    fresh; old="$("$GIT" rev-parse origin/dev)"
    add_line src/contract.rs "$L_DIGEST" "Hold the contract to its digest"; note green
    verdict accepted "$(gate_alone)" "S49 with BusyBox a clean commit"
    checked; S49="$(with_notes "$old $("$GIT" rev-parse HEAD) refs/heads/main")"
    verdict accepted "$(direct "$S49")" "S49 with BusyBox main with its notes"
    doc_note HEAD "$("$GIT" notes --ref=documents show HEAD | sed '/docs.base/d')"
    verdict "refused:a document nobody checked" "$(direct "$(with_notes "${S49%%$'\n'*}")")" "S49 with BusyBox main with a document nobody checked"
    { cat "$WORK/muster.whole"; echo "access (token"; } > "$ORIGIN/hooks/pre-receive.muster"
    got="$(gate_alone)"; grep -q "tor: refused: no patterns" "$WORK/out" && got="$got:no patterns"
    verdict "refused:no patterns" "$got" "S49 with BusyBox a pattern nobody can read"
    cp "$WORK/muster.whole" "$ORIGIN/hooks/pre-receive.muster"
    for line in "$L_TOKEN" "$L_AUTH" "$L_DIGEST_UPPER"; do
        fresh; add_line src/contract.rs "$line"; note green
        got="$(gate_alone)"; grep -q "tor: refused: an access value" "$WORK/out" && got="$got:an access value"
        verdict "refused:an access value" "$got" "S49 with BusyBox a line that holds a value (${#line} characters)"
    done
    fresh; printf 'a\0b\n' > docs/s49.txt; "$GIT" add -A; "$GIT" commit -q -m "Add a page"; note green
    got="$(gate_alone)"; grep -q "tor: refused: not readable" "$WORK/out" && got="$got:not readable"
    verdict "refused:not readable" "$got" "S49 with BusyBox a page with a NUL byte"
    "$GIT" checkout -q -f dev; PATH="$WORK/broken:$PATH" part_table " with BusyBox"
else
    echo "skip S49: no busybox here, so the tools of the server were not measured"
fi
}

# Each part has a copy of the base of its own, so the parts run side by side
# and none depends on another. PARTS names the ones to run; a part that leaves
# no count was not measured.
run_part() {
    WORK="$TOP/$1"
    cp -a "$TOP/base" "$WORK" && cd "$WORK/repo" || exit 2
    ORIGIN="$WORK/origin.git"; REPO="$WORK/repo"
    for remote in $("$GIT" remote); do "$GIT" remote set-url "$remote" "$ORIGIN"; done
    INSTALLED="$ORIGIN/hooks/pre-receive.muster"
    old="$("$GIT" rev-parse origin/dev)"
    "part_$1"
    echo "$cases $failures" > "$TOP/$1.count"
}
run_parts() {
    local part c f
    for part in "$@"; do ( run_part "$part" ) > "$TOP/$part.out" 2>&1 & done
    wait
    for part in "$@"; do
        cat "$TOP/$part.out"
        read -r c f < "$TOP/$part.count" || { echo "FAIL the part $part was not measured to its end"; c=0; f=1; }
        cases=$((cases + c)); failures=$((failures + f))
    done
}

run_parts first
# ALL_CASES=1 runs the rest anyway, to show each case red against an empty
# gate (named limit, for the red commit only).
if [ "$failures" -ne 0 ] && [ "${ALL_CASES:-}" != 1 ]; then
    echo "the clean case does not pass the gate; the other cases are not run"
    echo "cases: $cases, failures: $failures"
    exit 1
fi

read -r -a parts <<< "${PARTS:-rules alike new tags objects headers files notes tools answers stored table merges names moves silence documents busybox}"
run_parts "${parts[@]}"
echo "cases: $cases, failures: $failures"
[ "$failures" -eq 0 ]

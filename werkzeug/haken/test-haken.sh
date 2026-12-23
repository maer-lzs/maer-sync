#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# test-haken.sh: the witnesses of the commit and push hooks. Builds a
# throwaway repository with a bare origin, wires the hooks of this tree into
# it, and for every rule makes one case the hooks must refuse and one they
# must let through. A refusal is named with its reason, and one for another
# reason counts as a failure. Prints one line per case; exits non-zero when
# any case goes the wrong way or could not be run.
# The parts run side by side, each in a copy of one base; PARTS="<name> ..."
# runs these alone.
set -u
HAKEN="$(cd "$(dirname "$0")" && pwd)"
SOURCE="$(cd "$HAKEN/../.." && pwd)"
PUSH="$SOURCE/werkzeug/push.sh"
GIT="$(command -v git)" || { echo "not measured: no git program"; exit 2; }
command -v python3 >/dev/null || { echo "not measured: no python3"; exit 2; }
AUTHOR_NAME=lzs
AUTHOR_MAIL=352619651+maer-lzs@users.noreply.github.com

# A name the hooks refuse, read from the one list.
ROLE="$(grep -v '^#' "$SOURCE/tests/role-names.txt" | grep -m1 .)" || { echo "not measured: no list of names"; exit 2; }
ROLE_CAPITAL="$(echo "${ROLE:0:1}" | tr '[:lower:]' '[:upper:]')${ROLE:1}"
ROLE_UPPER="$(echo "$ROLE" | tr '[:lower:]' '[:upper:]')"
# A value built at run time, so this file carries none of the forms it tests.
L_TOKEN="$(printf 'api_key = "%s"' "$(printf 'q%.0s' $(seq 20))")"

TOP="$(mktemp -d "${TMPDIR:-/tmp}/haken-zeugen.XXXXXX")" && [ -d "$TOP" ] || { echo "not measured: no temporary directory"; exit 2; }
trap 'rm -rf "$TOP"' EXIT
WORK="$TOP/base"; mkdir "$WORK"
ORIGIN="$WORK/origin.git"
REPO="$WORK/repo"
"$GIT" init -q --bare "$ORIGIN"
"$GIT" init -q -b dev "$REPO"
cd "$REPO" || exit 2
"$GIT" config user.name "$AUTHOR_NAME"
"$GIT" config user.email "$AUTHOR_MAIL"
"$GIT" remote add origin "$ORIGIN"
"$GIT" remote add elsewhere "$ORIGIN"
# The witness repository lies in a temporary path on purpose and carries the
# throwaway mark, so only the rule about such trees decides there.
echo "witness repository of the hooks" > .wegwerf
mkdir -p tests werkzeug/haken src docs
cp "$SOURCE/tests/role-names.txt" "$SOURCE/tests/role-names-allowed.txt" tests/
cp "$HAKEN/crates.txt" "$HAKEN/muster.txt" werkzeug/haken/
printf '[[package]]\nname = "serde"\nversion = "1.0.0"\n' > Cargo.lock
echo "base" > docs/base.md
# Build output and the log of a failed run stay out of the tree, as in this repository.
printf 'ziel/\n' > .gitignore
# The run of push.sh is werkzeug/tor.sh of the tree it pushes. The one here
# does what RUN says, and what it prints is the log.
printf '#!/bin/bash\nbash -c "$RUN" > "$1" 2>&1; rc=$?\necho "the word of the gate" > "$1.gate"\nexit $rc\n' > werkzeug/tor.sh
chmod 755 werkzeug/tor.sh
"$GIT" add -A && "$GIT" commit -q -m "Base of the witness repository" --no-verify
"$GIT" push -q origin dev --no-verify
"$GIT" branch -q main && "$GIT" push -q origin main --no-verify
"$GIT" config core.hooksPath "$HAKEN"

failures=0
cases=0
# verdict <want> <got> <name>: a wanted refusal is written refuse:<reason>, and
# the reason has to stand in what the hooks said.
verdict() {
    local want="$1" got="$2" name="$3" reason
    cases=$((cases + 1))
    # A refusal has words of its own; a crash says nothing about the commit.
    ! grep -q '^Traceback' "$WORK/err" 2>/dev/null || got="a crash"
    case "$want" in
        refuse:?*) reason="${want#refuse:}"
            [ "$got" != refuse ] || ! grep -qF -e "$reason" "$WORK/err" || got="$want" ;;
        refuse|refuse:) got="$got, and the case names no reason" ;;
    esac
    if [ "$got" = "$want" ]; then
        echo "ok   $want  $name"
    else
        echo "FAIL want $want, got $got: $name"; sed 's/^/     /' "$WORK/err" 2>/dev/null | head -3
        failures=$((failures + 1))
    fi
}

# expect <refuse:reason|pass> <name> <file> <content> <message>: append, stage, commit.
expect() {
    local want="$1" name="$2" file="$3" content="$4" message="$5" got
    mkdir -p "$(dirname "$file")"
    printf '%s\n' "$content" >> "$file"
    "$GIT" add "$file"
    if "$GIT" commit -q -m "$message" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
    verdict "$want" "$got" "$name"
    "$GIT" reset -q --hard origin/dev
}

green='echo "cases in all: 5"'
plain_push() {
    if "$GIT" push -q "$@" >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
}
# run_push <run> [branch]: push.sh gives one reason and stops there.
run_push() {
    if RUN="$1" "$PUSH" "${2:-dev}" >/dev/null 2>"$WORK/err"; then echo pass
    elif grep -v '^push.sh: the full log' "$WORK/err" | awk 'said && /^(push.sh|pre-push|error|hint|To|remote): ?/ { on = 1 } /^push.sh: / { said = 1 } END { exit !on }'
    then echo "went on after a refusal"
    else echo refuse; fi
}
# What git hands the push hook, by hand.
handed() {
    if printf '%s %s %s %s\n' "$1" "$("$GIT" rev-parse HEAD)" "$2" "$("$GIT" rev-parse origin/dev)" \
        | LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
}

part_messages() {
# --- The commit message
expect "refuse:names a role" "M1 message names a role"            docs/a.md "one" "The $ROLE session adds a line"
expect "refuse:names a role" "M2 message names a role in capitals" docs/a.md "two" "The $ROLE_UPPER review adds a line"
expect "refuse:names a role" "M2 message names a role inside a compound" docs/a.md "three" "A $ROLE-built row"
expect "refuse:names a role" "M2 message names a role inside an identifier" docs/a.md "four" "Move ${ROLE_UPPER}_FIXTURES to the tests"
expect pass   "M2 message with a name inside a longer word" docs/a.md "five" "Keep x${ROLE}y as it is"
expect "refuse:names a role" "M2 message names a role in camel case" docs/a.md "six" "Move app${ROLE_CAPITAL} to the tests"
expect pass   "M2 message with a name before a small letter" docs/a.md "seven" "Keep ${ROLE_CAPITAL}er as it is"
expect "refuse:names a role" "M2 message names a role after an acronym" docs/a.md "eight" "Move XML${ROLE_CAPITAL} to the tests"
expect "refuse:names a role" "M2 message names a role in capitals before a word" docs/a.md "nine" "Move ${ROLE_UPPER}Fixtures to the tests"
expect "refuse:names a role" "M2 message names a role before a digit" docs/a.md "ten" "Move ${ROLE}2 to the tests"
expect pass   "M2 message with a name after an umlaut" docs/a.md "eleven" "Keep ü${ROLE} as it is"
expect pass   "M2 message with a name before an umlaut" docs/a.md "twelve" "Keep ${ROLE}ä as it is"
expect "refuse:attribution trailer" "M3 message carries a trailer"        docs/b.md "one" $'Adds a line\n\nCo-Authored-By: Someone <a@b.c>'
expect "refuse:attribution trailer" "M3 message says generated with"      docs/b.md "two" $'Adds a line\n\nGenerated with [Some Tool](https://example.org)'
expect "refuse:channel code or a hash" "M4 message names a channel code"     docs/b.md "three" "Builds K-EQ-13 in the sheet"
expect "refuse:channel code or a hash" "M4 message names a hash"             docs/b.md "four" "Follows the order as in a2caecfd"
expect "refuse:cites a decision" "M5 message cites a decision"         docs/c.md "one" "Entscheid A is built"
expect "refuse:channel code or a hash" "M4 message names a work-order code"  docs/b.md "five" "Builds the reader of K3a-4"
expect "refuse:channel code or a hash" "M4 message names a short order code" docs/b.md "six" "Takes in K3c and its fences"
expect "refuse:cites a decision" "M5 message says decided"             docs/c.md "seven" "As decided, the catalog keeps version 6"
expect "refuse:cites a decision" "M5 message names a decision"         docs/c.md "eight" "Keeps version 6 after the decision of the operator"
expect "refuse:channel code or a hash" "M4 message names a code in brackets"  docs/b.md "seven" "Reads the licence as the app does (D4)"
expect "refuse:channel code or a hash" "M4 message names a decision code"    docs/b.md "eight" "Keeps the rule of D4 in the reader"
expect pass   "M8 message names protocols and hashes" docs/c.md "ten" "Speaks H2 and IPv6, reads UTF-8, hashes with SHA256"
expect pass   "M8 message names a file format"      docs/c.md "nine" "Reads MP3 and FLAC titles, decides the order"
expect pass   "M8 message names algorithms in brackets" docs/c.md "eleven" "Seals with the static key (X25519) and hashes it (SHA256)"
expect pass   "M8 message names a codec in brackets" docs/c.md "twelve" "Plays the stream as it comes (MP3) or (H264)"
expect "refuse:carries a dash" "M6 message carries a dash"           docs/c.md "two" "The store — one file"
expect "refuse:not English" "M7 message is German"                docs/c.md "three" "Die Sitzung wird nicht mehr gehalten"
expect "refuse:not English" "M7 message with a German body"       docs/c.md "three" $'Keep the session\n\nDie Sitzung wird nicht mehr gehalten.\n'
expect "refuse:not English" "M7 message is German in capitals"    docs/c.md "three" "DIE SITZUNG WIRD NICHT MEHR GEHALTEN"
expect pass   "M8 message names two abbreviations that read as German words" docs/c.md "three" "Name DES and MIT in the notice"
expect pass   "M8 English message"                  docs/c.md "four" "Keeps the session for one hour"
expect pass   "M8 message names the app with its umlaut" docs/c.md "five" "Mär keeps the store"
expect pass   "M8 message quotes a German sentence" docs/c.md "six" 'The reply said "Die Sitzung ist abgelaufen" before'
expect "refuse:an access value" "M9 message carries an access value"  docs/c.md "thirteen" "$(printf 'Rotate a key\n\n%s' "$L_TOKEN")"
expect pass   "M9 message names the token without a value" docs/c.md "fourteen" "Rotate the token of the service"

expect pass   "M8 message names a header of the protocol" docs/c.md "fifteen" "Send X-Maer-Format and X-Real-IP with every reply"
expect pass   "M8 message names a compound of an acronym" docs/c.md "sixteen" "Mark the cookie HTTP-only and the text JSON-free"
expect pass   "M8 message names a KEM, a licence and an advisory" docs/c.md "seventeen" "Take ML-KEM-768 under GPL-3.0 past CVE-2026-1234"
expect "refuse:channel code" "M4 message names a code without a digit" docs/b.md "nine" "Builds K-EQ in the sheet"
# says <refuse:reason|pass> <name> <message>: the message alone.
says() {
    local got
    printf '%s\n' "$3" > "$WORK/said"
    if GIT_EDITOR=: python3 -I "$HAKEN/rules.py" msg "$WORK/said" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
    verdict "$1" "$got" "$2"
}
for name in "(AC3)" "(AV1)" "(ES256)" "(RS256)" "(VP9)" "(E-AC-3)" "(EC2)" "(H2)" "(V8)" K8s ISO-639-2 ISO-8859-15 EBU-R128 UTF-16LE CP-1252 \
    REST-401 BT-709 EN-301 H-264 P-256 X-509 "DSD-64" "SHA-512/256" "TLS-1.3" "MPEG-4" "R128" \
    DVB-T2 S-1-5-18 "(V2)" "(V10)" "(L16)" "(L8)" "(L20)" "(L24)"; do
    says pass "M8 message names the standard $name" "Reads the stream as $name says"
done
for code in K-EQ-13 K-EQ F-12-abs S8-11 SY-7 SY-102 "(D4)" "(S8)" "(F12)" "(L17)" S-2-5 K3a-4 D4 AB-CD-12; do
    says "refuse:channel code" "M4 message names the code $code" "Closes the point $code in the reader"
done
says pass "M8 a sentence about how a file was made" $'Move the table\n\nGenerated with a fixed seed, so every run gives the same rows.'
says pass "M8 a sentence about a session" $'Move the table\n\nClaude Debussy keeps two entries.'
for trailer in "Generated with [Claude Code](https://claude.com/claude-code)" "🤖 Generated with [Claude Code](https://claude.com/claude-code)" \
    "Generated with Claude Code" "Generated with https://example.org/tool" "Claude-Session: https://example.org" "Signed-off-by: Claude <a@b.c>" \
    "co-authored-by: Somebody <a@b.c>"; do
    says "refuse:attribution trailer" "M3 the trailer ${trailer%%[:(]*}" "$(printf 'Move the table\n\n%s' "$trailer")"
done
printf 'Move a table \374\n' > "$WORK/said"
if GIT_EDITOR=: python3 -I "$HAKEN/rules.py" msg "$WORK/said" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:cannot be read as text" "$got" "M10 a message that is no UTF-8"
if python3 -I "$HAKEN/rules.py" msg "$WORK/nowhere" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:cannot be read" "$got" "M10 a message that is not there"
expect "refuse:channel code" "M4 message names a numbered finding" docs/b.md "ten" "Closes SY-102 in the fence"
expect "refuse:channel code" "M4 message names a code that ends in letters" docs/b.md "eleven" "Follows F-12-abs in the reader"

# M10 to M17: the rules read the message git stores. Without an editor
# (-m, -F) git keeps its comment lines, so the rules read them; in the
# editor git drops them, and with -v everything below the scissors line.
MSGFILE="$WORK/message"
from_file() {
    local want="$1" name="$2" file="$3" got
    printf '%s\n' "$4" > "$MSGFILE"
    printf 'a line\n' >> "$file"; "$GIT" add "$file"
    if "$GIT" commit -q -F "$MSGFILE" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
    verdict "$want" "$got" "$name"
    "$GIT" reset -q --hard origin/dev
}
printf 'Rotate a key\n\n# %s\n' "$L_TOKEN" > "$MSGFILE"
printf 'a line\n' >> docs/c.md; "$GIT" add docs/c.md; "$GIT" commit -q --no-verify -F "$MSGFILE"
verdict 1 "$("$GIT" cat-file commit HEAD | grep -c '^# api_key')" "M10 the lever: git stores a comment line given with -F"
"$GIT" reset -q --hard origin/dev
from_file "refuse:an access value" "M10 an access value in a comment line with -F" docs/c.md "$(printf 'Rotate a key\n\n# %s' "$L_TOKEN")"
from_file "refuse:names a role" "M13 a role in a comment line with -F"         docs/c.md "$(printf 'Keep the session\n\n# The %s session' "$ROLE")"
from_file "refuse:channel code" "M14 a channel code in a comment line with -F" docs/c.md "$(printf 'Keep the session\n\n# Builds K-EQ-13')"
from_file "refuse:cites a decision" "M15 a decision in a comment line with -F"     docs/c.md "$(printf 'Keep the session\n\n# As decided')"
from_file "refuse:carries a dash" "M16 a dash in a comment line with -F"         docs/c.md "$(printf 'Keep the session\n\n# The store \342\200\224 one file')"
from_file "refuse:not English" "M17 German in a comment line with -F"         docs/c.md "$(printf 'Keep the session\n\n# Die Sitzung wird nicht mehr gehalten')"

# M12, M10b: in the editor the template of git is no message. An editor that
# writes a subject above it stands in for a person.
cat > "$WORK/editor" <<'ED'
#!/bin/sh
cp "$1" "$1.seen"
{ echo "Keep the session for one hour"; cat "$1"; [ -z "${APPEND:-}" ] || echo "$APPEND"; } > "$1.new" && mv "$1.new" "$1"
ED
chmod +x "$WORK/editor"
"$GIT" checkout -q --detach "$("$GIT" rev-parse origin/dev)"
printf 'a line\n' >> docs/c.md; "$GIT" add docs/c.md
if GIT_EDITOR="$WORK/editor" "$GIT" -c core.abbrev=40 commit -q >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict 1 "$(grep -cE '^# HEAD detached at [0-9a-f]{40}$' "$REPO/.git/COMMIT_EDITMSG.seen")" "M12 the lever: the template names the detached head by its hash"
verdict pass "$got" "M12 the template of the editor on a detached head"
"$GIT" checkout -q dev; "$GIT" reset -q --hard origin/dev
printf 'a line\n' >> docs/c.md; "$GIT" add docs/c.md
if APPEND="$L_TOKEN" GIT_EDITOR="$WORK/editor" "$GIT" commit -q -v >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "M10b a value only below the scissors line of commit -v"
verdict 0 "$("$GIT" cat-file commit HEAD | grep -c 'api_key')" "M10b the lever: git did not store it"
"$GIT" reset -q --hard origin/dev
}

part_index() {
# --- The index
"$GIT" config user.email someone@example.com
expect "refuse:the author is not" "I1 another author"                   docs/d.md "one" "A line by someone else"
"$GIT" config user.email lzs@noreply.codeberg.org
expect "refuse:the author is not" "I1 the former address of the author" docs/d.md "two" "A line by the former address"
"$GIT" config user.email "$AUTHOR_MAIL"
expect pass   "I2 the agreed author"                docs/d.md "three" "A line by the agreed author"
expect "refuse:an access value" "I3 a token in a Rust line"           src/a.rs 'let token = "abcdef0123456789abcdef0123";' "A constant in the source"
expect "refuse:an access value" "I3 a hex key in a Rust constant"     src/b.rs 'const KEY: &str = "0123456789abcdef0123456789abcdef";' "A constant in the source"
expect pass   "I3 the digest line of the contract" src/contract.rs 'pub const DIGEST: &str = "109620ba364d1ff50d8e121c7da6c97516e71e97d5ffdf98e8ad6c1e8c5d54f7";' "The contract moves its digest"
expect "refuse:an access value" "I3 the digest line in another file" src/vertrag.rs 'pub const DIGEST: &str = "109620ba364d1ff50d8e121c7da6c97516e71e97d5ffdf98e8ad6c1e8c5d54f7";' "A digest elsewhere"
expect "refuse:an access value" "I3 another constant of the contract file" src/contract.rs 'pub const ANDERS: &str = "109620ba364d1ff50d8e121c7da6c97516e71e97d5ffdf98e8ad6c1e8c5d54f7";' "Another constant"
expect "refuse:an access value" "I3 the digest line with something behind it" src/contract.rs 'pub const DIGEST: &str = "109620ba364d1ff50d8e121c7da6c97516e71e97d5ffdf98e8ad6c1e8c5d54f7"; const KEY: &str = "0123456789abcdef0123456789abcdef";' "The digest and more"
expect "refuse:an access value" "I3 the digest line with a short digest" src/contract.rs 'pub const DIGEST: &str = "109620ba364d1ff50d8e121c7da6c97516e71e97";' "A digest of another length"
expect pass   "I3 a checksum line of the lock file" Cargo.lock 'checksum = "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1e1418fb6c9dc5184b7e84c99"' "A crate is taken in"
expect pass   "I3 a checksum line of the lock file of the fetch program" abruf/Cargo.lock 'checksum = "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1e1418fb6c9dc5184b7e84c99"' "A crate is taken in"
expect "refuse:an access value" "I3 a checksum line in another file" src/lock.rs 'checksum = "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1e1418fb6c9dc5184b7e84c99"' "A checksum elsewhere"
expect "refuse:an access value" "I3 a checksum line with something behind it" Cargo.lock 'checksum = "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1e1418fb6c9dc5184b7e84c99" # "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1e1418fb6c9dc5184b7e84c99"' "A checksum and more"
expect "refuse:an access value" "I3 a checksum of another length" Cargo.lock 'checksum = "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1"' "A checksum of another length"
expect pass   "I3 a key field of the hybrid vectors" vektoren/noise-nkhfs.json '   "resp_static": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",' "The hybrid vectors are taken in"
expect pass   "I3 a message field of the hybrid vectors" vektoren/noise-nkhfs.json '     "ciphertext": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"' "The hybrid vectors are taken in"
expect "refuse:an access value" "I3 a vector field in another file" vektoren/andere.json '   "resp_static": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",' "A vector field elsewhere"
expect "refuse:an access value" "I3 a field the vectors do not have" vektoren/noise-nkhfs.json '   "api_token": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",' "A foreign field in the vectors"
expect "refuse:an access value" "I3 a vector field with something behind it" vektoren/noise-nkhfs.json '   "resp_static": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "key": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"' "Two values on one line"
expect "refuse:an access value" "I3 a vector field in capitals" vektoren/noise-nkhfs.json '   "resp_static": "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF",' "Capital hex is not how the vectors are written"
expect "refuse:an access value" "I3 another key of the lock file with a hash" Cargo.lock 'secret = "1973cfbc1a2daf9cf550e74e1f088c28e7f7d8c1e1418fb6c9dc5184b7e84c99"' "Another key"
expect "refuse:an access value" "I3 an authorization value"           docs/e.md "Authorization: Bearer abcdef0123456789" "A line in the docs"
expect pass   "I4 the name of a key without its value" src/c.rs 'let token_path = std::env::var("MAER_SYNC_KEY");' "A path in the source"
expect pass   "I4 the name of a type behind a field" docs/e.yml "token: ServiceTokenConfiguration" "A field in the docs"
expect "refuse:not English" "I5 German line comment"              src/d.rs "// Die Sitzung wird nicht mehr gehalten" "A comment in the source"
expect "refuse:not English" "I5 German doc comment"               src/e.rs "/// Die Sitzung wird nicht mehr gehalten" "A comment in the source"
expect "refuse:not English" "I5 German module comment"            src/f.rs "//! Die Sitzung wird nicht mehr gehalten" "A comment in the source"
expect pass   "I6 English comment"                  src/g.rs "// The session ends after one hour" "A comment in the source"
expect "refuse:names a role" "I7 comment names a role"             src/h.rs "// $ROLE_CAPITAL asked for this" "A comment in the source"
expect "refuse:names a role" "I7 comment names a role inside an identifier" src/h.rs "// ${ROLE_UPPER}_FIXTURES hold the bytes" "A comment in the source"
expect pass   "I7 comment with a name inside a longer word" src/h.rs "// keep x${ROLE}y as it is" "A comment in the source"
expect "refuse:names a role" "I7 comment names a role in camel case" src/h.rs "// ${ROLE}Fixtures hold the bytes" "A comment in the source"
expect pass   "I7 comment with a name before a small letter" src/h.rs "// keep ${ROLE_CAPITAL}er as it is" "A comment in the source"
expect "refuse:names a role" "I7 comment names a role after an acronym" src/h.rs "// XML${ROLE_CAPITAL} holds the bytes" "A comment in the source"
expect "refuse:names a role" "I7 comment names a role in capitals before a word" src/h.rs "// ${ROLE_UPPER}Fixtures hold the bytes" "A comment in the source"
expect "refuse:names a role" "I7 comment names a role before a digit" src/h.rs "// ${ROLE}2 holds the bytes" "A comment in the source"
expect pass   "I7 comment with a name after an umlaut" src/h.rs "// keep ü${ROLE} as it is" "A comment in the source"
expect pass   "I7 comment with a name before an umlaut" src/h.rs "// keep ${ROLE}ä as it is" "A comment in the source"
expect "refuse:a comment carries a dash" "I8 comment carries a dash"           src/i.rs "// The store — one file" "A comment in the source"
# The header is read from a file of this tree, so the witness carries no name.
expect pass   "I9 licence header of a new file"     src/j.rs "$(head -4 "$SOURCE/src/main.rs")" "A new file with its header"
expect "refuse:a dash in a new markdown line" "I10 new markdown line with a dash"  docs/f.md "The store – one file" "A line in the docs"
expect pass   "I10 new markdown line without a dash" docs/f.md "The store, one file" "A line in the docs"
expect pass   "I11 German text in a string literal" src/k.rs 'const REPLY: &str = "Die Sitzung ist abgelaufen";' "A test vector in the source"
}

part_renames() {
# I18: paths with a space or an umlaut are read like any other path.
expect "refuse:not English" "I18 German comment in a path with a space"  "src/a b.rs" "// Die Sitzung wird nicht mehr gehalten" "A comment in the source"
expect "refuse:not English" "I18 German comment in a path with an umlaut" "src/märchen.rs" "// Die Sitzung wird nicht mehr gehalten" "A comment in the source"
expect "refuse:an access value" "I18 access value in a path with a space"   "src/c d.rs" 'let token = "abcdef0123456789abcdef0123";' "A constant in the source"
expect pass   "I18 English comment in a path with a space" "src/e f.rs" "// The session ends after one hour" "A comment in the source"

# I19: a pure rename carries no added line; a rename with a new line is read.
mkdir -p src && printf '// Die alte Zeile bleibt stehen\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n' > src/alt.rs
"$GIT" add src/alt.rs && "$GIT" commit -q -m "An older file" --no-verify
"$GIT" mv src/alt.rs src/neu.rs
if "$GIT" commit -q -m "Moves the older file" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I19 pure rename of a file with an older German comment"
printf '// Die neue Zeile wird nicht mehr gezeigt\n' >> src/neu.rs && "$GIT" add src/neu.rs
"$GIT" mv src/neu.rs src/weiter.rs
if "$GIT" commit -q -m "Moves the file again and adds a line" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:not English" "$got" "I19 rename with a new German comment"
"$GIT" reset -q --hard origin/dev

# lever <status letter> <name>: the staged change really has that status, so a
# case below cannot pass or fail for a change that never happened.
lever() {
    local got
    got="$("$GIT" diff --cached --name-status -M | cut -c1)"
    [ "$got" = "$1" ] || { echo "not measured: $2 staged as '$got', not $1"; failures=$((failures + 1)); }
}

# I20: a file renamed to another ending is read as a new file, since its
# lines meet the rules of the new kind for the first time.
mkdir -p src && printf '// Die Zeile ist hier nur Text\nfn a() {}\n' > src/daten.txt
"$GIT" add src/daten.txt && "$GIT" commit -q -m "A text file" --no-verify
"$GIT" mv src/daten.txt src/geheim.rs
lever R "I20 rename to a new ending"
if "$GIT" commit -q -m "Turns the text into source" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:not English" "$got" "I20 rename to a new ending carries an old German line into a comment"
"$GIT" reset -q --hard origin/dev
mkdir -p src && printf '// Die Zeile ist hier nur Text\nfn a() {}\n' > src/daten.txt
"$GIT" add src/daten.txt && "$GIT" commit -q -m "A text file" --no-verify
"$GIT" mv src/daten.txt src/notiz.txt
lever R "I20 rename with the same ending"
if "$GIT" commit -q -m "Moves the text file" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I20 rename with the same ending stays a rename"
"$GIT" reset -q --hard origin/dev

# I21: a file that becomes a symbolic link is read like any other change.
mkdir -p docs && printf 'plain\n' > docs/wechsel.md
"$GIT" add docs/wechsel.md && "$GIT" commit -q -m "A plain page" --no-verify
rm docs/wechsel.md && ln -s 'The store – one file' docs/wechsel.md && "$GIT" add docs/wechsel.md
lever T "I21 type change to a link with a dash"
if "$GIT" commit -q -m "Turns the page into a link" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:a dash in a new markdown" "$got" "I21 type change to a link whose target carries a dash"
"$GIT" reset -q --hard origin/dev
mkdir -p docs && printf 'plain\n' > docs/wechsel.md
"$GIT" add docs/wechsel.md && "$GIT" commit -q -m "A plain page" --no-verify
rm docs/wechsel.md && ln -s base.md docs/wechsel.md && "$GIT" add docs/wechsel.md
lever T "I21 type change to a plain link"
if "$GIT" commit -q -m "Turns the page into a link" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I21 type change to a plain link"
"$GIT" reset -q --hard origin/dev

# I22: a file that a run leaves in a clone, whatever it holds.
expect "refuse:never committed" "I22 the key file of the service"     identity.key "one" "Add a file"
expect "refuse:never committed" "I22 a store in a folder"             data/maer-sync.sqlite "one" "Add a file"
expect pass   "I22 a source file named after a key" src/key.rs "fn a() {}" "Add a file"
}

part_comments() {
# I23: a comment is read wherever its kind of file can carry one.
GERMAN="Die Sitzung wird nicht mehr gehalten"
expect "refuse:not English" "I23 comment behind code"          src/n.rs "let a = 1; // $GERMAN" "Add a line"
expect "refuse:not English" "I23 comment behind a string with slashes" src/n.rs "let a = \"https://a.b\"; // $GERMAN" "Add a line"
expect "refuse:not English" "I23 comment behind a quote character" src/n.rs "let a = '\"'; // $GERMAN" "Add a line"
expect "refuse:not English" "I23 inner line of a block comment" src/n.rs "$(printf '/* The session\n%s\n*/' "$GERMAN")" "Add a line"
expect pass   "I23 German behind slashes in a string"           src/n.rs "let a = \"https://$GERMAN\";" "Add a line"
expect pass   "I23 German behind slashes in a raw string without a quote" src/n.rs "$(printf 'let a = r#"one two\n// %s"#;' "$GERMAN")" "Add a line"
expect pass   "I23 German behind slashes in a raw string"       src/n.rs "$(printf 'let a = r#"one " two\n// %s"#;' "$GERMAN")" "Add a line"
expect "refuse:a comment carries a dash" "I23 dash in a comment behind code" src/n.rs "let a = 1; // one – two" "Add a line"
expect "refuse:names a role" "I23 role in a comment behind code" src/n.rs "let a = 1; // $ROLE_CAPITAL asked" "Add a line"
for file in a.yml a.yaml a.service a.timer a.sh a.toml a.py werkzeug/haken/pre-commit werkzeug/haken/pre-push werkzeug/haken/commit-msg .gitignore Dockerfile; do
    expect "refuse:not English" "I23 comment line in $file" "$file" "# $GERMAN" "Add a line"
done
for file in a.yml a.yaml a.sh a.toml a.py werkzeug/haken/pre-push; do
    expect "refuse:not English" "I23 comment behind a value in $file" "$file" "a = 'x' # $GERMAN" "Add a line"
    expect pass "I23 German behind a hash in a string in $file" "$file" "a = 'x # $GERMAN'" "Add a line"
done
expect "refuse:not English" "I23 comment behind an apostrophe"  b.yml "run: echo don't # $GERMAN" "Add a line"
expect "refuse:not English" "I23 docstring"                     b.py "$(printf 'def a():\n    \"\"\"One line.\n\n    %s\n    \"\"\"' "$GERMAN")" "Add a line"
expect pass   "I23 German in a string of the program"           b.py "$(printf 'A = \"\"\"\n%s\n\"\"\"' "$GERMAN")" "Add a line"
expect "refuse:cannot be read as Python" "I23 a program nobody can read" b.py "$(printf 'A = \"\"\"\n# %s' "$GERMAN")" "Add a line"
# Only what is added counts, and where it stands is read from the whole file.
printf 'def a():\n    """%s.\n\n    More.\n    """\n' "$GERMAN" > c.py
"$GIT" add c.py && "$GIT" commit -q -m "An older file" --no-verify
printf 'A = 1\n' >> c.py && "$GIT" add c.py
if "$GIT" commit -q -m "Add a line" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I23 an unchanged older docstring does not refuse"
sed "s/More/$GERMAN/" c.py > c.new && mv c.new c.py && "$GIT" add c.py
if "$GIT" commit -q -m "Change a line" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:c.py:4" "$got" "I23 a German line inside an older docstring, named by its line"
"$GIT" reset -q --hard origin/dev

# I24: every byte of an added line is read, or the file is refused.
bytes() {
    local want="$1" name="$2" file="$3" got
    mkdir -p "$(dirname "$file")"; printf "$4" > "$file"; "$GIT" add -A
    if "$GIT" commit -q -m "Add a file" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
    verdict "$want" "$got" "$name"
    "$GIT" reset -q --hard origin/dev
}
bytes "refuse:cannot be read as text" "I24 a file with a NUL byte" docs/a.txt "a\\0b\n$L_TOKEN\n"
bytes "refuse:cannot be read as text" "I24 a NUL byte far behind the start" docs/a.txt "$(printf 'x%.0s' $(seq 9000))\n\\0$L_TOKEN\n"
bytes "refuse:cannot be read as text" "I24 a file in two bytes a letter" docs/a.txt '\377\376a\0p\0i\0'
bytes "refuse:cannot be read as text" "I24 a file in another encoding" docs/a.txt 'f\374r\n'
bytes "refuse:an access value" "I24 a value behind a lone carriage return" docs/a.txt "one\r$L_TOKEN\n"
bytes "refuse:not English" "I24 a comment behind a lone carriage return" src/a.rs "// one\r// $GERMAN\n"
bytes pass "I24 a file with carriage returns at its line ends" docs/a.txt 'one\r\ntwo\r\n'
printf 'docs/a.txt -diff\n' > .gitattributes
bytes "refuse:an access value" "I24 a value in a file whose attribute hides its difference" docs/a.txt "$L_TOKEN\n"
printf '%s\n' "$L_TOKEN" > "docs/a*.txt"; "$GIT" add -A
if "$GIT" commit -q -m "Add a file" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:an access value" "$got" "I24 a value in a file whose name reads as a pattern"
if grep -qF "$(printf 'q%.0s' $(seq 20))" "$WORK/err"; then got=shown; else got=hidden; fi
verdict hidden "$got" "I24 the refusal names the place and never the value"
"$GIT" reset -q --hard origin/dev
}

part_crates() {
# I12: a tree in a temporary path without the mark is refused.
"$GIT" rm -q .wegwerf && "$GIT" commit -q -m "Drop the mark" --no-verify
expect "refuse:temporary path" "I12 tree in a temporary path without the mark" docs/g.md "one" "A line in a temporary tree"
"$GIT" reset -q --hard origin/dev

# I13 and I14: what goes out is the index, not the working tree.
printf 'A clean line\n' > docs/h.md && "$GIT" add docs/h.md
printf 'let token = "abcdef0123456789abcdef0123";\n' >> docs/h.md
if "$GIT" commit -q -m "A clean line in the index" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I13 clean index, access value only in the working tree"
"$GIT" reset -q --hard origin/dev
mkdir -p src && printf 'let token = "abcdef0123456789abcdef0123";\n' > src/l.rs && "$GIT" add src/l.rs || { verdict measured not-measured "I14 could not stage the file"; }
printf '// A clean line\n' > src/l.rs
if "$GIT" commit -q -m "A line in the source" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:an access value" "$got" "I14 access value in the index, cleaned in the working tree"
"$GIT" reset -q --hard origin/dev

# I15 and I16: the crates.
printf '\n[[package]]\nname = "some-unlisted-crate"\nversion = "0.1.0"\n' >> Cargo.lock
"$GIT" add Cargo.lock
if "$GIT" commit -q -m "Adds a dependency" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:a crate without approval" "$got" "I15 a crate that is not on the list"
"$GIT" reset -q --hard origin/dev
# Edited through a copy: in-place editing in sed takes different arguments on BSD and GNU.
sed 's/version = "1.0.0"/version = "1.0.1"/' Cargo.lock > Cargo.lock.new && mv Cargo.lock.new Cargo.lock && "$GIT" add Cargo.lock
if "$GIT" commit -q -m "Moves a dependency to its next version" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I16 a listed crate in another version"
"$GIT" reset -q --hard origin/dev

# I25: every package of the tree is held to the list, wherever it lies and in
# whatever table it names a crate.
crate() {
    local want="$1" name="$2" path="$3" content="$4" got
    mkdir -p "$(dirname "$path")"; printf "$content" > "$path"; "$GIT" add "$path"
    if "$GIT" commit -q -m "Name a crate" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
    verdict "$want" "$got" "I25 $name"
    "$GIT" reset -q --hard origin/dev
}
NEW='some-unlisted-crate = "0.1"\n'
crate "refuse:a crate without approval in tools/probe/: some-unlisted-crate" "the lock file of a third package" tools/probe/Cargo.lock '[[package]]\nname = "some-unlisted-crate"\n'
crate "refuse:a crate without approval in tools/probe/: some-unlisted-crate" "the table of a third package" tools/probe/Cargo.toml "[package]\nname = \"probe\"\n[dependencies]\n$NEW"
for table in dependencies dev-dependencies build-dependencies "target.'cfg(unix)'.dependencies" "target.x86_64-unknown-linux-musl.dev-dependencies" \
    workspace.dependencies patch.crates-io; do
    crate "refuse:a crate without approval in the root : some-unlisted-crate" "the table [$table]" Cargo.toml "[package]\nname = \"maer-sync\"\n[$table]\n$NEW"
done
crate "refuse:a crate without approval in the root : some-unlisted-crate" "a table of its own for one crate" Cargo.toml '[target."cfg(unix)".dependencies.some-unlisted-crate]\nversion = "0.1"\n'
crate "refuse:a crate without approval in the root : some-unlisted-crate" "a crate under the name of another" Cargo.toml '[dependencies]\nserde = { package = "some-unlisted-crate", version = "0.1" }\n'
crate "refuse:a crate without approval in the root : serde from elsewhere" "a listed name from another source" Cargo.toml '[dependencies]\nserde = { git = "https://example.org/serde" }\n'
crate "refuse:a crate without approval in the root : one from git+https://example.org/serde" "a lock file with another source" Cargo.lock '[[package]]\nname = "serde"\nsource = "git+https://example.org/serde"\n'
crate pass "a package that names itself in its lock file" tools/probe/Cargo.toml '[package]\nname = "probe"\n'
crate pass "listed crates in every table" Cargo.toml "[package]\nname = \"maer-sync\"\n[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n[target.'cfg(unix)'.dependencies]\nserde = \"1\"\n[features]\nmore = []\n[profile.release]\nlto = true\n"
crate "refuse:cannot be read as TOML: Cargo.toml" "a table nobody can read" Cargo.toml '[dependencies\n'
crate "refuse:cannot be read as TOML: Cargo.toml" "a table given as a word" Cargo.toml 'dependencies = "serde"\n'
}

part_settings() {
# I26: the lines a refusal names and the lines it reads do not depend on the
# settings of whoever commits.
seq 30 > docs/numbers.txt; "$GIT" add -A; "$GIT" commit -q -m "Add the numbers" --no-verify
sed '3s/$/ more/;9s/.*/'"$L_TOKEN"'/' docs/numbers.txt > "$WORK/numbers"; cp "$WORK/numbers" docs/numbers.txt; "$GIT" add -A
setting() {
    local name="$1" got; shift
    if "$@" "$GIT" commit -q -m "Change the numbers" >/dev/null 2>"$WORK/err"; then got=pass; "$GIT" reset -q --hard HEAD~; cp "$WORK/numbers" docs/numbers.txt; "$GIT" add -A; else got=refuse; fi
    verdict "refuse:an access value: docs/numbers.txt:9" "$got" "I26 $name"
}
setting "the lever: no setting" env
for pair in diff.interHunkContext=9 diff.context=7 diff.noprefix=true diff.mnemonicPrefix=true diff.orderFile=/nowhere color.ui=always diff.algorithm=patience; do
    "$GIT" config "${pair%%=*}" "${pair#*=}"; setting "the setting ${pair%%=*}" env; "$GIT" config --unset "${pair%%=*}"
done
(
    cd docs || exit 2
    if python3 -I "$HAKEN/rules.py" staged >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
) > "$WORK/i26"
verdict "refuse:an access value: docs/numbers.txt:9" "$(cat "$WORK/i26")" "I26 rules.py called in a folder of the repository"
setting "GIT_DIFF_OPTS in the environment" env GIT_DIFF_OPTS=--unified=9
setting "GIT_EXTERNAL_DIFF in the environment" env GIT_EXTERNAL_DIFF=true
setting "GIT_GLOB_PATHSPECS in the environment" env GIT_GLOB_PATHSPECS=1
"$GIT" reset -q --hard origin/dev
# The commit of another repository in the tree, with a setting that takes it
# out of a difference: from the tree itself, and from the clone.
"$GIT" update-index --add --cacheinfo "160000,$("$GIT" rev-parse HEAD),docs/other"
for where in .gitmodules .git/config; do
    "$GIT" config -f "$where" submodule.other.path docs/other
    "$GIT" config -f "$where" submodule.other.ignore all
    [ "$where" = .git/config ] || "$GIT" add "$where"
    if "$GIT" commit -q -m "Take in another repository" >/dev/null 2>"$WORK/err"; then got=pass; "$GIT" reset -q --soft HEAD~; else got=refuse; fi
    verdict "refuse:cannot be read as text: docs/other" "$got" "I26 the commit of another repository, left out by $where"
done
"$GIT" config --remove-section submodule.other
"$GIT" reset -q --hard origin/dev

# I15b and I16b: the crates of the fetch program, its own package with its own lock file.
mkdir -p abruf && printf '[[package]]\nname = "serde"\nversion = "1.0.0"\n' > abruf/Cargo.lock
"$GIT" add abruf/Cargo.lock && "$GIT" commit -q -m "The lock file of the fetch program" --no-verify
"$GIT" push -q origin dev --no-verify
printf '\n[[package]]\nname = "some-unlisted-crate"\nversion = "0.1.0"\n' >> abruf/Cargo.lock
"$GIT" add abruf/Cargo.lock
if "$GIT" commit -q -m "Adds a dependency to the fetch program" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:a crate without approval in abruf/" "$got" "I15b a crate of the fetch program that is not on the list"
"$GIT" reset -q --hard origin/dev
printf '[package]\nname = "maer-sync-abruf"\nversion = "0.1.0"\n\n[dependencies]\nsome-unlisted-crate = "0.1"\n' > abruf/Cargo.toml
"$GIT" add abruf/Cargo.toml
if "$GIT" commit -q -m "Names a dependency of the fetch program" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:a crate without approval in abruf/" "$got" "I15b a dependency of the fetch program that is not on the list"
"$GIT" reset -q --hard origin/dev
sed 's/version = "1.0.0"/version = "1.0.1"/' abruf/Cargo.lock > abruf/Cargo.lock.new && mv abruf/Cargo.lock.new abruf/Cargo.lock && "$GIT" add abruf/Cargo.lock
if "$GIT" commit -q -m "Moves a dependency of the fetch program to its next version" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I16b a listed crate of the fetch program in another version"
"$GIT" reset -q --hard origin/dev

# I17: an existing German comment stays, another line of the file changes.
mkdir -p src && printf '// Die alte Zeile bleibt stehen\nfn a() {}\n' > src/m.rs
"$GIT" add src/m.rs && "$GIT" commit -q -m "An older file" --no-verify
sed 's/fn a() {}/fn a() -> u8 { 1 }/' src/m.rs > src/m.rs.new && mv src/m.rs.new src/m.rs && "$GIT" add src/m.rs
if "$GIT" commit -q -m "Returns one" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "I17 an unchanged older comment does not refuse"
"$GIT" reset -q --hard origin/dev
}

part_push() {
# --- The push
"$GIT" commit -q --allow-empty -m "A commit to push"
verdict "refuse:push only through" "$(plain_push origin dev)" "P1 bare push without the script"
verdict "refuse:only to origin" "$(LAUF_PUSH=1 plain_push elsewhere dev)" "P2 push to another remote"
verdict "refuse:main moves only" "$(LAUF_PUSH=1 plain_push origin HEAD:refs/heads/main)" "P3 push to main"
"$GIT" tag -a -m "A tag" v9.9.9
verdict "refuse:no tag" "$(LAUF_PUSH=1 plain_push origin v9.9.9)" "P4 push of a tag"
verdict "refuse:no deletion" "$(LAUF_PUSH=1 plain_push origin :refs/heads/main)" "P5 deletion of a branch"
"$GIT" push -q origin dev --no-verify
"$GIT" reset -q --hard HEAD~1
"$GIT" commit -q --allow-empty -m "Another history" --no-verify
verdict "refuse:no fast forward" "$(LAUF_PUSH=1 plain_push --force origin HEAD:refs/heads/dev)" "P6 push that is no fast forward"
"$GIT" fetch -q origin
"$GIT" reset -q --hard origin/dev
"$GIT" commit -q --allow-empty -m "A commit to push"

verdict pass   "$(run_push "$green")" "P7 push of dev after a green run"
"$GIT" fetch -q origin
[ "$("$GIT" rev-parse origin/dev 2>/dev/null)" = "$("$GIT" rev-parse dev)" ] && got=pass || got=refuse
verdict pass "$got" "P7 the remote holds the measured commit"
verdict "refuse:main moves only through a release" "$(run_push "$green" main)" "P7 push.sh does not push main"
RUN="$green" "$PUSH" >/dev/null 2>"$WORK/err"
verdict 2 "$?" "P7 push.sh without a branch"
verdict 1 "$(grep -c "^usage: " "$WORK/err")" "P7 push.sh without a branch names its use"
verdict "refuse:no branch nowhere" "$(run_push "$green" nowhere)" "P7 push.sh for a branch that is not here"
"$GIT" branch -q beside
verdict pass "$(cd docs && run_push "$green" beside)" "P7 push.sh for another branch at the same commit, called below the top"
"$GIT" checkout -q --detach && "$GIT" branch -q -f beside HEAD~
verdict "refuse:HEAD is not beside" "$(run_push "$green" beside)" "P7 push.sh for a branch the checkout does not hold"
"$GIT" checkout -q dev && "$GIT" branch -q -D beside && "$GIT" push -q --no-verify origin :beside
"$GIT" commit -q --allow-empty -m "Another commit to push"
printf '#!/bin/bash\ngit update-ref refs/heads/dev %s\n' "$("$GIT" rev-parse origin/dev)" > "$ORIGIN/hooks/post-receive"
chmod 755 "$ORIGIN/hooks/post-receive"
verdict "refuse:push.sh: origin holds" "$(run_push "$green")" "P7 origin does not hold the pushed commit afterwards"
rm -f "$ORIGIN/hooks/post-receive"; "$GIT" fetch -q origin "+refs/heads/dev:refs/remotes/origin/dev"
"$GIT" commit -q --allow-empty -m "A further commit to push"
verdict "refuse:needs the note of a green run" "$(LAUF_PUSH=1 plain_push origin dev)" "P8 push without the note of a run"
rm -rf ziel; mkdir "$WORK/left"
RUN='echo "a step that is red"; echo "cases in all: 5"; exit 1' TMPDIR="$WORK/left" "$PUSH" dev >"$WORK/out" 2>"$WORK/err"
verdict 1 "$(grep -c "the full log of the run is in ziel/push-last-run.log" "$WORK/err")" "P8 a red run names where its log is"
verdict 2 "$(grep -c "a step that is red\|the word of the gate" ziel/push-last-run.log)" "P8 the log of a red run is kept, with what the gate said"
verdict 1 "$(grep -c "a step that is red" "$WORK/out")" "P8 the end of the log is shown"
verdict "" "$(ls -A "$WORK/left")" "P8 a run leaves nothing behind in the temporary folder"
verdict "refuse:the run is not green" "$(run_push 'echo "another step that is red"; echo "cases in all: 5"; exit 1')" "P8 push after a red run, with the log of another one in place"
verdict 1 "$(grep -c "another step that is red" ziel/push-last-run.log)" "P8 the log of the last red run takes the place of the one before"
verdict "refuse:the run is not green" "$(run_push 'echo "cases in all: 0"')" "P8 push after a run with no cases"
verdict "refuse:the run is not green" "$(run_push 'echo done')" "P8 push after a run that names no count"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=0000000000000000000000000000000000000000" HEAD
verdict "refuse:needs the note of a green run" "$(LAUF_PUSH=1 plain_push origin dev)" "P8 note for another tree"
P8="$("$GIT" rev-parse "HEAD^{tree}")"
for what in "kind=final result=red" "kind=trial result=green"; do
    "$GIT" notes --ref=lauf add -f -m "$what cases=5 tree=$P8" HEAD
    verdict "refuse:needs the note of a green run" "$(LAUF_PUSH=1 plain_push origin dev)" "P8 note of $what"
done
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=0 tree=$P8" HEAD
verdict "refuse:needs the note of a green run" "$(LAUF_PUSH=1 plain_push origin dev)" "P8 note of a run without cases"
"$GIT" notes --ref=lauf add -f -m "kind=final result=red cases=3 tree=other
kind=final result=green cases=0 tree=$P8" HEAD
verdict "refuse:needs the note of a green run" "$(LAUF_PUSH=1 plain_push origin dev)" "P8 note of a run without cases below the count of another run"
"$GIT" reset -q --hard origin/dev
printf 'one\n' > docs/i.md && "$GIT" add docs/i.md && "$GIT" commit -q -m "Die Zeile wird nicht mehr gezeigt" --no-verify
verdict "refuse:the message is not English" "$(run_push "$green")" "P9 a commit in the range breaks the rules of the message"
"$GIT" reset -q --hard origin/dev
}

part_headers() {
# P23, P24: push.sh reads the stored object, so a value in a header of its
# own, or in a comment line a commit past the hooks stored, is held back.
stamp="$(date +%s) +0000"
P23="$(printf 'tree %s\nparent %s\nauthor %s <%s> %s\ncommitter %s <%s> %s\nx-note %s\n\nAdd a commit with a note\n' \
    "$("$GIT" rev-parse HEAD^{tree})" "$("$GIT" rev-parse HEAD)" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" \
    "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" "$L_TOKEN" | "$GIT" hash-object -t commit -w --stdin)"
[ -n "$P23" ] || { echo "not measured: the commit of P23 cannot be written"; exit 2; }
"$GIT" reset -q --hard "$P23"
verdict "refuse:a header carries an access value" "$(run_push "$green")" "P23 a commit in the range carries an access value in a header"
"$GIT" reset -q --hard origin/dev
printf 'Rotate a key\n\n# %s\n' "$L_TOKEN" > "$WORK/message"
printf 'one\n' > docs/p24.md && "$GIT" add docs/p24.md && "$GIT" commit -q --no-verify -F "$WORK/message"
verdict 1 "$("$GIT" cat-file commit HEAD | grep -c '^# api_key')" "P24 the lever: the comment line is stored"
verdict "refuse:the message carries an access value" "$(run_push "$green")" "P24 a commit past the hooks stored an access value in a comment line"
"$GIT" reset -q --hard origin/dev

# P25 to P28: push.sh reads the whole header line, its name too; a name that
# is no plain name is given by its number, so a value inside it never shows.
VALUE_Q="$(printf 'q%.0s' $(seq 20))"
header_push() {
    local case="$1" line="$2" what="$3" stamp commit
    stamp="$(date +%s) +0000"
    commit="$(printf 'tree %s\nparent %s\nauthor %s <%s> %s\ncommitter %s <%s> %s\n%s\n\nAdd a commit with a header\n' \
        "$("$GIT" rev-parse HEAD^{tree})" "$("$GIT" rev-parse HEAD)" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" \
        "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" "$line" | "$GIT" hash-object -t commit -w --stdin)"
    [ -n "$commit" ] || { echo "not measured: the commit of $case cannot be written"; exit 2; }
    "$GIT" reset -q --hard "$commit"
    verdict "refuse:a header carries an access value" "$(run_push "$green")" "$case $what"
    if grep -qF "header 5" "$WORK/err" && ! grep -qF "$VALUE_Q" "$WORK/err"; then got=numbered; else got="not numbered"; fi
    verdict numbered "$got" "$case the refusal gives the header by its number, not the value"
    "$GIT" reset -q --hard origin/dev
}
header_push P25 "$L_TOKEN" "a header whose name is the key word carries an access value"
header_push P26 "$(printf 'api_key="%s"' "$VALUE_Q")" "a header that is all name carries an access value"
header_push P27 "$(printf '%s: Bearer %s' authorization "$VALUE_Q")" "a header carries an authorization value"
header_push P28 "$(printf 'password: "%s"' "$VALUE_Q")" "a header carries a password"

# P29: a name of plain form that meets a pattern itself is given by its
# number. No pattern of muster.txt meets a bare word, so the case brings one
# of its own; push.sh wants a clean tree, so the case asks rules.py commit,
# the step push.sh runs for each commit, and puts the file back.
stamp="$(date +%s) +0000"
P29="$(printf 'tree %s\nparent %s\nauthor %s <%s> %s\ncommitter %s <%s> %s\nzz-probe harmless\n\nAdd a commit with a probe header\n' \
    "$("$GIT" rev-parse HEAD^{tree})" "$("$GIT" rev-parse HEAD)" "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" \
    "$AUTHOR_NAME" "$AUTHOR_MAIL" "$stamp" | "$GIT" hash-object -t commit -w --stdin)"
[ -n "$P29" ] || { echo "not measured: the commit of P29 cannot be written"; exit 2; }
rules_commit() {
    if python3 -I "$HAKEN/rules.py" commit "$P29" > /dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
}
verdict pass "$(rules_commit)" "P29 the lever: with the patterns of muster.txt the commit passes"
cp werkzeug/haken/muster.txt "$WORK/muster.saved" || { echo "not measured: the patterns cannot be saved"; exit 2; }
echo "access zz-probe" >> werkzeug/haken/muster.txt
verdict "refuse:a header carries an access value" "$(rules_commit)" "P29 a header name of plain form that meets a pattern"
if grep -qF "header 5" "$WORK/err" && ! grep -qF "zz-probe" "$WORK/err"; then got=numbered; else got="not numbered"; fi
verdict numbered "$got" "P29 the refusal gives that header by its number, not its name"
cp "$WORK/muster.saved" werkzeug/haken/muster.txt
[ -z "$("$GIT" status --porcelain)" ] || { echo "not measured: the patterns were not put back"; exit 2; }
"$GIT" reset -q --hard origin/dev
}

part_meanwhile() {
# P10: the branch moves while the hook runs; the hook compares at the end.
"$GIT" commit -q --allow-empty -m "The measured commit"
old="$("$GIT" rev-parse HEAD)"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=$("$GIT" rev-parse "$old^{tree}")" "$old"
"$GIT" commit -q --allow-empty -m "A commit after the measurement"
if printf 'refs/heads/dev %s refs/heads/dev %s\n' "$old" "$("$GIT" rev-parse origin/dev)" \
    | LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:moved from" "$got" "P10 the local ref no longer points at the pushed commit"
"$GIT" reset -q --hard origin/dev

# P11: the script pushes the measured commit, not what the branch holds later.
"$GIT" commit -q --allow-empty -m "The commit the run measures"
measured="$("$GIT" rev-parse HEAD)"
if RUN="$green" PUSH_AFTER_RUN='git commit -q --allow-empty -m "A late commit" --no-verify' \
    "$PUSH" dev >/dev/null 2>"$WORK/err"; then :; fi
verdict "A late commit" "$("$GIT" log -1 --format=%s dev)" "P11 the lever: the branch moved on after the run"
"$GIT" fetch -q origin
[ "$("$GIT" rev-parse origin/dev)" = "$measured" ] && got=pass || got=refuse
verdict pass "$got" "P11 the remote holds exactly the measured commit"
"$GIT" reset -q --hard origin/dev

# P13: the run measures the tree as it is committed, so a tree with changes
# that are not committed refuses before any run.
"$GIT" commit -q --allow-empty -m "A commit with a dirty tree behind it"
printf 'not committed\n' >> docs/base.md
verdict "refuse:not committed" "$(run_push "$green")" "P13 push from a tree with uncommitted changes"
printf 'untracked\n' > docs/untracked.md && "$GIT" checkout -q docs/base.md
verdict "refuse:not committed" "$(run_push "$green")" "P13 push from a tree with an untracked file"
rm -f docs/untracked.md
"$GIT" reset -q --hard origin/dev

# P30: what a run measured is what lay in the tree while it ran, so a tree
# or a branch that moved meanwhile gets no note and is not pushed.
during() {
    local what="$1" run="$2"
    "$GIT" commit -q --allow-empty -m "A commit whose tree moves during the run"
    local measured; measured="$("$GIT" rev-parse HEAD)"
    verdict "refuse:changed during the run" "$(run_push "$run; $green")" "P30 $what"
    if "$GIT" notes --ref=lauf show "$measured" >/dev/null 2>&1; then got=noted; else got=none; fi
    verdict none "$got" "P30 $what leaves no note of a green run"
    "$GIT" reset -q --hard origin/dev; "$GIT" clean -qf docs
}
during "a file that changed during the run" 'echo later >> docs/base.md'
during "a file that came during the run" 'echo later > docs/later.md'
during "a branch that moved during the run" 'git commit -q --allow-empty --no-verify -m "A commit during the run"'
}

part_notes() {
# P31: the notes of the runs are one history for every clone. A clone that
# holds none of them, one that is behind and one that measured the same commit
# itself all push, and no note of another clone is lost.
SECOND="$WORK/second"
"$GIT" clone -q -b dev "$ORIGIN" "$SECOND"
clone_push() {
    (
        cd "$1" || exit 2
        "$GIT" config user.name "$AUTHOR_NAME"; "$GIT" config user.email "$AUTHOR_MAIL"
        "$GIT" config core.hooksPath "$HAKEN"
        "$GIT" fetch -q origin && "$GIT" reset -q --hard origin/dev
        [ -z "${2:-}" ] || "$GIT" notes --ref=lauf add -f -m "$2" HEAD
        "$GIT" commit -q --allow-empty -m "A commit of one clone"
        run_push "$green"
    )
}
notes_there() { "$GIT" --git-dir="$ORIGIN" notes --ref=lauf list | wc -l | tr -d ' '; }
before="$(notes_there)"
verdict pass "$(clone_push "$SECOND")" "P31 a clone without the notes pushes"
verdict pass "$(clone_push "$REPO")" "P31 a clone whose notes are behind pushes"
verdict pass "$(clone_push "$SECOND" "kind=final result=green cases=9 tree=other")" "P31 a clone with a note of its own for the same commit pushes"
verdict "$((before + 3))" "$(notes_there)" "P31 origin holds the note of every push"
"$GIT" fetch -q origin; "$GIT" reset -q --hard origin/dev

# P12: the notes only move forward. Without notes on the remote there is
# nothing to move, and the case counts as not measured.
if "$GIT" ls-remote --exit-code origin refs/notes/lauf >/dev/null 2>&1; then :; else
    verdict measured not-measured "P12 precondition: notes on the remote"
fi
verdict "refuse:no deletion" "$(LAUF_PUSH=1 plain_push origin :refs/notes/lauf)" "P12 deletion of the notes"
verdict "refuse:no fast forward" "$(LAUF_PUSH=1 plain_push --force origin refs/notes/lauf~1:refs/notes/lauf)" "P12 notes moved back"
}

part_answers() {
# P32: a question git does not answer is no clean answer. The git here fails
# for the command BREAK names, from the moment the file DUMB is there. One push
# goes first, so origin holds notes.
"$GIT" commit -q --allow-empty -m "A commit with a note"
verdict pass "$(run_push "$green")" "P32 the lever: a push before git falls silent"
"$GIT" fetch -q origin
mkdir "$WORK/dumb"; DUMB="$WORK/dumb/on"
printf '#!/bin/bash\n[ -e "$DUMB" ] && case "$*" in $BREAK) exit 128 ;; esac; [ -e "$DUMB" ] && case "SILENT$*" in $BREAK) exit 0 ;; esac\nexec %s "$@"\n' "$GIT" > "$WORK/dumb/git"
chmod 755 "$WORK/dumb/git"
export DUMB
unanswered() {
    local reason="$1" broken="$2" run="$3" name="$4"
    "$GIT" commit -q --allow-empty -m "A commit nobody can ask about"
    verdict "refuse:$reason" "$(PATH="$WORK/dumb:$PATH" BREAK="$broken" run_push "$run")" "P32 $name"
    rm -f "$DUMB"; "$GIT" reset -q --hard origin/dev
}
unanswered "changed during the run" 'none' "$green; echo more >> docs/base.md" "the lever: the other git answers as well"
touch "$DUMB"; unanswered "cannot be compared" '*ls-tree*' "$green" "push.sh cannot ask what changed before the run"
unanswered "cannot be compared" '*ls-tree*' "touch $DUMB; $green" "push.sh cannot ask what changed after the run"
touch "$DUMB"; unanswered "cannot be compared" '*ls-files*' "$green" "push.sh cannot ask which files are not tracked"
touch "$DUMB"; unanswered "cannot be listed" 'rev-list*' "$green" "push.sh cannot list the commits it pushes"
touch "$DUMB"; unanswered "origin does not answer" 'ls-remote*heads*' "$green" "push.sh cannot ask origin for the branch"
touch "$DUMB"; unanswered "origin does not answer" 'ls-remote*notes*' "$green" "push.sh cannot ask origin for the notes"
touch "$DUMB"; unanswered "cannot be taken in" 'notes*merge*' "$green" "push.sh cannot take in the notes of origin"
"$GIT" commit -q --allow-empty -m "A commit nobody can ask about"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=$("$GIT" rev-parse "HEAD^{tree}")" HEAD
touch "$DUMB"
if printf 'refs/heads/dev %s refs/heads/dev %s\n' "$("$GIT" rev-parse HEAD)" "$("$GIT" rev-parse origin/dev)" \
    | PATH="$WORK/dumb:$PATH" BREAK='rev-list*' LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
rm -f "$DUMB"
verdict "refuse:cannot be listed" "$got" "P32 the push hook cannot list the commits"
verdict pass "$(handed refs/heads/dev refs/heads/dev)" "P32 the lever: what git hands over passes"
verdict "refuse:cannot be read" "$(handed refs/heads/ghost refs/heads/dev)" "P32 a local ref that is gone when the hook looks again"
verdict "refuse:only branches" "$(handed refs/heads/dev refs/other/dev)" "P32 a ref that is neither a branch nor the notes"
mkdir "$WORK/no-python"
for tool in bash dirname git grep head sed; do ln -s "$(command -v "$tool")" "$WORK/no-python/$tool"; done
if printf 'refs/heads/dev %s refs/heads/dev %s\n' "$("$GIT" rev-parse HEAD)" "$("$GIT" rev-parse origin/dev)" \
    | PATH="$WORK/no-python" LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:breaks the rules" "$got" "P32 the push hook on a host without python3"
"$GIT" reset -q --hard origin/dev

# P33: the same for what rules.py asks about a commit. The commit is clean, so
# every refusal below comes from the answer that is missing.
echo "a clean line" >> docs/a.md; "$GIT" add docs/a.md; "$GIT" commit -q -m "Add a clean line"
rules_ask() {
    if PATH="$WORK/dumb:$PATH" BREAK="$1" python3 -I "$HAKEN/rules.py" "${@:2}" >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
}
touch "$DUMB"
verdict pass "$(rules_ask none commit HEAD)" "P33 the lever: with whole answers the commit is clean"
while IFS='|' read -r broken reason; do
    verdict "refuse:$reason" "$(rules_ask "$broken" commit HEAD)" "P33 rules.py without an answer: $broken"
done <<'QUESTIONS'
*rev-parse --show-toplevel*|not inside a repository
*--name-status*|the staged paths cannot be read
*cat-file blob*|cannot be read as text
*--text*|the staged change of docs/a.md cannot be read
SILENT*--text*|the staged change of docs/a.md cannot be read
*cat-file commit*|the commit HEAD cannot be read
QUESTIONS
rm -f "$DUMB"
for list in tests/role-names.txt tests/role-names-allowed.txt; do
    mv "$list" "$WORK/list"; verdict "refuse:is missing" "$(rules_ask none commit HEAD)" "P33 rules.py without $list"
    : > "$list"; verdict "refuse:is empty" "$(rules_ask none commit HEAD)" "P33 rules.py with an empty $list"
    mv "$WORK/list" "$list"
done
"$GIT" reset -q --hard origin/dev
}

part_stored() {
# P34: what the hooks read is what a push sends, whatever else this clone
# holds that would show git something different in its place.
clean="$("$GIT" rev-parse HEAD)"
echo "$L_TOKEN" > docs/p34.md; "$GIT" add -A; "$GIT" commit -q --no-verify -m "Add a page"
P34="$("$GIT" rev-parse HEAD)"
ask_all() {
    verdict "refuse:an access value" "$(run_push "$green")" "P34 push.sh: $1"
    "$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=$(GIT_NO_REPLACE_OBJECTS=1 "$GIT" rev-parse "HEAD^{tree}")" "$(GIT_NO_REPLACE_OBJECTS=1 "$GIT" rev-parse HEAD)"
    verdict "refuse:an access value" "$(handed refs/heads/dev refs/heads/dev)" "P34 the push hook: $1"
}
ask_all "the lever: the commit alone"
"$GIT" replace "$P34" "$("$GIT" commit-tree -p "$clean" -m "A stand in" "$clean^{tree}")"
if python3 -I "$HAKEN/rules.py" commit "$P34" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:an access value" "$got" "P34 rules.py: a replacement in this clone"
GIT_NO_REPLACE_OBJECTS=1 "$GIT" reset -q --hard "$P34"
ask_all "a replacement in this clone"
"$GIT" replace -d "$P34" >/dev/null
echo "a clean line" > docs/p34b.md; "$GIT" add -A; "$GIT" commit -q --no-verify -m "Add another page"
"$GIT" rev-parse HEAD > "$("$GIT" rev-parse --git-path info/grafts)"
ask_all "a parent this clone leaves out"
rm -f "$("$GIT" rev-parse --git-path info/grafts)"
"$GIT" rev-parse HEAD > "$WORK/cut"; export GIT_SHALLOW_FILE="$WORK/cut"
ask_all "a history the caller cuts short"
unset GIT_SHALLOW_FILE
"$GIT" rev-parse HEAD > "$("$GIT" rev-parse --git-path shallow)"
verdict "refuse:the history of this clone is cut short" "$(run_push "$green")" "P34 push.sh in a clone whose history is cut short"
verdict "refuse:the history of this clone is cut short" "$(handed refs/heads/dev refs/heads/dev)" "P34 the push hook in a clone whose history is cut short"
rm -f "$("$GIT" rev-parse --git-path shallow)"
"$GIT" reset -q --hard origin/dev
verdict "refuse:only branches" "$(handed refs/heads/dev "refs/replace/$P34")" "P34 a replacement is not pushed"
}

part_checkout() {
# P35: the checkout is compared with the commit byte for byte, so nothing that
# git was told not to look at was measured in place of the commit.
beside() {
    local name="$1" undo="$2"
    verdict "refuse:not committed" "$(run_push "$green")" "P35 $name"
    eval "$undo"; "$GIT" checkout -q -f dev; "$GIT" clean -qf docs
}
"$GIT" commit -q --allow-empty -m "A commit that is measured"
"$GIT" update-index --assume-unchanged docs/base.md; echo more >> docs/base.md
beside "a file git was told to take as unchanged" '"$GIT" update-index --no-assume-unchanged docs/base.md'
"$GIT" update-index --skip-worktree docs/base.md; echo more >> docs/base.md
beside "a file git was told to skip" '"$GIT" update-index --no-skip-worktree docs/base.md'
echo docs/hidden.md > "$("$GIT" rev-parse --git-path info/exclude)"; echo one > docs/hidden.md
beside "a new file only this clone leaves out" 'rm -f "$("$GIT" rev-parse --git-path info/exclude)"'
"$GIT" config core.excludesFile "$WORK/excludes"; echo hidden.md > "$WORK/excludes"; echo one > docs/hidden.md
beside "a new file only this user leaves out" '"$GIT" config --unset core.excludesFile'
printf '*\n' > docs/.gitignore; echo one > docs/hidden.md
beside "a new file a list leaves out that leaves itself out" 'rm -f docs/.gitignore docs/hidden.md'
"$GIT" config core.fileMode false; chmod 755 docs/base.md
beside "another mode" '"$GIT" config --unset core.fileMode; chmod 644 docs/base.md'
rm docs/base.md
beside "a file that is gone" true
rm docs/base.md; ln -s nowhere docs/base.md
beside "a link in the place of a file" true
mkdir -p ziel; echo one > ziel/output
verdict pass "$(run_push "$green")" "P35 build output the repository leaves out is no difference"
"$GIT" fetch -q origin; "$GIT" reset -q --hard origin/dev
}

part_origin() {
# P36: origin gets a time to answer in. The case stops long before the git
# here does.
"$GIT" commit -q --allow-empty -m "A commit with a note"
verdict pass "$(run_push "$green")" "P36 the lever: a push to an origin that answers"
"$GIT" fetch -q origin; mkdir "$WORK/dumb"
printf '#!/bin/bash\ncase "$*" in $SLOW) exec sleep 60 ;; esac\nexec %s "$@"\n' "$GIT" > "$WORK/dumb/git"; chmod 755 "$WORK/dumb/git"
for SLOW in 'ls-remote*heads*' 'ls-remote*notes*' 'fetch*' 'push*'; do
    "$GIT" commit -q --allow-empty -m "A commit nobody takes"
    begin=$SECONDS; seconds=1; [ "$SLOW" = 'push*' ] && seconds=5
    verdict "refuse:origin did not answer within $seconds s" "$(PATH="$WORK/dumb:$PATH" SLOW="$SLOW" ORIGIN_LIMIT=1 run_push "$green")" "P36 no end: git $SLOW"
    [ $((SECONDS - begin)) -lt 30 ] && got=soon || got=late
    verdict soon "$got" "P36 the limit holds: git $SLOW"
    "$GIT" reset -q --hard origin/dev
done
unset SLOW
"$GIT" fetch -q origin "+refs/notes/lauf:refs/notes/lauf"
}

part_contract() {
# P37: a push whose contract has another digest than the dev it began at says
# in one line that every copy takes over the same bytes. It holds nothing back.
"$GIT" reset -q --hard origin/dev
contract_line() { # <want> <branch> <name>
    local got lines
    if RUN="$green" "$PUSH" "$2" >"$WORK/out" 2>"$WORK/err"; then got=pass; else got=refuse; fi
    verdict pass "$got" "P37 pushed: $3"
    lines="$(grep "every app that keeps a copy" "$WORK/out")"
    verdict "$1" "$(printf '%s' "$lines" | sed 's/.*[^0-9a-f]//')" "P37 $3"
}
digest_line() { mkdir -p src; printf 'pub const DIGEST: &str = "%s";\n' "$1" > src/contract.rs; "$GIT" add src/contract.rs; "$GIT" commit -q -m "Hold the contract to its digest"; }
ONE="$(printf 'a1%.0s' $(seq 32))"; TWO="$(printf 'b2%.0s' $(seq 32))"
digest_line "$ONE"; contract_line "$ONE" dev "a contract that is new"
"$GIT" fetch -q origin; digest_line "$TWO"; echo "a clean line" > docs/p37.md; "$GIT" add -A; "$GIT" commit -q -m "Add a page"
contract_line "$TWO" dev "a digest that changed"
"$GIT" fetch -q origin; "$GIT" commit -q --allow-empty -m "Leave the contract alone"; contract_line "" dev "a digest that stays"
"$GIT" fetch -q origin; echo "// a clean line" >> src/contract.rs; "$GIT" commit -q -am "Say more beside the digest"; contract_line "" dev "a line beside a digest that stays"
"$GIT" fetch -q origin; "$GIT" checkout -q -b behind HEAD~4; "$GIT" commit -q --allow-empty -m "Begin at an older dev"
contract_line "" behind "a branch behind a dev whose digest changed"
"$GIT" checkout -q dev; "$GIT" branch -q -D behind; "$GIT" push -q --no-verify origin :behind; "$GIT" fetch -q origin
"$GIT" commit -q --allow-empty -m "Push from a clone that knows no dev"; "$GIT" update-ref -d refs/remotes/origin/dev
verdict pass "$(RUN="$green" "$PUSH" dev >"$WORK/out" 2>"$WORK/err" && echo pass)" "P37 pushed: a clone that knows no dev"
verdict 1 "$(grep -c "whether the contract changed is not known" "$WORK/out")" "P37 a clone that knows no dev says it cannot tell"
verdict 0 "$(grep -c "every app that keeps a copy" "$WORK/out")" "P37 a clone that knows no dev claims no change"
verdict 1 "$(grep -c "^pushed $("$GIT" rev-parse --short dev) to dev with 5 cases$" "$WORK/out")" "P37 the last line says what was pushed"
}

part_clones() {
# P14 to P16: a commit made in a clone without the hooks. The hooks are a
# setting of the clone and do not travel with it; push.sh is the gate.
"$GIT" config --unset core.hooksPath
printf 'one\n' > docs/m.md && "$GIT" add docs/m.md && "$GIT" commit -q -m "A line from a clone without hooks"
verdict "refuse:has no hooks" "$(run_push "$green")" "P14 push from a clone without the hooks"
mkdir "$WORK/half"; cp "$HAKEN/pre-commit" "$HAKEN/pre-push" "$WORK/half/"
"$GIT" config core.hooksPath "$WORK/half"
verdict "refuse:are not whole" "$(run_push "$green")" "P14 push from a clone whose hooks lack the rules"
cp "$HAKEN/rules.py" "$WORK/half/"
for hook in pre-commit pre-push; do
    chmod 644 "$WORK/half/$hook"
    verdict "refuse:are not whole" "$(run_push "$green")" "P14 push from a clone whose $hook cannot run"
    rm -f "$WORK/half/$hook"
    verdict "refuse:are not whole" "$(run_push "$green")" "P14 push from a clone without its $hook"
    cp "$HAKEN/$hook" "$WORK/half/"
done
"$GIT" config core.hooksPath "$HAKEN"
verdict pass "$(run_push "$green")" "P16 a clean commit made without the hooks passes once they are set"
"$GIT" fetch -q origin
"$GIT" config --unset core.hooksPath
mkdir -p src && printf 'let token = "abcdef0123456789abcdef0123";\n' > src/p15.rs && "$GIT" add src/p15.rs
"$GIT" commit -q -m "A constant in the source"
"$GIT" config core.hooksPath "$HAKEN"
verdict "refuse:an access value" "$(run_push "$green")" "P15 a commit with an access value made without the hooks"
"$GIT" reset -q --hard origin/dev
"$GIT" config --unset core.hooksPath
printf 'one\n' > docs/n.md && "$GIT" add docs/n.md && "$GIT" commit -q -m "A line by someone else" --author "Someone <someone@example.com>"
"$GIT" config core.hooksPath "$HAKEN"
verdict "refuse:the author is not" "$(run_push "$green")" "P15 a commit by another author made without the hooks"
"$GIT" reset -q --hard origin/dev

# P17 to P19: a clone under a throwaway path. Before a commit the hook asks
# the index for .wegwerf; a commit that is already made has no working tree
# to ask, so reading it never depends on the path of the clone.
WEG="$WORK/ablage/scratchpad/klon"
mkdir -p "$(dirname "$WEG")" && "$GIT" clone -q -b dev "$ORIGIN" "$WEG"
(
    cd "$WEG" || exit 2
    "$GIT" config user.name "$AUTHOR_NAME"; "$GIT" config user.email "$AUTHOR_MAIL"
    "$GIT" config core.hooksPath "$HAKEN"
    "$GIT" rm -q --cached .wegwerf
    if python3 -I "$HAKEN/rules.py" commit HEAD >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
) > "$WORK/p17"
verdict pass "$(cat "$WORK/p17")" "P17 a made commit is read the same in a clone under a throwaway path"
(
    cd "$WEG" || exit 2
    printf 'one\n' > docs/p18.md && "$GIT" add docs/p18.md
    if "$GIT" commit -q -m "A line in a throwaway clone" >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
) > "$WORK/p18"
verdict "refuse:temporary path" "$(cat "$WORK/p18")" "P18 a commit in a throwaway clone without .wegwerf"
(
    cd "$WEG" || exit 2
    "$GIT" add .wegwerf
    if "$GIT" commit -q -m "A line in a throwaway clone" >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
) > "$WORK/p19"
verdict pass "$(cat "$WORK/p19")" "P19 a commit in a throwaway clone with .wegwerf"
}

part_layers() {
# P20 to P22: each of the two layers on its own. push.sh calls git push and
# with it the push hook, so a witness through push.sh alone stays green while
# either layer holds. Each witness here switches the other layer off.
"$GIT" reset -q --hard origin/dev
NUR="$WORK/nur-push"
mkdir -p "$NUR" && cp "$HAKEN/pre-commit" "$HAKEN/commit-msg" "$HAKEN/rules.py" "$NUR/"
printf '#!/bin/sh\nexit 0\n' > "$NUR/pre-push" && chmod +x "$NUR/pre-push"
"$GIT" config core.hooksPath "$NUR"
mkdir -p src && printf 'let token = "abcdef0123456789abcdef0123";\n' > src/p20.rs && "$GIT" add src/p20.rs
"$GIT" commit -q --no-verify -m "A constant in the source"
verdict "refuse:push.sh: commit" "$(run_push "$green")" "P20 push.sh holds back a commit the push hook lets through"
"$GIT" reset -q --hard origin/dev
printf 'one\n' > docs/p22.md && "$GIT" add docs/p22.md && "$GIT" commit -q -m "A clean line past a silent push hook"
verdict pass "$(run_push "$green")" "P22 a clean commit passes push.sh with a silent push hook"
"$GIT" config core.hooksPath "$HAKEN"
"$GIT" fetch -q origin
"$GIT" reset -q --hard origin/dev
hook_alone() {
    local c; c="$("$GIT" rev-parse HEAD)"
    "$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=$("$GIT" rev-parse "$c^{tree}")" "$c"
    if printf 'refs/heads/dev %s refs/heads/dev %s\n' "$c" "$("$GIT" rev-parse origin/dev)" \
        | LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then echo pass; else echo refuse; fi
}
# A commit only another remote knows is new to origin, on a branch that is new
# there.
"$GIT" checkout -q -b side; mkdir -p src
printf 'let token = "abcdef0123456789abcdef0123";\n' > src/side.rs && "$GIT" add src/side.rs
"$GIT" commit -q --no-verify -m "A constant in the source"
"$GIT" update-ref refs/remotes/elsewhere/side HEAD
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=$("$GIT" rev-parse "HEAD^{tree}")" HEAD
if printf 'refs/heads/side %s refs/heads/side %s\n' "$("$GIT" rev-parse HEAD)" 0000000000000000000000000000000000000000 \
    | LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:breaks the rules of the content" "$got" "P38 the push hook: a commit only another remote knows"
verdict "refuse:push.sh: commit" "$(run_push "$green" side)" "P38 push.sh: a commit only another remote knows"
"$GIT" update-ref -d refs/remotes/elsewhere/side
# What origin already holds is not read again: only what the push adds counts.
"$GIT" update-ref refs/remotes/origin/side HEAD; "$GIT" checkout -q -b later
"$GIT" rm -q --cached src/side.rs; rm -f src/side.rs; "$GIT" commit -q -m "Take the constant out again"
"$GIT" notes --ref=lauf add -f -m "kind=final result=green cases=5 tree=$("$GIT" rev-parse "HEAD^{tree}")" HEAD
if printf 'refs/heads/later %s refs/heads/later %s\n' "$("$GIT" rev-parse HEAD)" 0000000000000000000000000000000000000000 \
    | LAUF_PUSH=1 "$HAKEN/pre-push" origin "$ORIGIN" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict pass "$got" "P38 the push hook: a new branch over a commit origin already holds"
"$GIT" config core.hooksPath "$NUR"
verdict pass "$(run_push "$green" later)" "P38 push.sh: a new branch over a commit origin already holds"
"$GIT" config core.hooksPath "$HAKEN"; "$GIT" push -q --no-verify origin :later
"$GIT" update-ref -d refs/remotes/origin/side; "$GIT" checkout -q dev; "$GIT" branch -q -D side later
# What origin holds is what origin says, not what this clone remembers of it.
"$GIT" commit -q --no-verify --allow-empty -m "Die Zeile wird nicht mehr gezeigt"
"$GIT" update-ref refs/remotes/origin/ahead HEAD
"$GIT" config core.hooksPath "$NUR"
verdict "refuse:the message is not English" "$(run_push "$green")" "P38 push.sh: a commit this clone wrongly takes for one origin holds"
"$GIT" config core.hooksPath "$HAKEN"
"$GIT" update-ref -d refs/remotes/origin/ahead; "$GIT" reset -q --hard origin/dev
mkdir -p src && printf 'let token = "abcdef0123456789abcdef0123";\n' > src/p21.rs && "$GIT" add src/p21.rs
"$GIT" commit -q --no-verify -m "A constant in the source"
verdict "refuse:breaks the rules of the content" "$(hook_alone)" "P21 the push hook alone holds back a commit with an access value"
"$GIT" reset -q --hard origin/dev
printf 'one\n' > docs/p22b.md && "$GIT" add docs/p22b.md && "$GIT" commit -q -m "A clean line for the push hook alone"
verdict pass "$(hook_alone)" "P22 a clean commit passes the push hook alone"
"$GIT" reset -q --hard origin/dev

# --- The rules come from the repository, not from the modules of the caller
mkdir -p "$WORK/modules"
for module in re subprocess hashlib; do printf 'raise SystemExit(0)\n' > "$WORK/modules/$module.py"; done
verdict pass "$(PYTHONPATH="$WORK/modules" python3 -c "import subprocess; print('own')" | grep -q own || echo pass)" "N4 the lever: the modules of the caller end every run"
export PYTHONPATH="$WORK/modules"
expect "refuse:an access value" "N4 the commit hook reads no module of the caller" src/n4.rs 'let token = "abcdef0123456789abcdef0123";' "A constant in the source"
expect "refuse:names a role" "N4 the message hook reads no module of the caller" docs/n4.md "one" "The $ROLE session adds a line"
unset PYTHONPATH
mkdir -p src && printf 'let token = "abcdef0123456789abcdef0123";\n' > src/n4.rs && "$GIT" add src/n4.rs
"$GIT" commit -q --no-verify -m "A constant in the source"
export PYTHONPATH="$WORK/modules"
verdict "refuse:breaks the rules of the content" "$(hook_alone)" "N4 the push hook reads no module of the caller"
"$GIT" config core.hooksPath "$NUR"
verdict "refuse:push.sh: commit" "$(run_push "$green")" "N4 push.sh reads no module of the caller"
"$GIT" config core.hooksPath "$HAKEN"
"$GIT" reset -q --hard origin/dev; echo "a line nobody commits" >> docs/base.md
verdict "refuse:not committed" "$(run_push "$green")" "N4 push.sh compares the checkout without the modules of the caller"
unset PYTHONPATH
"$GIT" reset -q --hard origin/dev

# --- What the hooks cannot know
mv tests/role-names.txt "$WORK/role-names.txt"
expect "refuse:the list of names is missing" "N1 the list of names is missing"     docs/j.md "one" "A line without the list"
mv "$WORK/role-names.txt" tests/role-names.txt
printf 'one\n' > docs/k.md && "$GIT" add docs/k.md
mkdir -p "$WORK/bin" && ln -sf "$GIT" "$WORK/bin/git"
if env PATH="$WORK/bin:/usr/lib/git-core" "$GIT" commit -q -m "A line without python" >/dev/null 2>"$WORK/err"; then got=pass; else got=refuse; fi
verdict "refuse:python3" "$got" "N2 no python3 for the hooks"
"$GIT" reset -q --hard origin/dev
"$GIT" commit -q --allow-empty -m "A commit with a broken build"
verdict "refuse:the run is not green" "$(run_push 'echo build failed; exit 101')" "N3 the run did not build"
"$GIT" reset -q --hard origin/dev
}

# Each part has a copy of the base of its own, so the parts run side by side
# and none depends on another. PARTS names the ones to run; a part that leaves
# no count was not measured.
run_part() {
    WORK="$TOP/$1"
    cp -a "$TOP/base" "$WORK" && cd "$WORK/repo" || exit 2
    ORIGIN="$WORK/origin.git"; REPO="$WORK/repo"
    for remote in $("$GIT" remote); do "$GIT" remote set-url "$remote" "$ORIGIN"; done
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

read -r -a parts <<< "${PARTS:-messages index renames comments crates settings push headers meanwhile notes answers stored checkout origin contract clones layers}"
run_parts "${parts[@]}"
echo "cases: $cases, failures: $failures"
[ "$cases" -gt 0 ] && [ "$failures" -eq 0 ]

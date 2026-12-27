#!/bin/bash
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# server-tor.sh: the gate of the server, installed in Forgejo as
# hooks/pre-receive.d/20-regeln of maer-sync.git with the patterns beside it
# as 20-regeln.muster (not executable, so Forgejo does not run it as a hook).
# It reads every push, whatever clone it comes from, and refuses it whole
# when one rule breaks:
#   - a file no commit may carry, or a path with a control character;
#   - an access value in an added line of any new commit, after the patterns
#     of werkzeug/haken/muster.txt, read as rules.py reads them;
#   - a file, a commit or a tag with a NUL byte, behind which the tools here
#     read nothing, and a commit that names an encoding of its own;
#   - a replacement of an object, new or moved (refs/replace);
#   - an author or a committer other than the agreed one;
#   - an attribution trailer or an access value in the message of a new
#     commit or of a new annotated tag, and an access value in any header
#     of either (a mergetag header carries a whole tag);
#   - a new annotated tag whose tagger is not the agreed one;
#   - a tag whose target, past every tag object, is no commit;
#   - the deletion of dev, or a push to dev that is not a fast-forward;
#   - a head of a branch other than main without the note of a green run of
#     push.sh for exactly its tree, with at least one case;
#   - a head of main, or the commit of a new tag, without that note or without
#     the note that every document of docs/documents.txt was checked in the
#     form it has there and no code changed after it was read (see
#     check_documents). Who may move main and tags at all, the protection
#     rules of the server say.
# A new commit is one that no branch and no tag of the server reaches before
# the push (git rev-list --not --branches --tags), on a branch and on a tag
# alike. The old commits Forgejo keeps under refs/pull/* are not part of it:
# a push that brings them back onto a branch or a tag brings new commits.
# Other refs outside refs/heads and refs/tags pass unchecked; Forgejo writes
# refs/pull itself, and refs/notes/lauf carries no commit of a branch.
# It reads each object as the push brings it: replacements, grafts and settings
# that would show another in its place are off, and a repository whose own
# history is cut short is refused.
# A step it cannot measure refuses the push: the end of every tool is read, an
# answer that holds nothing where there has to be something is no answer, and
# a pattern the grep of the server does not know lets nothing in.
# It needs bash, git and the grep, sed, awk, tr and wc of BusyBox, nothing else.
# It writes
# "tor: checked" when it lets a push through and one line
# "tor: refused: <reason>: <detail>" for each rule broken; a detail never
# repeats the line that broke the rule.
set -u
# Bytes are read as bytes: a line that is no UTF-8 is a line like any other.
export LC_ALL=C
# git shows each object as it is stored; rules.py does the same.
unset GIT_SHALLOW_FILE GIT_REPLACE_REF_BASE GIT_DIFF_OPTS GIT_EXTERNAL_DIFF GIT_ATTR_SOURCE \
    GIT_LITERAL_PATHSPECS GIT_GLOB_PATHSPECS GIT_NOGLOB_PATHSPECS GIT_ICASE_PATHSPECS
export GIT_NO_REPLACE_OBJECTS=1 GIT_GRAFT_FILE=/dev/null/none
ZERO=0000000000000000000000000000000000000000
EMPTY_TREE=4b825dc642cb6eb9a060e54bf8d69288fbee4904
AUTHOR="lzs <352619651+maer-lzs@users.noreply.github.com>"
MUSTER="${TOR_MUSTER:-$0.muster}"
TMP="$(mktemp -d)" && [ -d "$TMP" ] || { echo "tor: refused: no temporary directory: nothing is checked" >&2; exit 1; }
trap 'rm -rf "$TMP"' EXIT
refused=0
refuse() {
    echo "tor: refused: $1: $2" >&2
    refused=1
}

# The patterns. A gate without them checks nothing, so it lets nothing in.
: > "$TMP/access"; : > "$TMP/except"; : > "$TMP/exempt"; : > "$TMP/never"
while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in ''|'#'*) continue ;; esac
    kind="${line%% *}"; rest="${line#* }"
    case "$kind" in
        access) printf '%s\n' "$rest" >> "$TMP/access" ;;
        except) printf '%s\n' "$rest" >> "$TMP/except" ;;
        never) printf '%s\n' "$rest" >> "$TMP/never" ;;
        exempt) printf '%s\n' "${rest%% *}" >> "$TMP/exempt" ;;
        *) echo "tor: refused: no patterns: a line of unknown kind in $MUSTER" >&2; exit 1 ;;
    esac
done < "$MUSTER"
[ -s "$TMP/access" ] || { echo "tor: refused: no patterns: $MUSTER is missing or holds no access pattern" >&2; exit 1; }

[ -s "$TMP/never" ] || { echo "tor: refused: no patterns: $MUSTER names no file that is never committed" >&2; exit 1; }

# lines_match <grep arguments>...: 0 when a line matches, 1 when none does and
# 2 when grep could not tell. Whatever is neither 0 nor 1 is an error.
lines_match() {
    grep -q "$@"
    case $? in 0) return 0 ;; 1) return 1 ;; *) return 2 ;; esac
}

# Every pattern is read once over an empty line: a whole one finds nothing
# there. Over no line at all the grep of BusyBox would not look at the pattern.
echo > "$TMP/empty"
lines_match -iE -f "$TMP/access" "$TMP/empty"
[ $? -eq 1 ] || { echo "tor: refused: no patterns: an access pattern in $MUSTER cannot be read" >&2; exit 1; }
lines_match -iE -f "$TMP/never" "$TMP/empty"
[ $? -eq 1 ] || { echo "tor: refused: no patterns: a pattern of files in $MUSTER cannot be read" >&2; exit 1; }
while IFS= read -r entry; do
    lines_match -xE -e "${entry#* }" "$TMP/empty"
    [ $? -eq 1 ] || { echo "tor: refused: no patterns: an exception in $MUSTER cannot be read" >&2; exit 1; }
done < "$TMP/except"

# check_lines <reason> <detail> <grep arguments>...: a line that matches breaks
# the rule, and a search that failed is no answer.
check_lines() {
    local reason="$1" detail="$2"
    shift 2
    lines_match "$@"
    case $? in 0) refuse "$reason" "$detail" ;; 1) ;; *) refuse "not measurable" "$detail" ;; esac
}

# Whether a file holds no NUL byte, behind which grep, awk and git show nothing.
whole() { [ "$(tr -d '\000' < "$1" | wc -c)" -eq "$(wc -c < "$1")" ]; }

cat > "$TMP/updates" && [ -s "$TMP/updates" ] \
    || { echo "tor: refused: not measurable: no updates to check" >&2; exit 1; }

[ "$(git rev-parse --is-shallow-repository)" = false ] \
    || { echo "tor: refused: not measurable: the history of the server is cut short" >&2; exit 1; }

# The notes of the runs and those of the documents: as this push leaves them,
# or as the server holds them. Notes of the documents that this push takes away
# are none.
notes=""; checked=""
while read -r old new ref || [ -n "$ref" ]; do
    [ "$ref" = refs/notes/lauf ] && [ "$new" != "$ZERO" ] && notes="$new"
    [ "$ref" = refs/notes/documents ] && checked="$new"
done < "$TMP/updates"
[ -n "$notes" ] || notes="$(git rev-parse -q --verify refs/notes/lauf)"
[ -n "$notes" ] && git ls-tree -r --name-only "$notes" > "$TMP/notes"
[ -n "$checked" ] || checked="$(git rev-parse -q --verify refs/notes/documents)"
[ "$checked" != "$ZERO" ] || checked=""
if [ -n "$checked" ]; then
    git ls-tree -r --name-only "$checked" > "$TMP/checked" \
        || { echo "tor: refused: not measurable: the notes of the documents" >&2; exit 1; }
fi

# note_in <notes> <their list> <commit>: the note, 1 when there is none and 2
# when it cannot be read.
note_in() {
    [ -s "$2" ] || return 1
    local path
    while IFS= read -r path; do
        if [ "${path//\//}" = "$3" ]; then
            git cat-file blob "$1:$path" || return 2
            return 0
        fi
    done < "$2"
    return 1
}

short() { git rev-parse --short "$1"; }

# The kind of a file as rules.py reads it: its ending, or its name for a
# Dockerfile.
kind_of() {
    local name="${1##*/}" bare
    [ "$name" = Dockerfile ] && { echo Dockerfile; return; }
    bare="${name#"${name%%[!.]*}"}"
    case "$bare" in *.*) echo ".${bare##*.}" ;; *) echo "" ;; esac
}

# Whether this path, as a whole, is one the patterns exempt.
is_exempt() {
    local name
    while IFS= read -r name; do [ "$name" = "$1" ] && return 0; done < "$TMP/exempt"
    return 1
}

# Whether this path, as a whole, stands in this list with commas.
is_listed() {
    local name names
    IFS=, read -r -a names <<< "$2"
    for name in "${names[@]}"; do [ "$name" = "$1" ] && return 0; done
    return 1
}

# Whether other rules hold for the lines of this file than for most.
is_read_apart() {
    local entry
    is_exempt "$1" && return 0
    while IFS= read -r entry; do is_listed "$1" "${entry%% *}" && return 0; done < "$TMP/except"
    return 1
}

# The added lines of one path of a commit against its first parent; a renamed
# or copied file of the same kind is read against its source, unless other
# rules held for that.
check_path() {
    local commit="$1" base="$2" path="$3" source="$4" where entry size
    where="$(short "$commit") $path"
    case "$path" in *[[:cntrl:]]*)
        refuse "a path with a control character" "$(short "$commit") $(printf '%q' "$path")"; return 0 ;;
    esac
    printf '%s\n' "$path" > "$TMP/path"
    check_lines "a file that is never committed" "$where" -iE -f "$TMP/never" "$TMP/path"
    is_exempt "$path" && return
    size="$(git cat-file -s "$commit:$path")" && git cat-file blob "$commit:$path" > "$TMP/blob" \
        && [ "$size" -eq "$(wc -c < "$TMP/blob")" ] || { refuse "not measurable" "$where"; return 0; }
    whole "$TMP/blob" || { refuse "not readable" "$where"; return 0; }
    if [ -n "$source" ]; then set -- "$source" "$path"; else set -- "$path"; fi
    # As text whatever an attribute says, and with the paths as they are written.
    # Whatever changed has a head there, so nothing at all is no answer.
    git --literal-pathspecs diff-tree -r -M -p -U0 --text --no-color --no-ext-diff --no-textconv "$base" "$commit" -- "$@" > "$TMP/diff" \
        && [ -s "$TMP/diff" ] && awk '/^@@/ {h = 1; next} h && /^\+/ {print substr($0, 2)}' "$TMP/diff" > "$TMP/lines" \
        || { refuse "not measurable" "$where"; return 0; }
    while IFS= read -r entry; do
        is_listed "$path" "${entry%% *}" || continue
        grep -vxE -e "${entry#* }" "$TMP/lines" > "$TMP/kept"
        [ $? -le 1 ] && mv "$TMP/kept" "$TMP/lines" || { refuse "not measurable" "$where"; return 0; }
    done < "$TMP/except"
    check_lines "an access value" "$where" -iE -f "$TMP/access" "$TMP/lines"
}

# The message in $TMP/message: no attribution trailer, no access value. The
# exceptions of the patterns name paths, so none of them applies here.
check_message() {
    check_lines "a trailer" "$1" -iE -e '^(co-authored-by|signed-off-by: claude|claude-session:|[^A-Za-z]*generated with (\[|https?:|claude))' "$TMP/message"
    check_lines "an access value" "$1 message" -iE -f "$TMP/access" "$TMP/message"
}

# The label of a header in a refusal: its name when the name has the form
# of one and meets no pattern itself, else its number in the object, so a
# value inside a name never shows.
header_label() {
    if printf '%s\n' "$1" | grep -qE '^[a-z][a-z0-9-]*$'; then
        printf '%s\n' "$1" | lines_match -iE -f "$TMP/access"
        [ $? -ne 1 ] || { printf '%s' "$1"; return; }
    fi
    printf '%s' "$2"
}

# Access values in the headers of the raw object in $TMP/raw, up to its first
# empty line: each whole header line, its name included, with its
# continuation lines. The detail gives the label of the header, never its
# value.
check_headers() {
    local where="$1" n=0 name label
    rm -f "$TMP"/header.*
    awk -v dir="$TMP" '
        /^$/ { exit }
        /^ / { if (n) print substr($0, 2) > (dir "/header." n); next }
        { n++; print $1 > (dir "/header-names"); print > (dir "/header." n) }
    ' "$TMP/raw" || { refuse "not measurable" "$where"; return 0; }
    [ -s "$TMP/header-names" ] || { refuse "not measurable" "$where"; return 0; }
    while IFS= read -r name; do
        n=$((n + 1))
        label="$(header_label "$name" "$n")"
        check_lines "an access value" "$where header $label" -iE -f "$TMP/access" "$TMP/header.$n"
    done < "$TMP/header-names"
    rm -f "$TMP/header-names"
}

# Who an object in $TMP/raw names under this header.
person() { sed -n '/^$/q; s/^'"$1"' \(.*>\) [0-9][0-9]* [-+][0-9][0-9]*$/\1/p' "$TMP/raw"; }

check_commit() {
    local commit="$1" author committer base status path source tree
    # All of it from the object itself: what git log prints of it depends on
    # settings and on a header of its own.
    git cat-file commit "$commit" > "$TMP/raw" && [ -s "$TMP/raw" ] || { refuse "not measurable" "$(short "$commit")"; return 0; }
    whole "$TMP/raw" || { refuse "not readable" "$(short "$commit")"; return 0; }
    author="$(person author)"
    [ "$author" = "$AUTHOR" ] || refuse "the author" "$(short "$commit") ${author:-none}"
    committer="$(person committer)"
    [ "$committer" = "$AUTHOR" ] || refuse "the committer" "$(short "$commit") ${committer:-none}"
    sed '1,/^$/d' "$TMP/raw" > "$TMP/message" || { refuse "not measurable" "$(short "$commit")"; return 0; }
    check_message "$(short "$commit")"
    sed '/^$/q' "$TMP/raw" > "$TMP/head" || { refuse "not measurable" "$(short "$commit")"; return 0; }
    check_lines "not readable" "$(short "$commit") names an encoding of its own" -e '^encoding ' "$TMP/head"
    check_headers "$(short "$commit")"
    # The first parent, or the empty tree for a commit whose object names none.
    base="$(awk '/^$/ { exit } $1 == "parent" { print $2; exit }' "$TMP/raw")" \
        || { refuse "not measurable" "$(short "$commit")"; return 0; }
    [ -n "$base" ] || base="$EMPTY_TREE"
    git diff-tree -r -M --ignore-submodules=none --name-status -z "$base" "$commit" > "$TMP/names-$commit" \
        || { refuse "not measurable" "$(short "$commit")"; return 0; }
    # No difference at all is the answer only for the same tree twice.
    [ -s "$TMP/names-$commit" ] || { tree="$(tree_of "$commit")" && [ -n "$tree" ] && [ "$tree" = "$(tree_of "$base")" ]; } \
        || { refuse "not measurable" "$(short "$commit")"; return 0; }
    while IFS= read -r -d '' status; do
        source=""
        case "$status" in
            R*|C*)
                IFS= read -r -d '' source; IFS= read -r -d '' path
                [ "$(kind_of "$source")" = "$(kind_of "$path")" ] && ! is_read_apart "$source" || source="" ;;
            D) IFS= read -r -d '' path; continue ;;
            *) IFS= read -r -d '' path ;;
        esac
        check_path "$commit" "$base" "$path" "$source"
    done < "$TMP/names-$commit"
}

# The tree a commit names, or the tree itself.
tree_of() {
    [ "$1" = "$EMPTY_TREE" ] && { echo "$1"; return; }
    git cat-file commit "$1" | sed -n '/^$/q; s/^tree //p'
}

# One line of the note says all of it: a note can hold more than one run.
has_green_note() {
    local text tree
    text="$(note_in "$notes" "$TMP/notes" "$1")" || return 1
    tree="$(git rev-parse "$1^{tree}")" && [ -n "$tree" ] || return 1
    printf '%s\n' "$text" | grep -E "(^| )kind=final( |$)" | grep -E "(^| )result=green( |$)" \
        | grep -E "(^| )cases=[1-9][0-9]*( |$)" | grep -qE "(^| )tree=$tree( |$)"
}

# Whether git knows this name as a commit. A name is the whole sum, nothing else.
is_commit() {
    [[ "$1" =~ ^[0-9a-f]{40}$ ]] && [ "$(git cat-file -t "$1" 2>/dev/null)" = commit ]
}

# The entries of the register in this commit, one path on each line of
# $TMP/entries. A line reads "<kind> <path>", and a folder ends with a slash.
read_register() {
    local commit="$1" where="$2" reason="the register of documents" line path
    git cat-file blob "$commit:docs/documents.txt" > "$TMP/register" 2>/dev/null && [ -s "$TMP/register" ] \
        || { refuse "$reason" "$where holds none that can be read"; return 1; }
    whole "$TMP/register" || { refuse "not readable" "$where docs/documents.txt"; return 1; }
    : > "$TMP/entries"
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in
            ''|'#'*) continue ;;
            'user '[!\ ]*|'technical '[!\ ]*|'legal '[!\ ]*|'house '[!\ ]*) path="${line#* }" ;;
            *) refuse "$reason" "$where: a line of another form"; return 1 ;;
        esac
        lines_match -xF -e "$path" "$TMP/entries"
        case $? in 0) refuse "$reason" "$where: $path twice"; return 1 ;; 1) ;; *) refuse "not measurable" "$where"; return 1 ;; esac
        printf '%s\n' "$path" >> "$TMP/entries"
    done < "$TMP/register"
    lines_match -xF -e docs/documents.txt "$TMP/entries" || { refuse "$reason" "$where: it does not name itself"; return 1; }
}

# Whether an entry of the register covers this path.
is_registered() {
    local entry
    while IFS= read -r entry; do
        case "$entry" in */) case "$1" in "$entry"*) return 0 ;; esac ;; *) [ "$entry" = "$1" ] && return 0 ;; esac
    done < "$TMP/entries"
    return 1
}

# Whether every document was checked in the form this commit holds, and whether
# the code is the one that was read. The note at the commit says it:
#   read=<commit>             up to here the code was read
#   since=<commit or "none">  what was checked the last time
#   <sum> <holds|corrected> <path>, for each entry of the register
# The sum is the one git gives the file or, for a folder, all below it. After
# the code was read only documents may change, and not the register, which says
# what a document is.
check_documents() {
    local ref="$1" commit="$2" where reason="the note of the documents" read="" since="" line n=0 rest path kind sum before
    where="$ref at $(short "$commit")"
    has_green_note "$commit" || { refuse "no note of a green run" "$where"; return 0; }
    [ -n "$checked" ] || { refuse "no note of checked documents" "$where"; return 0; }
    note_in "$checked" "$TMP/checked" "$commit" > "$TMP/note-lines"
    case $? in 0) ;; 1) refuse "no note of checked documents" "$where"; return 0 ;; *) refuse "not measurable" "$where"; return 0 ;; esac
    whole "$TMP/note-lines" || { refuse "not readable" "$where"; return 0; }
    read_register "$commit" "$where" || return 0

    : > "$TMP/named"
    while IFS= read -r line || [ -n "$line" ]; do
        n=$((n + 1))
        case "$n:$line" in 1:read=*) read="${line#read=}"; continue ;; 2:since=*) since="${line#since=}"; continue ;; esac
        # A note without one of the first two lines is told by what it lacks.
        [ -n "$read" ] && [ -n "$since" ] || break
        [[ "$line" =~ ^[0-9a-f]{40}\ (holds|corrected)\ [^\ ] ]] || { refuse "$reason" "$where: a line of another form"; return 0; }
        rest="${line#* }"; path="${rest#* }"
        lines_match -xF -e "$path" "$TMP/entries"
        case $? in 0) ;; 1) refuse "$reason" "$where: $path is not in the register"; return 0 ;; *) refuse "not measurable" "$where"; return 0 ;; esac
        lines_match -xF -e "$path" "$TMP/named"
        case $? in 0) refuse "$reason" "$where: $path twice"; return 0 ;; 1) ;; *) refuse "not measurable" "$where"; return 0 ;; esac
        printf '%s\n' "$path" >> "$TMP/named"
    done < "$TMP/note-lines"
    is_commit "$read" && git merge-base --is-ancestor "$read" "$commit" \
        || { refuse "$reason" "$where: read= names no commit on the way there"; return 0; }
    [ "$since" = none ] || { is_commit "$since" && git merge-base --is-ancestor "$since" "$read"; } \
        || { refuse "$reason" "$where: since= names no commit before read="; return 0; }

    while IFS= read -r path <&3; do
        case "$path" in */) kind=tree ;; *) kind=blob ;; esac
        sum="$(git rev-parse -q --verify "$commit:${path%/}")" && [ -n "$sum" ] && [ "$(git cat-file -t "$sum")" = "$kind" ] \
            || { refuse "the register of documents" "$where: no $path there"; return 0; }
        lines_match -xF -e "$sum holds $path" -e "$sum corrected $path" "$TMP/note-lines"
        case $? in 0) ;; 1) refuse "a document nobody checked" "$where: $path" ;; *) refuse "not measurable" "$where"; return 0 ;; esac
    done 3< "$TMP/entries"

    git diff-tree -r -z --name-only --no-renames --ignore-submodules=none "$read" "$commit" > "$TMP/later" \
        || { refuse "not measurable" "$where"; return 0; }
    # No difference at all is the answer only for the same tree twice.
    [ -s "$TMP/later" ] || { sum="$(tree_of "$commit")" && before="$(tree_of "$read")" && [ -n "$sum" ] && [ "$sum" = "$before" ]; } \
        || { refuse "not measurable" "$where"; return 0; }
    while IFS= read -r -d '' path; do
        [ "$path" != docs/documents.txt ] && is_registered "$path" && continue
        refuse "changed after it was read" "$where: $(printf '%q' "$path")"
        return 0
    done < "$TMP/later"
}

# The tags the server holds before the push: a tag object among them is not new.
git for-each-ref --format='%(objectname)' refs/tags > "$TMP/known-tags" \
    || { echo "tor: refused: not measurable: the tags of the server" >&2; exit 1; }

check_tag_objects() {
    local ref="$1" obj="$2" kind tagger
    while kind="$(git cat-file -t "$obj")" || { refuse "not measurable" "$ref"; return 0; }; [ "$kind" = tag ]; do
        grep -qxF -e "$obj" "$TMP/known-tags" && return 0
        git cat-file tag "$obj" > "$TMP/raw" || { refuse "not measurable" "$ref"; return 0; }
        whole "$TMP/raw" || { refuse "not readable" "$ref"; return 0; }
        tagger="$(person tagger)"
        [ "$tagger" = "$AUTHOR" ] || refuse "the tagger" "$ref ${tagger:-none}"
        sed '1,/^$/d' "$TMP/raw" > "$TMP/message" || { refuse "not measurable" "$ref"; return 0; }
        check_message "$ref"
        check_headers "$ref"
        obj="$(sed -n '/^$/q; s/^object //p' "$TMP/raw")" && [ -n "$obj" ] || { refuse "not measurable" "$ref"; return 0; }
    done
    return 0
}

# Every new commit of a ref, or a refusal when they cannot be listed.
check_new_commits() {
    local ref="$1" new="$2" commit
    git rev-list "$new" --not --branches --tags > "$TMP/new" 2>/dev/null \
        || { refuse "not measurable" "$ref"; return 0; }
    # A head that brings no commit is one that a branch or a tag reaches.
    [ -s "$TMP/new" ] || [ -n "$(git for-each-ref --contains "$new" --format='%(refname)' refs/heads refs/tags)" ] \
        || { refuse "not measurable" "$ref"; return 0; }
    while read -r commit <&3; do
        check_commit "$commit"
    done 3< "$TMP/new"
}

count=0
while read -r old new ref || [ -n "$ref" ]; do
    count=$((count + 1))
    case "$ref" in
        refs/heads/*) ;;
        refs/tags/*)
            [ "$new" = "$ZERO" ] && continue
            target="$(git cat-file -t "$new^{}" 2>/dev/null)" || { refuse "not measurable" "$ref"; continue; }
            [ "$target" = commit ] || { refuse "not a commit" "$ref is a $target"; continue; }
            check_tag_objects "$ref" "$new"
            check_new_commits "$ref" "$new"
            [ "$refused" -ne 0 ] || check_documents "$ref" "$(git rev-parse "$new^{commit}")"
            continue ;;
        refs/replace/*) [ "$new" = "$ZERO" ] || refuse "a replacement" "$ref"; continue ;;
        *) continue ;;
    esac
    branch="${ref#refs/heads/}"
    if [ "$new" = "$ZERO" ]; then
        [ "$branch" = dev ] && refuse "deletes dev" "$ref"
        continue
    fi
    if [ "$branch" = dev ] && [ "$old" != "$ZERO" ] && ! git merge-base --is-ancestor "$old" "$new"; then
        refuse "not a fast-forward" "$ref"
    fi
    git cat-file -e "$new" 2>/dev/null || { refuse "not measurable" "$ref"; continue; }
    check_new_commits "$ref" "$new"
    if [ "$branch" = main ]; then
        # One fault is enough to refuse, and the reason stays the first one.
        [ "$refused" -ne 0 ] || check_documents "$ref" "$new"
    elif ! has_green_note "$new"; then
        refuse "no note of a green run" "$ref at $(short "$new")"
    fi
done < "$TMP/updates"

[ "$refused" -eq 0 ] || exit 1
echo "tor: checked $count refs" >&2
exit 0

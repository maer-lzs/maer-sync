#!/bin/sh
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# Witnesses of abruf-meldung.sh, against a fake journal and a fake melder:
# no witness reads the journal of the host or sends a message.
set -u
HIER=$(cd "$(dirname "$0")" && pwd)
SKRIPT="$HIER/abruf-meldung.sh"
WEG=$(mktemp -d) || exit 2
[ -d "$WEG" ] || exit 2
trap 'rm -rf "$WEG"' EXIT
fehler=0; faelle=0

# The fake journal: one entry per line of $WEG/journal, "<cursor>|<text>".
# It honours --after-cursor= and prints the cursor of its last entry, as
# journalctl does with --show-cursor.
mkdir "$WEG/bin"
cat > "$WEG/bin/journalctl" <<'FAKE'
#!/bin/sh
nach=""
for a in "$@"; do
  case "$a" in --after-cursor=*) nach=${a#--after-cursor=} ;; esac
done
letzter=""; drin=1
[ -n "$nach" ] && drin=0
while IFS='|' read -r c t; do
  if [ "$drin" -eq 1 ]; then printf '%s\n' "$t"; letzter=$c; fi
  [ "$c" = "$nach" ] && drin=1
done < "$JOURNAL"
[ -n "$letzter" ] && printf -- '-- cursor: %s\n' "$letzter"
exit 0
FAKE
chmod +x "$WEG/bin/journalctl"

# The fake melder writes what it got; it refuses while $WEG/kaputt exists.
cat > "$WEG/bin/melder" <<'FAKE'
#!/bin/sh
[ -e "$WEG/kaputt" ] && exit 1
printf '%s %s\n' "$1" "$2" >> "$WEG/gesendet"
FAKE
chmod +x "$WEG/bin/melder"

lauf() {
  PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal" \
    MAER_SYNC_MELDER="$WEG/bin/melder" MAER_SYNC_MELDUNG_STAND="$WEG/stand" \
    sh "$SKRIPT" > "$WEG/aus" 2>&1
}

pruefe() { # name, condition result (0 = ok)
  faelle=$((faelle + 1))
  if [ "$2" -eq 0 ]; then echo "ok   $1"; else echo "ROT  $1"; fehler=$((fehler + 1)); fi
}

gesendet() { [ -f "$WEG/gesendet" ] && wc -l < "$WEG/gesendet" | tr -d ' ' || echo 0; }

printf '%s\n' \
  "c1|lauf quelle=librivox art=delta ausgang=abgewiesen grund=Holen(Zeit)" \
  "c2|meldung quelle=librivox wiederholt abgewiesen grund=Holen(Zeit)" \
  "c3|lauf quelle=otr art=delta ausgang=ok" > "$WEG/journal"

lauf; rc=$?
[ "$rc" -eq 0 ] && [ "$(gesendet)" = 1 ] \
  && grep -qx "KATALOG/WARN meldung quelle=librivox wiederholt abgewiesen grund=Holen(Zeit)" "$WEG/gesendet"
pruefe "W1 a line meldung is sent once, with its level; the lines lauf are not" $?

lauf; rc=$?
[ "$rc" -eq 0 ] && [ "$(gesendet)" = 1 ]
pruefe "W2 a second run without new lines sends nothing" $?

echo "c4|meldung quelle=otr wiederholt abgewiesen grund=Echo" >> "$WEG/journal"
touch "$WEG/kaputt"
lauf; rc=$?
[ "$rc" -ne 0 ] && [ "$(gesendet)" = 1 ]
pruefe "W3 a melder that refuses fails the run" $?

rm -f "$WEG/kaputt"
lauf; rc=$?
[ "$rc" -eq 0 ] && [ "$(gesendet)" = 2 ] && tail -1 "$WEG/gesendet" | grep -q "quelle=otr"
pruefe "W4 the refused line is sent on the next run, and only once" $?

PATH="$WEG/bin:$PATH" JOURNAL="$WEG/journal" MAER_SYNC_MELDUNG_STAND="$WEG/stand2" \
  sh "$SKRIPT" > "$WEG/aus" 2>&1; rc=$?
[ "$rc" -ne 0 ] && [ ! -e "$WEG/stand2" ]
pruefe "W5 without a melder the run fails and moves nothing" $?

echo "$faelle Faelle, $fehler rot"
[ "$fehler" -eq 0 ]

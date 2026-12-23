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
# It honours --after-cursor=, --since= (every entry: the witnesses append
# after the time they would name) and -n 0 (no entry, only the cursor of the
# last one), and prints the cursor of its last entry, as journalctl does with
# --show-cursor (measured on the host 02.12.2026: with -n 0 it prints the
# cursor alone, and for a unit without entries nothing at all).
mkdir "$WEG/bin"
cat > "$WEG/bin/journalctl" <<'FAKE'
#!/bin/sh
[ ! -e "$WEG/stumm" ] || exit 1
case " $* " in *" -u maer-sync-abruf.service -o cat --no-pager --show-cursor "*) ;; *) exit 64 ;; esac
nach=""; keine=0; vorher=""
for a in "$@"; do
  case "$a" in --after-cursor=*) nach=${a#--after-cursor=} ;; esac
  [ "$vorher" = "-n" ] && [ "$a" = 0 ] && keine=1
  vorher=$a
done
echo "$*" >> "$WEG/aufrufe"
letzter=""; drin=1
[ -n "$nach" ] && drin=0
[ -f "$JOURNAL" ] || : > "$JOURNAL"
while IFS='|' read -r c t; do
  if [ "$drin" -eq 1 ]; then
    [ "$keine" -eq 0 ] && printf '%s\n' "$t"
    letzter=$c
  fi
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

# What the journal held before the forwarding was installed.
printf '%s\n' \
  "a1|lauf quelle=otr art=delta ausgang=abgewiesen grund=Echo" \
  "a2|meldung quelle=otr wiederholt abgewiesen grund=Echo" > "$WEG/journal"

lauf; rc=$?
[ "$rc" -eq 0 ] && [ "$(gesendet)" = 0 ] && [ -s "$WEG/stand" ]
pruefe "W6 a first run without a cursor sends nothing old and keeps the place" $?

printf '%s\n' \
  "c1|lauf quelle=librivox art=delta ausgang=abgewiesen grund=Holen(Zeit)" \
  "c2|meldung quelle=librivox wiederholt abgewiesen grund=Holen(Zeit)" \
  "c3|lauf quelle=otr art=delta ausgang=ok" >> "$WEG/journal"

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
[ "$rc" -ne 0 ] && [ "$(gesendet)" = 1 ] && grep -q "the melder refused: meldung quelle=otr" "$WEG/aus"
pruefe "W3 a melder that refuses fails the run" $?

rm -f "$WEG/kaputt"
lauf; rc=$?
[ "$rc" -eq 0 ] && [ "$(gesendet)" = 2 ] && tail -1 "$WEG/gesendet" | grep -q "quelle=otr"
pruefe "W4 the refused line is sent on the next run, and only once" $?

# A journal without any entry gives no cursor: the first run keeps the
# time instead, and what comes after it is sent.
leer() {
  PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal-leer" \
    MAER_SYNC_MELDER="$WEG/bin/melder" MAER_SYNC_MELDUNG_STAND="$WEG/stand-leer" \
    sh "$SKRIPT" > "$WEG/aus" 2>&1
}
: > "$WEG/journal-leer"
leer; rc1=$?
echo "e1|meldung quelle=netlabel wiederholt abgewiesen grund=Holen(Zeit)" >> "$WEG/journal-leer"
leer; rc2=$?
[ "$rc1" -eq 0 ] && [ "$rc2" -eq 0 ] && [ "$(gesendet)" = 3 ] && tail -1 "$WEG/gesendet" | grep -q "quelle=netlabel" \
  && grep -q -- "--since=@" "$WEG/aufrufe"
pruefe "W7 after a first run on an empty journal the next line is sent" $?

PATH="$WEG/bin:$PATH" JOURNAL="$WEG/journal" MAER_SYNC_MELDUNG_STAND="$WEG/stand2" \
  sh "$SKRIPT" > "$WEG/aus" 2>&1; rc=$?
[ "$rc" -eq 2 ] && [ ! -e "$WEG/stand2" ] && grep -q "names no command" "$WEG/aus"
pruefe "W5 without a melder the run fails and moves nothing" $?

# A melder that reads its standard input, as ssh and curl do, takes nothing
# from the lines that are still to come.
cat > "$WEG/bin/liest" <<'FAKE'
#!/bin/sh
cat > /dev/null
printf '%s %s\n' "$1" "$2" >> "$WEG/gelesen"
FAKE
chmod +x "$WEG/bin/liest"
printf '%s\n' "g1|lauf quelle=otr ausgang=ok" "g2|meldung quelle=otr eins" "g3|meldung quelle=otr zwei" "g4|meldung quelle=otr drei" > "$WEG/journal-liest"
echo g1 > "$WEG/stand-liest"
PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal-liest" \
  MAER_SYNC_MELDER="$WEG/bin/liest" MAER_SYNC_MELDUNG_STAND="$WEG/stand-liest" \
  sh "$SKRIPT" > "$WEG/aus" 2>&1 < /dev/null; rc=$?
[ "$rc" -eq 0 ] && [ "$(sed 's/.* //' "$WEG/gelesen" | tr '\n' ' ')" = "eins zwei drei " ] && [ "$(cat "$WEG/stand-liest")" = g4 ]
pruefe "W11 a melder that reads its input leaves the other lines alone" $?

# A journal that does not answer: the run fails and keeps its place, with a
# cursor, with a time and without either.
touch "$WEG/stumm"; ok=0
for alt in g1 @5 ""; do
  if [ -n "$alt" ]; then echo "$alt" > "$WEG/stand-stumm"; else rm -f "$WEG/stand-stumm"; fi
  PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal" \
    MAER_SYNC_MELDER="$WEG/bin/melder" MAER_SYNC_MELDUNG_STAND="$WEG/stand-stumm" \
    sh "$SKRIPT" > "$WEG/aus" 2>&1 && ok=1
  [ "$(cat "$WEG/stand-stumm" 2>/dev/null)" = "$alt" ] || ok=1
done
rm -f "$WEG/stumm"
pruefe "W12 a journal that does not answer fails the run and moves nothing" $ok

# A run leaves no file of its own behind, and a line arrives as it was written.
mkdir "$WEG/tmp"
printf '%s\n' 'h1|lauf quelle=otr ausgang=ok' 'h2|meldung quelle=otr grund=a\tb' > "$WEG/journal-roh"
echo h1 > "$WEG/stand-roh"
TMPDIR="$WEG/tmp" PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal-roh" \
  MAER_SYNC_MELDER="$WEG/bin/melder" MAER_SYNC_MELDUNG_STAND="$WEG/stand-roh" \
  sh "$SKRIPT" > "$WEG/aus" 2>&1; rc=$?
[ "$rc" -eq 0 ] && [ -z "$(ls -A "$WEG/tmp")" ] && tail -1 "$WEG/gesendet" | grep -qF 'grund=a\tb'
pruefe "W13 a run leaves no file behind and changes no line" $?

# The cursor cannot be written: the run fails with a line on stderr, on the
# first run and on a later one. A directory that is not there refuses the
# write for root as well.
PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal" \
  MAER_SYNC_MELDER="$WEG/bin/melder" MAER_SYNC_MELDUNG_STAND="$WEG/fehlt/stand" \
  sh "$SKRIPT" > "$WEG/aus" 2> "$WEG/err"; rc=$?
[ "$rc" -ne 0 ] && grep -q "cursor" "$WEG/err"
pruefe "W8 a first run that cannot keep its place fails and says so" $?
mkdir "$WEG/nur-lesen" && cp "$WEG/stand" "$WEG/nur-lesen/stand" && echo "f1|lauf quelle=otr ausgang=ok" >> "$WEG/journal"
mkdir "$WEG/nur-lesen/stand.neu"
PATH="$WEG/bin:$PATH" WEG="$WEG" JOURNAL="$WEG/journal" \
  MAER_SYNC_MELDER="$WEG/bin/melder" MAER_SYNC_MELDUNG_STAND="$WEG/nur-lesen/stand" \
  sh "$SKRIPT" > "$WEG/aus" 2> "$WEG/err"; rc=$?
[ "$rc" -ne 0 ] && grep -q "cursor" "$WEG/err"
pruefe "W9 a later run that cannot move its cursor fails and says so" $?

# The prefix of a message line, read from where the program fixes it.
QUELLE="$HIER/../../abruf/src/programm.rs"
PRAEFIX=$(sed -n 's/^ *pub const MELDUNG_PRAEFIX: &str = "\(.*\)";$/\1/p' "$QUELLE" 2>/dev/null)
[ -n "$PRAEFIX" ] && grep -qF "\"$PRAEFIX\"*)" "$SKRIPT"
pruefe "W10 the script picks out the lines by the prefix programm.rs fixes" $?

echo "cases: $faelle, failures: $fehler"
[ "$fehler" -eq 0 ]

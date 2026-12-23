#!/bin/sh
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# Forwards the lines "meldung quelle=..." that maer-sync-abruf writes to its
# journal (a source refused again and again) to a command of the host. The
# prefix is the one abruf/src/programm.rs fixes as MELDUNG_PRAEFIX; the
# witness test-meldung.sh reads it there and finds it in the pattern below.
#
#   MAER_SYNC_MELDER         the command that sends; it gets two arguments,
#                            the level and the line, and answers 0 when sent
#   MAER_SYNC_MELDUNG_STUFE  the level, KATALOG/WARN unless set
#   MAER_SYNC_MELDUNG_STAND  the file with the journal cursor
#   MAER_SYNC_ABRUF_UNIT     the unit, maer-sync-abruf.service unless set
#
# The cursor moves only when every line was sent: a line the melder refused
# comes again on the next run, and so do the lines of that run it had sent
# already. A line comes at least once, never not at all.
#
# A first run without a cursor keeps the place and sends nothing old: after
# a new install the journal may hold messages that were long dealt with. A
# journal without any entry gives no cursor (measured 02.12.2026, systemd
# 257); the first run keeps the time then, and the next one reads from it.
#
# The program itself sends nothing: it holds no access to a sender, and how
# a host sends is the host's business.
set -u
MELDER=${MAER_SYNC_MELDER:-}
STUFE=${MAER_SYNC_MELDUNG_STUFE:-KATALOG/WARN}
STAND=${MAER_SYNC_MELDUNG_STAND:-/var/lib/maer-sync-meldung/cursor}
UNIT=${MAER_SYNC_ABRUF_UNIT:-maer-sync-abruf.service}

if [ -z "$MELDER" ]; then
  echo "abruf-meldung: MAER_SYNC_MELDER names no command; nothing read, nothing moved" >&2
  exit 2
fi

# Keep the cursor; a cursor that cannot be written fails the run, or the
# forwarding would stand still or send again without a word.
halte() {
  if ! { printf '%s\n' "$1" > "$STAND.neu" && mv "$STAND.neu" "$STAND"; } 2>/dev/null; then
    echo "abruf-meldung: the cursor cannot be written to $STAND" >&2
    exit 1
  fi
}

AUS=$(mktemp) || exit 2
[ -f "$AUS" ] || exit 2
trap 'rm -f "$AUS"' EXIT

if [ ! -s "$STAND" ]; then
  journalctl -u "$UNIT" -o cat --no-pager --show-cursor -n 0 > "$AUS" || exit 1
  stelle=$(sed -n 's/^-- cursor: //p' "$AUS" | tail -1)
  [ -n "$stelle" ] || stelle="@$(date +%s)"
  halte "$stelle"
  exit 0
fi

stand=$(cat "$STAND")
case "$stand" in
  @*) journalctl -u "$UNIT" -o cat --no-pager --show-cursor --since="$stand" > "$AUS" || exit 1 ;;
  *)  journalctl -u "$UNIT" -o cat --no-pager --show-cursor --after-cursor="$stand" > "$AUS" || exit 1 ;;
esac

cursor=$(sed -n 's/^-- cursor: //p' "$AUS" | tail -1)
fehler=0
while IFS= read -r zeile; do
  case "$zeile" in
    "meldung quelle="*)
      # Its input is not the journal this loop reads from: a melder that
      # reads it would take the lines that are still to come.
      if ! "$MELDER" "$STUFE" "$zeile" < /dev/null; then
        echo "abruf-meldung: the melder refused: $zeile" >&2
        fehler=1
      fi ;;
  esac
done < "$AUS"

[ "$fehler" -eq 0 ] || exit 1
if [ -n "$cursor" ]; then
  halte "$cursor"
fi
exit 0

#!/bin/sh
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
#
# Forwards the lines "meldung quelle=..." that maer-sync-abruf writes to its
# journal (a source refused again and again) to a command of the host.
#
#   MAER_SYNC_MELDER         the command that sends; it gets two arguments,
#                            the level and the line, and answers 0 when sent
#   MAER_SYNC_MELDUNG_STUFE  the level, KATALOG/WARN unless set
#   MAER_SYNC_MELDUNG_STAND  the file with the journal cursor
#   MAER_SYNC_ABRUF_UNIT     the unit, maer-sync-abruf.service unless set
#
# The cursor moves only when every line was sent: a line the melder refused
# comes again on the next run. A first run without a cursor reads what the
# journal still holds. The program itself sends nothing: it holds no access
# to a sender, and how a host sends is the host's business.
set -u
MELDER=${MAER_SYNC_MELDER:-}
STUFE=${MAER_SYNC_MELDUNG_STUFE:-KATALOG/WARN}
STAND=${MAER_SYNC_MELDUNG_STAND:-/var/lib/maer-sync-meldung/cursor}
UNIT=${MAER_SYNC_ABRUF_UNIT:-maer-sync-abruf.service}

if [ -z "$MELDER" ]; then
  echo "abruf-meldung: MAER_SYNC_MELDER names no command; nothing read, nothing moved" >&2
  exit 2
fi

AUS=$(mktemp) || exit 2
[ -f "$AUS" ] || exit 2
trap 'rm -f "$AUS"' EXIT

if [ -s "$STAND" ]; then
  journalctl -u "$UNIT" -o cat --no-pager --show-cursor --after-cursor="$(cat "$STAND")" > "$AUS" || exit 1
else
  journalctl -u "$UNIT" -o cat --no-pager --show-cursor > "$AUS" || exit 1
fi

cursor=$(sed -n 's/^-- cursor: //p' "$AUS" | tail -1)
fehler=0
while IFS= read -r zeile; do
  case "$zeile" in
    "meldung quelle="*)
      if ! "$MELDER" "$STUFE" "$zeile"; then
        echo "abruf-meldung: the melder refused: $zeile" >&2
        fehler=1
      fi ;;
  esac
done < "$AUS"

[ "$fehler" -eq 0 ] || exit 1
if [ -n "$cursor" ]; then
  printf '%s\n' "$cursor" > "$STAND.neu" && mv "$STAND.neu" "$STAND"
fi
exit 0

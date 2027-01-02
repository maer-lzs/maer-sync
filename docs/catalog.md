# The catalog index (optional)

What the fetch program asks, what it stores, and how to switch it on and off. Back to the [README](../README.md).

## Catalog index (optional)

**Off unless you switch it on.** A host can carry a catalog index of public
sources, so devices read the free catalogs (titles, rights and, later, covers)
from their own server instead of asking every source themselves. The audio
file always comes from the source, never through this service.

**What it fetches.** A second program, `maer-sync-abruf`, in its own
container, asks eight sources: archive.org for LibriVox, its audiobooks, the
netlabels, the theme shelves of the 78 rpm collection and old time radio;
Wikimedia Commons for the recordings of Musopen; Radio Browser for its stations;
and a mirror of Project Gutenberg for its recordings. One source at a time, one request a second at most, as
`Maer/1.0 (+https://maer.fm)`. Each source gets a full pass once a week and
a daily look at what was added; Musopen and Radio Browser cannot be asked
for that, so they take a full pass every day, and Project Gutenberg has the
weekly pass only. Measured on 25.11.2026 for the
five archive.org sources: about 35 requests and 20 MB a day, and once a week
a full pass of about 165 MB. Project Gutenberg comes from its mirror
`gutenberg.pglaf.org`: once a week the catalog dump (about 21 MB) and the
record of every work of type Sound (about 1100, a few KB each, one a
second); a work whose record states copyright stays out. The radio play feeds
follow once their reader is built.

**The popularity step.** A full pass also asks each source for its number
(archive.org `downloads`, also in the daily look, where it goes unused;
Radio Browser `votes`; the Gutenberg record's downloads) and assigns every row
to a tenth of its source, `beliebt_stufe` 1 to 10; Musopen states no number.
Only a full pass sets it, so a row changes only when its tenth does. The log
line of a run names `stufen_gewechselt=N`, the rows whose step moved.

**What it stores.** Records only (title, author, year, rights, shelves) in
one file, `katalog.db`, on its own volume; no audio, no account, no user
data. The fetch program has no port and never sees the user store; the
service mounts the catalog read only and has no write access to it. Without
the file, or with it unreadable, the catalog paths answer 404 or 503 and
everything else works as before.

**Switch it on:**

    MAER_SYNC_KATALOG=/var/lib/maer-sync-katalog/katalog.db \
      docker compose --profile katalog up -d

Set `MAER_SYNC_KATALOG` in the environment of compose (or in `.env`) so
the service reads the file, and start the profile so the fetch program runs.
Its log has one line per run, `lauf quelle=... ausgang=...`. When a source
is refused three runs in a row, or again a day after its first refusal, the
log gets one line more, `meldung quelle=... wiederholt abgewiesen grund=...`,
once, until a run of that source succeeds; the reason leaves out the user and
password of an address. The program sends nothing itself;
`werkzeug/meldung/abruf-meldung.sh` with its unit and timer hands such lines
to a command of the host.

A full pass of LibriVox, the archive books, the netlabels and old time radio
is checked against the `total` of the scrape answer it reads. advancedsearch
answers its own count, `numFound`, from another index; when the two differ,
the line names both (`gegenprobe numfound=... total=...`). They differ by
one now and then; beyond 10 records or a thousandth of the total, whichever
is more, the pass is refused (`grund=Gegenprobe { ... }`) and tried again
later.

**When a source shrinks.** The catalog refuses a full pass that would
empty a source, or delete more than a fifth of its live rows once it holds
50 or more; nothing is written, and the run is tried again later. Its line
then reads `ausgang=abgewiesen grund=Gesperrt(...)` with the rows read
(`gelesen`), the live rows the catalog holds (`lebend`) and the command
that confirms it. If the source really did shrink, confirm that one run:

    docker exec maer-sync-abruf /maer-sync-abruf --bestaetigt <quelle>

It runs one full pass of that source, writes it, prints its line with
`bestaetigt=ja` and ends with 0 (1 if the run failed). The confirmation
holds for that run only; the next large loss is refused again. While the
program is in a run of its own, the command ends at once with 1 and
`grund=Belegt`, nothing fetched or written; run it again once the running
run has ended.
If `MAER_SYNC_KATALOG` is not text in UTF-8, the fetch program ends with 6 and
one line that names the variable, and the service does the same: the default in
its place would fill a catalog nobody reads.
One run at a time holds the file `katalog.db.lauf` beside the catalog.

**When the pages of a source do not end.** A pass reads at most the pages
its count calls for and two more, and the one that is refused; the four
sources read by scrape may take ten times their pages and ten more. No list of
a source is read past a thousand and one pages (Musopen has two lists). A
source that answers past that, or names a cursor a second time, is refused
with `grund=Seiten(...)`; nothing is written, and the run is tried again later.

**What a run leaves out.** A Gutenberg run names the records that failed and
why (`ausgefallen=2/1100 ausfallgrund=Status(500):2`); a work whose record
failed stays as it was, a new one comes with the next full pass. The run ends
early when the mirror asks to come back later, after ten records in a row
without an answer, or when more than a tenth failed. A Radio Browser run names
a server it went past (`uebergangen=...`). Every run ends after four hours
(`grund=Holen(Frist)`). A run that ends early writes nothing and is tried
again.

**Switch it off:** `docker compose --profile katalog stop maer-sync-abruf`,
unset `MAER_SYNC_KATALOG`, and `docker compose up -d`; the catalog paths
answer 404 again. (If the variable stands in `.env`, take the line out there.)

**Remove the volume of the catalog** only when you want the space back; the
next run rebuilds it. The service mounts it too, so both containers have to be removed first.
`down` without `-v` leaves the store and the key where they are:

    docker compose --profile katalog down
    docker volume rm maer-sync_maer-sync-katalog
    docker compose up -d

The last line creates the volume again, empty.

---

Other pages: [Setting it up by hand](setup.md) · [Running it in a container](container.md) · [The catalog index (optional)](catalog.md) · [Operating a running host](operation.md) · [Accounts and signing in](accounts.md) · [How it is built](design.md) · [Tests and measurements](testing.md)

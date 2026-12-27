# Die Bau-Vorrichtung

`bau.sh` reicht seine Argumente an `cargo` im gepinnten Abbild weiter:

    werkzeug/bau.sh --version
    werkzeug/bau.sh test
    werkzeug/bau.sh build --release

**Warum im Container.** Das Lieferstueck ist ein statisches Binary, und Debian
13 hat keine Rust-Standardbibliothek fuer musl (gemessen an `apt-cache`:
`libstd-rust-dev` ohne musl-Ziel). Das Abbild `rust:1.100.1-alpine` bringt musl
nativ mit, sein Vorgabe-Ziel ist `x86_64-unknown-linux-musl` auf dem x86_64-Wirt und
`aarch64-unknown-linux-musl` auf dem aarch64-Wirt. Beide Wirte bleiben ohne
Werkzeugkette, und der Rueckweg heisst Abbild wegwerfen.

**Gepinnt am Index-Digest**, nicht am Etikett, und fail-closed: liegt das
Abbild nicht vor, bricht der Bau ab und nennt den Holbefehl, statt auf ein
Etikett auszuweichen.

**Eine eigene Schicht, und nur eine.** `Dockerfile` hält auf dem gepinnten
Grundabbild genau ein Paket fest: `musl-dev`. Jede Crate mit einem Proc-Macro
(hier `curve25519-dalek-derive`) wird als Shared Object für den Wirt gebaut,
wobei `ld` die Startdateien der C-Bibliothek sucht. `rust:1.100.1-alpine`
bringt `musl-dev` 1.2.6 schon mit (gemessen am 23.12.2026, das Abbild von Rust
1.85.1 tat das nicht); die Zeile bleibt als Prüfung stehen. `bau.sh` baut die
Schicht beim ersten Aufruf selbst.

**Gepinnt ist die Fassung, nicht die Revision** (`musl-dev~1.2.6`). Alpine
hält je Fassung nur die neueste Revision im Index. Ein Pin auf `1.2.5-r11`
brach am 08.11.2026 jeden Bau, weil der Index nur noch `1.2.5-r12` führte.
Eine Revision ist eine Korrektur derselben Fassung; zwei Wirte können also
zwei Revisionen bekommen, nie zwei Fassungen. `tests/abbild.rs` hält beide
Dockerfiles gleich und weist einen Pin mit `=` ab.

**Statisch heisst: Ziel setzen UND `+crt-static`.** Gemessen, und der frueheste
Stand dieses Skripts hatte es anders begruendet: ohne gesetztes Ziel gilt der
Schalter auch fuer Proc-Macros, und der Bau bricht ab. Mit gesetztem Ziel gilt
er nur fuer das Ziel. Der Beweis ist nicht `ldd` (das nennt bei static-pie den
Lader ohnehin), sondern **ein Lauf in einem Abbild ohne musl**: dort startet das
Erzeugnis und rechnet die Vektoren nach, waehrend die Fassung ohne Schalter
nicht einmal anlaeuft.

**Ein Tor für alle.** `tor.sh` misst einen Stand: die Rust-Zeugen des Dienstes
und des Abrufprogramms, die Zäune des Repos, die Zeugen der Haken und die des
Tors am Server. Jeder Schritt zählt seine Fälle, und einer ohne Fall ist rot.
Bei den Rust-Zeugen muss die Zahl zu dem passen, was jede Testdatei ankündigt,
damit kein Ergebnis unbemerkt aus dem Protokoll fällt.
`vor-dem-commit.sh`, `push.sh` und der CI-Lauf (`ci.sh`) fahren alle dieses eine
Tor. `vor-dem-commit.sh` nimmt vorher alles in den Index auf, denn ein Zaun
fragt git, was verfolgt ist, und sähe eine nur angelegte Datei nicht.

**Die Zäune des Repos bleiben in Python, und nur sie.** Es sind alle
`tests/test_*.py`. Sie brauchen git oder eine Shell, und beides gibt es auf dem
Wirt, nicht im Bau-Abbild der Rust-Suite. Ihnen genügt die Standardbibliothek.
`python3 -m unittest discover -s tests -t .` fährt sie allein. Gemeinsam nutzen
sie `tests/gitquery.py` (kann diese Kopie die Frage beantworten?),
`tests/hookrules.py` (die Regeln der Haken) und `tests/workflows.py`.

**Vor `main` und vor einem Tag werden die Dokumente gelesen.** `docs/documents.txt`
nennt sie alle, jedes mit seiner Art; `tests/documents.py` sagt, was ein Dokument
ist, und hält das Verzeichnis an den Dateien fest. Wer sie geprüft hat, legt an
den Commit einen Vermerk in `refs/notes/documents`:

    read=<Commit, bis zu dem der Code gelesen ist>
    since=<Commit der vorigen Prüfung, oder none>
    <Summe> <holds|corrected> <Pfad>      je Eintrag des Verzeichnisses

Die Summe ist die von git (`git rev-parse <Commit>:<Pfad>`), bei einem Ordner
die über alles darunter. Das Tor am Server (`haken/server-tor.sh`) lässt einen
Commit nur nach `main` und einen Tag nur auf ihn, wenn der Vermerk jedes
Dokument in genau dieser Form nennt, nach `read` kein Code und nicht das
Verzeichnis selbst geändert wurde und der Vermerk des grünen Laufs dabei ist.
Es beweist, dass jemand den Vermerk gesetzt hat, nicht wer.

**Die Crates stehen in `Cargo.toml` und `Cargo.lock`, und jede ist einzeln
entschieden.** Eine neue Crate ist ein Entscheid vor dem Commit, nicht ein
Commit mit Begruendung: Kandidat mit Baum, Lizenz und Pflegestand vorlegen,
`Cargo.toml` erst nach dem Wort.

## Zwei Dockerfiles, und warum

`werkzeug/Dockerfile` ist die Bau-Schicht fuer `bau.sh`: das gepinnte
Grundabbild plus `musl-dev`, sonst nichts. Das `Dockerfile` an der Wurzel ist
das Betriebsabbild: es baut in derselben Umgebung und legt am Ende NUR das
Binary in ein leeres Abbild (`FROM scratch`). Ein Dockerfile kann kein anderes
einbinden, also stehen der Digest und die `musl-dev`-Fassung zweimal da.
`tests/abbild.rs` haelt beide Stellen und `bau.sh` gleich; wer einen Pin
bewegt, bewegt alle drei, oder die Suite wird rot.

## Die Proben gegen einen LAUFENDEN Dienst

    python3 werkzeug/gegenprobe.py --gegen http://127.0.0.1:8081 --zeichen <wert>
    python3 werkzeug/horchprobe.py --gegen http://127.0.0.1:8081 --zeichen <wert>

`gegenprobe.py` spielt `vektoren/wege.json` über eine echte Leitung ab,
`horchprobe.py` die Horcher-Tafel über einen echten WebSocket. Mit
geschlossenen alten Wegen (`--welche geschlossen`, `--geschlossen`) fahren sie
den Tunnel. `geheimnisprobe.py <erzeugnis>` startet das Erzeugnis selbst in
einer Wegwerf-Aufstellung und geht jeden Weg eines Geheimnisses. Alle drei sind
KLIENT und teilen sich `klient/`. Ausgang 0 heißt wie erwartet, 1 mindestens
eine Abweichung, 2 nicht gemessen.

**Der Handschlag braucht `cryptography`, und nur er.** X25519 und
ChaCha20-Poly1305 hat die Standardbibliothek nicht. Der Dienst selbst braucht
davon nichts. Wer die Proben fährt, nimmt das Paket seines Systems (auf Debian
`python3-cryptography`) oder eine eigene Umgebung.

**`wege.json` ist eingefroren** (siehe `vektoren/README.md`): die Aufzeichnung
der Fassung 5. Was Fassung 6 bewusst anders beantwortet, steht mit Grund in
`vektoren/wege-v6.json`, und die Gegenprobe erwartet dort diese Antwort. Sie
braucht einen frischen Speicher mit dem Konto und dem Schriftstück, die ihr
Kopf nennt, denn ein Fall schreibt.

# Die Vektoren des Dienstes

Hier liegen Eingaben und erwartete Antworten als Daten, getrennt von jeder
Umsetzung. Wer einen eigenen Client oder einen eigenen Dienst nach
`CONTRACT.md` schreibt, misst sich an denselben Dateien wie die Tests hier.

**Die Dateien werden nicht nachgezogen.** Antwortet der Dienst auf einen Fall
anders, als die Datei sagt, ist das ein Fehler im Dienst oder eine neue Fassung
des Vertrags. Im zweiten Fall steht die Ausnahme mit ihrem Grund im Test, und
die Datei bleibt, wie sie ist. Die erwarteten Antworten einer neuen Fassung
werden aus dem Vertragstext abgeleitet und nicht aus dem Dienst: Aus dem Dienst
gezogen, bestätigten sie nur, was er ohnehin tut.

## Wer welche Datei braucht

**Ein Client** braucht, in dieser Reihenfolge:

1. `abdruecke.json`: den Fingerabdruck, den er beim ersten Kontakt festhält.
2. `noise-nk.json`, und für `/v2/session` `noise-nkhfs.json`: den Handschlag.
   Die Seite des Initiators ist der Client.
3. `rahmen.json` und `kopf-und-schluessel.json`: was in einer Sitzung
   versiegelt reist.
4. `sign-in-v6.json`: aus Passwort und Salz den Beweis und den Schlüssel der
   Feed-Zugangsdaten.
5. `wege-v6.json` und `faelle-v6.json`: welcher Status mit welchem Grund
   zurückkommt. `horcher.json` nennt die Schließcodes des Changes-Sockets.
6. `katalog/wege.json`, wenn er den Katalog-Index liest.

**Ein Dienst** braucht dieselben Dateien von der anderen Seite, dazu
`wege.json` (die Reihenfolge der Tore), `schreiben.json` (wann ein
Schreibvorgang abgewiesen wird) und `abweisung.json`. Die übrigen Dateien
halten das Innere dieses Dienstes fest: seine Befehle, sein Protokoll, seine
gespeicherte Form. Der Vertrag verlangt davon nichts.

**Gegen einen laufenden Dienst** spielen `werkzeug/gegenprobe.py` die Wege und
`werkzeug/horchprobe.py` den Changes-Socket ab, auch gegen einen fremden (siehe
`werkzeug/README.md`).

## Wie die Dateien zu lesen sind

- Felder, die auf `_hex` enden, sind Bytes in Hexadezimalschreibweise, mit
  `_base64` in Base64.
- `was`, `wie`, `quelle`, `verfahren`, `gestalt`, `warum`, `hinweis…` am Kopf
  einer Datei und jedes Feld, das mit `_` beginnt, beschreiben nur. Kein Test
  rechnet damit. Im Ordner `katalog/` ist `quelle` dagegen der Name der Quelle.
- `name` ist der Name des Falls. Ausnahmen in `tests/wege.rs` und in
  `wege-v6.json` zeigen mit ihm auf den Fall; er ändert sich deshalb nicht.
- `<zeichen>`, `<geheimnis>`, `<sitzung>` und Ähnliches stehen für Werte, die je
  Lauf wechseln oder geheim sind. Kein Wert, der ein Konto öffnet, steht in
  einer Datei, außer den Passwörtern und Schlüsseln, die nur für diese Vektoren
  gemacht sind.
- Die Fälle von `wege.json` laufen in ihrer Reihenfolge auf einem gemeinsamen
  Speicher, ebenso in `befehle.json` die mit demselben `lauf`: Einige schreiben,
  und spätere sehen das. Welches Konto und welches Dokument `wege.json` am Anfang
  erwartet, steht im Kopf von `werkzeug/gegenprobe.py`.

## Was hier liegt, und was es beweist

Ein Vektor aus einer anderen Umsetzung desselben Formats beweist, dass beide
gleich sind, nicht dass sie richtig sind. Richtig heißt: Jemand Drittes kann den
Wert nachrechnen, oder er stammt von dort. Die Spalte »Herkunft« sagt, was
jeweils gilt. »Python-Umsetzung« meint eine frühere, eigene Umsetzung der
Vertragsfassung 5, die nicht in diesem Repository liegt.

| Datei | Inhalt | Herkunft | gelesen von |
|---|---|---|---|
| `noise-nk.json` | zwei Handschläge `Noise_NK_25519_ChaChaPoly_SHA256` mit Transportnachrichten | veröffentlichte Vektoren zweier fremder Umsetzungen (cacophony, snow), unverändert | `tests/vektoren.rs`, `tests/test_probes.py` |
| `noise-nkhfs.json` | der hybride Handschlag von `/v2/session` (X25519 und ML-KEM-768): zwei Handschläge, zwei Abweisungen | für diese Suite gibt es keine veröffentlichten Vektoren; die ML-KEM-Werte stimmen zwischen OpenSSL und RustCrypto überein, die X25519-Schlüssel sind die aus `noise-nk.json` | `tests/handschlag_hybrid.rs` |
| `sign-in-v6.json` | Passwort, Salz, Beweis und Feed-Schlüssel für drei Passwörter | nach dem Vertrag, zweimal unabhängig gerechnet; nachrechenbar mit PBKDF2 und HKDF | `tests/ein_geheimnis.rs`, `tests/faelle_v6.rs`, `werkzeug/geheimnisprobe.py` |
| `faelle-v6.json` | die Antworten der Wege von Fassung 6, einzeln und in Abläufen | aus dem Vertragstext geschrieben; jeder Fall nennt seine Zeile | `tests/faelle_v6.rs`, das auch den SHA-256 der Datei festhält |
| `wege.json` | jeder Weg der Fassung 5 mit Status, Kopfzeilen und Körper, dazu der Tunnel | gemessen an der Python-Umsetzung | `tests/wege.rs`, `tests/test_probes.py`, `werkzeug/gegenprobe.py` |
| `wege-v6.json` | die Fälle aus `wege.json`, die Fassung 6 anders beantwortet, je mit Grund | aus dem Vertragstext abgeleitet | `tests/test_probes.py`, `werkzeug/gegenprobe.py` |
| `horcher.json` | der Changes-Socket: angenommen oder nicht, Schließcode, Ansage | gemessen an der Python-Umsetzung | `tests/horcher.rs` |
| `abweisung.json` | Status und Körperlänge, wenn der Socket nicht aufgeht | gemessen an der Python-Umsetzung unter uvicorn | `werkzeug/horchprobe.py`, nur gegen einen laufenden Dienst |
| `schreiben.json` | die Tore eines Schreibvorgangs: Rotation, Größe, Format, Version, Pfade | erzeugt mit der Python-Umsetzung | `tests/schreiben.rs` |
| `rahmen.json` | der Rahmen innerhalb einer Sitzung, gültig und ungültig | erzeugt mit der Python-Umsetzung, ohne unabhängige Gegenrechnung | `tests/vektoren.rs` |
| `abdruecke.json` | der Fingerabdruck zu vier Schlüsseln | erzeugt mit der Python-Umsetzung und ein zweites Mal aus SHA-256 und der Alphabet-Tabelle gerechnet | `tests/vektoren.rs` |
| `kopf-und-schluessel.json` | der Kopf von Anfrage und Antwort, und was mit dem Schlüssel auf der Platte geschieht | erzeugt mit der Python-Umsetzung, jeder Fehlerfall gerufen | `tests/kopf_und_schluessel.rs` |
| `zeichen.json` | Digest eines Tokens, Kopfzeile, gespeicherte Form eines Geheimnisses | erzeugt mit der Python-Umsetzung | `tests/zeichen.rs` |
| `sitzungen.json` | wann eine Sitzung endet, und welche bei voller Tafel weicht | erzeugt mit der Python-Umsetzung | `tests/sitzungen.rs` |
| `rueckkehr.json` | das Urteil über eine geprobte Wiederherstellung | erzeugt mit der Python-Umsetzung | `tests/rueckkehr.rs` |
| `protokoll.json` | die Zeile im Log zu jeder Abweisung, und was in keiner stehen darf | gemessen an der Python-Umsetzung | `tests/protokoll.rs` |
| `befehle.json` | Ausgang und Satz der Befehle für den Betrieb | gemessen an der Python-Umsetzung, mit `gemessen_an` am Rust-Programm | `tests/settings_wire.rs`, `tests/test_guides.py` |
| `katalog/` | Antworten der Katalog-Quellen und was der Index daraus macht | siehe unten | `abruf/tests/vektoren_*.rs`, `abruf/tests/lauf_gutenberg.rs`, `tests/katalog_wege.rs` |

So laufen die Tests, die das lesen:

    werkzeug/bau.sh test --offline
    werkzeug/bau.sh test --offline --manifest-path abruf/Cargo.toml
    python3 -m unittest discover -s tests -t .

Auf dem Wirt braucht es dafür keine Rust-Werkzeugkette: Gebaut wird im
gepinnten Abbild. In einem frischen Klon holt `werkzeug/bau.sh fetch --locked`
zuerst die Crates.

## Die Verfahren, in einem Satz je Datei

- **Fingerabdruck:** SHA-256 des rohen 32-Byte-Schlüssels, die ersten 15 Byte,
  Crockford-Base32 (`0123456789ABCDEFGHJKMNPQRSTVWXYZ`, ohne `I`, `L`, `O`, `U`),
  24 Zeichen in sechs Gruppen von vier. Ein Schlüssel anderer Länge wird
  abgewiesen.
- **Rahmen:** zwei Byte Kopflänge big endian, dann ein JSON-Kopf mit sortierten
  Schlüsseln und ohne Leerzeichen, dann der rohe Körper. Der Körper geht nicht
  durch JSON. `ungueltig` führt vier Formen von »kein Rahmen«, die alle denselben
  Fehler ergeben.
- **Handschlag:** Ein Lauf spielt jeden Vektor mit den vorgegebenen
  Ephemeral-Schlüsseln ab und vergleicht jede Nachricht Byte für Byte. Außerhalb
  der Tests ist ein vorgegebener Ephemeral-Schlüssel ein Fehler.
- **Ableitung:** PBKDF2-HMAC-SHA256 über das Passwort in Unicode NFC, dann zweimal
  HKDF-SHA256 mit den Infotexten aus dem Vertrag.

## Der Kopf eines Rahmens: eine Bedeutung, zwei erlaubte Schreibweisen

Der Kopf ist ein JSON-Objekt in UTF-8 mit sortierten Schlüsseln. Zeichen
außerhalb von ASCII dürfen roh oder entwertet (`\u00e4`) geschrieben werden,
gelesen wird die Bedeutung. `src/frames.rs` schreibt roh, `json.dumps` von Python
entwertet. Ein Leser muss beide Schreibweisen annehmen.

Der Abschnitt `gleiche_bedeutung` in `rahmen.json` führt deshalb einen Rahmen mit
einem Umlaut in beiden Schreibweisen (entwertet 49 Byte Kopf, roh 45) und mit
einer Bedeutung. Der Test prüft, dass beide dieselbe Bedeutung ergeben und dass
die eigene Schreibweise genau eine der beiden ist.

## `wege.json`: die Reihenfolge der Tore

Jeder Fall ist gerufen worden, und hier steht die Antwort. Was die Datei
festhält, ist vor allem die Reihenfolge, in der geprüft wird. An drei Stellen
liegt eine zweite Umsetzung leicht anders:

- `/v1/health` antwortet **vor der Methodenprüfung**, also auch auf `POST`,
  und auch bei geschlossenen alten Wegen.
- Das Tor der alten Wege steht **vor** der Prüfung des Tokens. Sind sie
  geschlossen, ist eine Anfrage mit gültigem Token 426 und nicht 401, und ein
  unbekannter Weg 426 und nicht 404.
- Die Prüfung des Bereichs steht **nach** der Wegerkennung. Ein unbekannter Weg
  mit kaputtem Bereich ist 404, nicht 400.

Der Abschnitt `tunnel` fährt eine echte Sitzung von der Seite des Clients. Der
Kopf einer Anfrage darin ist `{method, target, headers}`, das Fragezeichen steht
im Ziel. Der Handschlag ist zufällig, also stehen dort Status und Satz und nicht
die Bytes; die Bytes stehen in `noise-nk.json`. Zwei Ergebnisse überraschen
leicht: Die Weigerung »this path is not answered inside a session« reist
**unversiegelt**, und eine falsche `Content-Length` im Rahmenkopf zählt nicht,
weil der Körper schon ganz da ist.

Maskiert ist der Wert eines gültigen Tokens, nicht die Kopfzeile:
`Bearer nichtvergeben` und `Basic irgendwas` tragen kein Geheimnis und stehen im
Klartext. Maskierte man jede `authorization`-Zeile, würden drei verschiedene
Fälle zu einem.

Was Fassung 6 anders beantwortet, steht in `wege-v6.json` und, mit demselben
Grund, in `tests/wege.rs`. Für die Wege der Anmeldung gilt `faelle-v6.json`.

## `abweisung.json`: ein Socket, der nicht aufgeht

Die Schließcodes in `horcher.json` gibt es auf der Leitung nur, wenn der Socket
schon offen ist. Davor wird aus jedem ein HTTP-Status: `403` mit leerem Körper,
ob falscher Weg, fehlendes Token, unbekanntes Token oder erfundene Sitzung.

Die Datei nennt nur Status und Körperlänge. Die übrigen Kopfzeilen gehören dem
Server, der antwortet, und wechseln zwischen zwei Fassungen desselben Servers.
Die Körperlänge steht dabei, weil sie zwei Antworten trennt, die im Client gleich
aussehen: Ohne `content-length: 0` schickt hyper den leeren Körper als `chunked`,
mit fünf Byte Abschlussmarke auf der Leitung.

## `befehle.json`: was man im Betrieb sieht

Jeder Fall nennt Ausgangscode und Satz eines Befehls. Der Code zählt so viel wie
der Satz: Ein Zeitplan, der eine Sicherung fährt, alarmiert nach ihm.

**Fälle mit `gemessen_an` sind am Rust-Programm gemessen**, weil es dort anders
antwortet oder weil es den Befehl vorher nicht gab: »backup without a store«
legt nichts an und endet mit 2, und »account-remove on one that is not there«
fragt nach dem Konto, bevor es eine Sicherung macht. `umgebung` nennt, was ein
solcher Fall zusätzlich setzt.

Die Fälle eines Laufs teilen sich den Speicher: »account with the same name
twice« ist nur dann ein Fall, wenn das Konto vorher angelegt wurde. Die Datei
nennt deshalb je Fall ihren `lauf`, und `tests/settings_wire.rs` fährt jeden Lauf
in dieser Reihenfolge.

**Zwei Sorten Text stammen nicht vom Dienst und werden nicht ganz verglichen.**
Bei einem fehlenden Argument steht der Wortlaut von Pythons `argparse` in der
Datei (`satz_von: argparse`); verglichen wird nur der Ausgang. Hinter
`the copy did not get written:` schreibt der Datenbanktreiber (`satz_bis`);
verglichen wird bis zum Doppelpunkt.

Ein leeres Geheimnis steht als leerer Wert da und nicht als `<geheimnis>`: Sonst
setzte das Abspielen ein gültiges ein, und »account with an empty secret« prüfte
das Gegenteil.

## `katalog/`: Antworten der Katalog-Quellen

Je Quelle und Fall ein Ordner:

- `antwort.json` (oder `antwort.rdf`, `katalogzeile.csv`) ist eine echte Antwort
  der Quelle, gekürzt auf einen Titel, ohne Kopfzeilen. Die Antworten stammen vom
  25.11.2026, die von Project Gutenberg vom 27.11.2026. Wo eine Antwort gebaut ist
  (eine Löschung als Paar `vorher`/`nachher`, eine leere oder kaputte Antwort, ein
  Titel auf zwei Regalen), sagt es ihr Feld `_quelle` oder das `_hinweis` der
  Erwartung.
- `fall.json` nennt Quelle, Kalenderjahr, Sammlung und Regal.
- `erwartet.json` nennt die Zeilen des Index oder den Fehler.

Die Erwartungen folgen den Regeln des Index. Die Gegenprobe sind die Leser in den
Apps (Swift und Kotlin), die dieselben Ordner lesen; die Musopen-Felder
`komponist`, `werk`, `interpret` und `satz` stammen aus dem Leser in Swift.

`katalog/wege.json` ist aus dem Vertragstext geschrieben: Ein Fall legt seine
Läufe der Reihe nach ab und fragt dann einmal den Dienst.

`schellack/regale.json` ist die Liste der Themenregale aus der App; Schellack
kommt nur aus Regalen, nie aus der ganzen Sammlung. Die Fälle `fremde-antwort`
halten eine Antwort fest, die zu einer anderen Abfrage gehört: archive.org gab
bei gleichem `fields` und `count` ohne Fehler die zwischengespeicherte Antwort
einer früheren Abfrage zurück. Ein Leser prüft deshalb jede Antwort gegen ihre
Abfrage (Sammlung, Regal).

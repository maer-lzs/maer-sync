# Mär Sync Service

Ein kleiner, selbst gehosteter Dienst für die Daten der App [Mär](https://maer.fm): Hörstände, Hörstatistik, Mär-Wiedergabelisten, deine Entscheidungen in der App und welches Gerät gerade spielt.

**Freiwillig, nie nötig.** Mär läuft vollständig ohne ihn. Er steht neben iCloud als zweiter Weg, und du wählst einen davon; er ersetzt iCloud nicht und ist keine Voreinstellung. Er ist für alle, die diese Daten auf einem eigenen Server haben wollen oder Geräte ohne iCloud nutzen.

> „Mär“ ist ein altes deutsches Wort für Erzählung oder Geschichte. Der Dienst ist ein einziges, statisch gelinktes Rust-Programm mit einer SQLite-Datei, betrieben hinter einem Proxy, der das Zertifikat hält, oder in einem Container.

> **Hinweis:** Dies ist ein privates Hobbyprojekt ohne Gewähr.

**Zuhause:** <https://maer.fm> · **Quelltext:** <https://github.com/maer-lzs/maer-sync> · **App:** <https://github.com/maer-lzs/maer>

## Was er speichert

Eine SQLite-Datei hält alles, was der Dienst weiß, je Konto in sechs Arten von Dokumenten:

- `stands`: Hörstände
- `stats`: Hörstatistik
- `playlists`: Mär-Wiedergabelisten
- `choices`: deine Entscheidungen in der App
- `claim`: welches Gerät gerade spielt, damit das andere aufhört
- `feedauth`: Zugangsdaten zu Feeds, auf dem Gerät versiegelt mit einem Schlüssel, der das Gerät nie verlässt

Von einem Dokument sieht sich der Dienst nur Größe und Form an; er bewahrt es auf und gibt es zurück. Jedes angemeldete Gerät bleibt über einen Socket auf dem Laufenden, der ihm sagt, wenn sich etwas geändert hat. Audio geht nie durch den Dienst.

## Was wohin reist

- **Zwischen deinen Geräten und deinem Dienst, sonst nichts.** Der Dienst stellt selbst keine Anfragen an irgendwen. Er antwortet deinen Geräten und sonst niemandem.
- **Verschlüsselt unterwegs.** Hinter einem TLS-Proxy, wie unten beschrieben. Erreicht ein Gerät den Dienst über unverschlüsseltes `http`, geht jede Anfrage in einer verschlüsselten Sitzung (Noise `NK`), gebunden an den Schlüssel deines Dienstes, den jedes Gerät beim ersten Kontakt festhält. Ein älteres Gerät, das keine Sitzung kennt, spricht dort im Klartext. `MAER_SYNC_PLAIN_WAYS=off` weist es ab, aber was es geschickt hat, ist dann schon über die Leitung gegangen; davor schützt nur TLS.
- **Kein Passwort auf dem Dienst.** Seit Vertragsversion 6 leitet ein Gerät aus dem Passwort einen Nachweis ab und meldet sich damit an; der Dienst speichert diesen Nachweis noch einmal gestreckt, nie das Passwort.
- **Was der Dienst außer den Dokumenten festhält:** deine Konten; je Gerät seinen Namen, den Digest seines Tokens und wann und in welcher Form es sich zuletzt angemeldet hat (`maer-sync devices <owner>` zeigt die Formen, nie einen Wert); und je Anfrage eine Protokollzeile mit der Adresse, von der die Verbindung kam (hinter einem Proxy dessen Adresse), Methode, Pfad, Bereich (`scope`), Status und Dauer, bei einer Abweisung auch mit dem Grund. Eine Anmeldung oder ein Passwortwechsel ergibt eine weitere Zeile mit dem Besitzer und, wenn sie gelingt, auch mit dem Gerätenamen. Nie ein Passwort, ein Token oder den Inhalt eines Dokuments.
- **Der freiwillige Katalogindex** ist ein zweites Programm, das öffentliche Kataloge fragt (archive.org, Wikimedia Commons für Musopen, Radio Browser und einen Spiegel von Project Gutenberg), höchstens eine Anfrage pro Sekunde an jede Quelle, als `Maer/1.0 (+https://maer.fm)`. Es ist aus, bis du es einschaltest, und sieht die Nutzerdaten nie.

Aussage für Aussage, mit den Pfaden und dem Vertrag: [docs/design.de.md](docs/design.de.md) und [docs/accounts.de.md](docs/accounts.de.md).

## Voraussetzungen

- Ein Linux-Server mit **Docker** (mit Compose) und git, x86_64 oder arm64; oder, für den Weg ohne Container, ein Rechner mit Docker zum Bauen des Programms und ein beliebiger Linux-Server zum Betreiben
- Ein **Name**, der auf den Server zeigt, und ein **Proxy mit TLS** davor (Caddy oder nginx; Beispiele im Schnellstart)
- **Mär** mit einer Einstellung für den Syncdienst, die Vertragsversion 6 spricht
- Sonst nichts auf dem Server: kein Interpreter, keine Systembibliothek, kein Paketmanager im Abbild

## Schnellstart

Gelaufen am 02.01.2027 aus einem frischen Klon beim Code von `v0.6.0` auf einem Debian-Server (x86_64). Der ganze Lauf mit seiner Ausgabe steht in [docs/container.de.md](docs/container.de.md).

1. Holen und starten:

       git clone https://github.com/maer-lzs/maer-sync.git
       cd maer-sync
       git checkout v0.6.0
       docker compose up -d --build
       docker compose exec maer-sync /maer-sync health

       healthy: 127.0.0.1:8099

2. Bewahre eine Kopie des Schlüssels deines Dienstes auf, außerhalb des Klons und dann weg vom Server. Jedes Gerät hält ihn fest; geht er verloren, muss jedes Gerät dem Dienst neu vertrauen, und eine App kann verlieren, was nur auf dem Gerät lag, zum Beispiel den Hörverlauf:

       docker compose cp maer-sync:/var/lib/maer-sync/identity.key ~/maer-sync-identity.key

3. Lege ein Konto an. Das Passwort kommt über stdin, nie über die Befehlszeile, und öffnet nur die erste Anmeldung:

       printf '%s' "$SECRET" | docker compose exec -T maer-sync /maer-sync account someone

       account someone laid down

4. Stell einen Proxy mit TLS davor, der das WebSocket-Upgrade durchreicht, und prüf ihn: ohne Token antwortet das Upgrade mit `403`; ein `401` heißt, dass der Proxy es verschluckt hat. **Das nginx-Beispiel lief mit nginx 1.29.8 vor dem Dienst, mit einem anderen Port und einem selbst ausgestellten Zertifikat:** Anmeldung, ein Dokument von 60 MB und ein Änderungssocket, der 125 Sekunden still war, gingen durch. Die Zeilen für Caddy und nginx: [docs/container.de.md](docs/container.de.md).

Ist `8099` auf deinem Server belegt, schreib vor dem ersten Start die Zeile `MAER_SYNC_HOST_PORT=18099` in eine Datei `.env` neben `compose.yaml`; im Container bleibt der Dienst auf `8099`.

Ohne Docker, Schritt für Schritt, mit Unitdatei und einer Sicherung, die sich selbst prüft: [docs/setup.de.md](docs/setup.de.md).

## In der App anmelden

- In Mär: Einstellungen, Abschnitt Mär-Sync-Dienst
- Adresse mit Schema, `https://sync.example.com`, der Besitzer (`someone`) und das Passwort aus Schritt 3
- Die App verlangt sofort ein neues Passwort mit mindestens zwölf Zeichen; ab dann hält der Dienst nur noch dessen Nachweis

Was ein Gerät bei der Anmeldung tut und wie ein vergessenes Passwort zurückkommt: [docs/accounts.de.md](docs/accounts.de.md).

## Sicherungen und Aktualisieren

- `maer-sync backup <datei>` kopiert den Speicher, öffnet die Kopie wie bei einer Wiederherstellung und endet nur dann mit 0, wenn jedes Dokument zurückkam. Ein Speicher ohne Inhalt meldet `not_measured` und endet mit 1, mit Absicht.
- **Zur Sicherung gehören zwei Dinge: die Datenbank und die Schlüsseldatei.** Die Schlüsseldatei ist mit Absicht nicht in der Sicherung der Datenbank; kopier sie getrennt, einmal und nach jedem Wechsel des Schlüssels. Mit der Datenbank allein muss jedes Gerät einem neuen Schlüssel vertrauen.
- Bewahre vor einem Update das Abbild oder Programm, das gerade läuft, unter einem eigenen Namen auf. Ein älterer Tag lässt sich vielleicht nicht mehr bauen (gemessen: `v0.3.0` baut nicht mehr, weil sein Baupaket aus Alpine verschwunden ist), also ist das aufbewahrte Abbild der Rückweg.
- Wenn du eine Sicherung zurückspielst, leg den Speicher und seine Nebendateien `-wal` und `-shm` zusammen beiseite. Bleiben sie liegen, bringen sie den neueren Stand in den zurückgespielten Speicher.

Der ganze Ablauf, und was der Rückweg kostet: [docs/operation.de.md](docs/operation.de.md).

## Katalogindex (optional)

Der Dienst kann einen Index freier Kataloge tragen, damit die Geräte sie von deinem Server lesen, statt jede Quelle selbst zu fragen. Aus, solange du nicht `MAER_SYNC_KATALOG` setzt und das Profil des Abrufprogramms startest:

    echo MAER_SYNC_KATALOG=/var/lib/maer-sync-katalog/katalog.db >> .env
    docker compose --profile katalog up -d

Was es fragt, was es speichert und wie du es wieder abschaltest: [docs/catalog.de.md](docs/catalog.de.md).

## Weitere Dokumentation

- [Im Container betreiben](docs/container.de.md), der Schnellstart so, wie er gelaufen ist, und was das Abbild entscheidet
- [Von Hand einrichten](docs/setup.de.md), und die Umgebung, die der Dienst liest
- [Einen laufenden Server betreiben](docs/operation.de.md): Updates, der Rückweg, die Identität des Dienstes
- [Konten und Anmeldung](docs/accounts.de.md)
- [Der Katalogindex](docs/catalog.de.md)
- [Wie es gebaut ist](docs/design.de.md): der Kern, die Schale und was er nicht verstehen wird
- [Tests und Messungen](docs/testing.de.md)
- [Der Vertrag](CONTRACT.md), dieselbe Datei wie in der App (englisch)

Alle Seiten auch auf Englisch: [README.md](README.md).

## Fragen, Fehler und Ideen

Öffne ein [Issue auf GitHub](https://github.com/maer-lzs/maer-sync/issues/new/choose). Issues sind öffentlich, lass also bitte Passwörter, Tokens und Serveradressen weg. Ein Sicherheitsproblem meldest du [vertraulich](SECURITY.md).

Dieses Repository auf GitHub ist ein Spiegel, gearbeitet wird an anderer Stelle. Ein Pull Request lässt sich dort nicht mergen, fang deshalb bitte mit einem Issue an.

## Lizenz

GPL-3.0-or-later, siehe [LICENSE](LICENSE). Zusätzlich gelten Bedingungen nach GPL-3.0 Abschnitt 7, siehe [LICENSE-ADDITIONAL-TERMS](LICENSE-ADDITIONAL-TERMS). Das Abrufprogramm trägt die Lizenztexte der Crates, die es zusätzlich zu denen des Dienstes verwendet, aufgeführt in [abruf/FREMDTEILE.md](abruf/FREMDTEILE.md).

## Über dieses Projekt

Der Mär-Sync-Dienst ist mit Unterstützung von KI entstanden: Anthropic Claude (Opus, Sonnet und Fable), dazu lokal betriebene Modelle mit offenen Gewichten (qwen3, devstral und OpenAIs offene gpt-oss-Gewichte) über Ollama für Werkzeuge.

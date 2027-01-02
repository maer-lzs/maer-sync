# Im Container betreiben

Der Schnellstart mit Docker, so wie er gelaufen ist, und was das Abbild und die Compose-Datei entscheiden. Zurück zur [README](../README.de.md).

## Schnellstart mit Docker

**Gelaufen am 02.01.2027 auf einem Debian-Server (x86_64, Docker 29.10.2, Compose
5.8.1)**, aus einem frischen Klon von `github.com/maer-lzs/maer-sync` beim Code
von `v0.6.0`, mit eigenem Projektnamen und Port neben einem laufenden Dienst
(`COMPOSE_PROJECT_NAME=maer-sync-probe`, `MAER_SYNC_HOST_PORT=18199`). Die
Ausgabe unter jedem Befehl ist die, die zurückkam; wo der veröffentlichte Port
erscheint, ist es dieser Port. **In dieser Probe nicht gelaufen: die App
(Schritt 6)**, denn die Anmeldung braucht ein Gerät mit ihr. Caddy, wie in
Schritt 4, lief am selben Tag vor dem Programm, mit einem selbst ausgestellten
Zertifikat: Anmeldung, Dokumente von 2,5 MB und der Socket gingen durch.

Du brauchst einen Linux-Server mit Docker (mit Compose) und git, und einen
Namen, der auf ihn zeigt, hier `sync.example.com`. Sechs Schritte von nichts
bis zu einem angemeldeten Gerät:

**1. Holen und starten.** Der erste Start baut das Abbild und braucht das
Netz; der Bau dauerte auf dem gemessenen Server 84 Sekunden, das Grundabbild
war dort schon da; auf einem langsameren dauert er länger.

    git clone https://github.com/maer-lzs/maer-sync.git
    cd maer-sync
    git checkout v0.6.0
    docker compose up -d --build
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**2. Den Schlüssel notieren und eine Kopie davon behalten.** Der erste Start
erzeugt den Schlüssel dieses Dienstes und sagt das im Log. Jedes Gerät pinnt
ihn beim ersten Kontakt; geht der Schlüssel verloren, muss jedes Gerät dem
Dienst erneut vertrauen, und eine App kann verlieren, was nur auf dem Gerät
lag, zum Beispiel den Hörverlauf.

    docker compose logs --no-log-prefix maer-sync | grep 'answers as'

    this service now answers as TPNW-8BC8-Z8ZH-PRZ6-VEX9-XWZ0

    docker compose cp maer-sync:/var/lib/maer-sync/identity.key ~/maer-sync-identity.key

Die Schlüsseldatei ist 45 Bytes groß. Die Kopie liegt außerhalb des
Klons, damit kein `git add` sie mitnimmt. Leg sie an einen sicheren Ort, fern
von diesem Server, und lösch sie hier. (Der Fingerabdruck oben gehörte zum Wegwerfdienst der
Probe, den es nicht mehr gibt.)

**3. Ein Konto anlegen.** Das Passwort kommt über stdin, nie über die
Befehlszeile. Es öffnet nur die erste Anmeldung: das erste Gerät setzt im
selben Schritt ein neues.

    printf '%s' "$SECRET" | docker compose exec -T maer-sync /maer-sync account someone

    account someone laid down

    docker compose exec maer-sync /maer-sync devices someone

    account someone: form=secret set-by-operator=no moved-at=not yet
    no device has signed in since version 6

Ein Konto, das schon da ist, wird abgewiesen, und der Befehl endet mit 1:

    refused: an account named 'someone' is already here

**4. Einen Proxy mit TLS davorsetzen.** Er muss das WebSocket-Upgrade
durchreichen, und er muss `X-Real-IP` senden. Mit Caddy, das das Zertifikat
selbst holt und das Upgrade von sich aus durchreicht:

    sync.example.com {
        reverse_proxy 127.0.0.1:8099 {
            header_up X-Real-IP {remote_host}
        }
    }

Mit nginx, im `server`-Block, der das Zertifikat für den Namen schon hält:

    location /v1/changes {
        proxy_pass http://127.0.0.1:8099;
        proxy_http_version 1.1;
        proxy_set_header Upgrade    $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header X-Real-IP $remote_addr;
        proxy_read_timeout 3600s;
    }
    location / {
        client_max_body_size 64m;
        proxy_pass http://127.0.0.1:8099;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
    }

**Das nginx-Beispiel lief mit nginx 1.29.8 vor dem Dienst, mit einem anderen
Port und einem selbst ausgestellten Zertifikat:** Anmeldung, ein Dokument von
60 MB und ein Änderungssocket, der 125 Sekunden still war, gingen durch.

**`client_max_body_size` gehört dazu.** Ohne die Zeile nimmt nginx 1 MiB und
beantwortet ein größeres Dokument selbst mit `413`: diese Art von Dokument wird
nicht mehr abgeglichen, und im Log des Dienstes steht nichts. `64m` ist die Grenze des
Dienstes; wer `MAER_SYNC_MAX_BODY_BYTES` anhebt, hebt beide an. Caddy setzt von
sich aus keine Grenze.

**5. Schlüssel und Socket durch den Proxy belegen.** `/v2/key` antwortet mit
der Vertragsversion in einem Header. Ohne Token beantwortet der Dienst das
Upgrade mit `403`: das Upgrade ist durchgekommen. Ein `401` (`426` bei
abgeschalteten unverschlüsselten Wegen) heißt, der Proxy hat es verworfen, und
der Push wird fehlen, während alles andere gut aussieht. In der Probe gingen
beide ohne Proxy an den veröffentlichten Port:

    curl -s -D - -o /dev/null https://sync.example.com/v2/key | grep -i -E '^HTTP|x-maer'

    HTTP/1.1 200 OK
    x-maer-contract: 6

    curl -s -o /dev/null -w '%{http_code}\n' -N \
      -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
      -H 'Sec-WebSocket-Version: 13' \
      -H "Sec-WebSocket-Key: $(head -c16 /dev/urandom | base64)" \
      https://sync.example.com/v1/changes

    403

**6. Die App mit dem Dienst verbinden.** In Mär: Einstellungen, der Abschnitt
zum Mär-Sync-Dienst. Die Adresse mit ihrem Schema (`https://sync.example.com`),
der Besitzer (`someone`) und das Passwort aus Schritt 3. Die App fragt sofort
nach einem neuen Passwort mit mindestens zwölf Zeichen.

**Eine Sicherung eines Speichers, in dem nichts steht, besteht nicht.** Direkt
nach Schritt 3 hat noch kein Gerät etwas geschrieben, und die Sicherung der
Probe sagte genau das und endete mit 1, wie sie soll (siehe [Schritt 9 in „Von Hand einrichten“](setup.de.md)):

    docker compose exec maer-sync /maer-sync backup /var/lib/maer-sync/probe-backup.sqlite

    not_measured: not measured, the backup held no documents

### Den Container aktualisieren, und der Rückweg

Gelaufen am 23.12.2026 mit eigenem Projektnamen: von `v0.4.1` auf einen
Build, der das Schema des Speichers anhebt, und zurück. Das neue Abbild war
vorher gebaut, die Zeile mit `git` und das `--build` gehörten also nicht zu
diesem Lauf.
**`v0.5.0` und `v0.6.0` verwenden denselben Speicher.** Für den Rückweg zwischen
diesen beiden reicht deshalb das ältere Abbild, es muss nichts zurückgespielt
werden. Getestet am 02.01.2027 mit zwei angemeldeten Geräten, hin, zurück und
wieder hin: Beide blieben angemeldet, und nichts ging verloren.
**Wenn du Werte wie `MAER_SYNC_HOST_PORT` oder `MAER_SYNC_KATALOG` vor einen Befehl
geschrieben hast, trag sie zuerst in eine Datei `.env` neben `compose.yaml` ein.**
Sonst starten die folgenden Befehle den Dienst ohne sie.
**Behalte das Abbild, das gerade läuft, unter einem eigenen Namen und sichere
den Speicher damit, bevor du das nächste baust.**

    docker image tag maer-sync:local maer-sync:previous
    docker compose stop maer-sync
    docker compose run --rm maer-sync backup /var/lib/maer-sync/before-update.sqlite

    fits: 2 documents, 47 bytes, came back unchanged

    mkdir -p -m 700 ~/maer-sync-backup
    docker compose cp maer-sync:/var/lib/maer-sync/before-update.sqlite ~/maer-sync-backup/before-update.sqlite

Die Sicherung enthält nur die Datenbank; die Kopie von `identity.key` aus
Schritt 2 des Schnellstarts ist die andere Hälfte. Mach weiter, wenn da `fits` steht. (Ein Speicher ohne Dokumente sagt
`not_measured`; die Kopie mit seinen Konten entsteht trotzdem, wenn dort noch
keine liegt.) Dann die neue Version:

    git fetch origin && git checkout <the new tag>
    docker compose up -d --build
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**Mit dem [Katalogindex](#der-katalogindex-im-container) ist das Abrufprogramm
ein eigenes Abbild**, und die Zeile oben lässt das alte weiterlaufen. Bau und starte
beide:

    docker compose --profile katalog up -d --build

Die Geräte warten, solange der Dienst gestoppt ist, und holen danach auf.

**Der Rückweg, zuerst nur das Abbild.** Er behält alles, was seitdem
geschrieben wurde, und er reicht, solange die neue Version das Schema des
Speichers gelassen hat, wie es war:

    docker image tag maer-sync:previous maer-sync:local
    docker compose up -d --no-build --force-recreate maer-sync
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

Kommt der Dienst nicht hoch und sagt `docker compose logs maer-sync` `the
store is at schema 4 and this service only knows 3` (die Zahlen können andere
sein), muss auch die Sicherung zurück. **Was nach der Sicherung geschrieben
wurde, fehlt dann im Dienst**, also kommt zuerst das ganze Volume beiseite, in
einen Ordner mit der Uhrzeit im Namen. Füg es als einen Block ein: Er endet an der
ersten Zeile, die scheitert, und ein zweiter Rückweg rührt nie an, was der erste
beiseitegelegt hat (zweimal hintereinander gelaufen am 24.12.2026, von `v0.4.1` auf
einen neueren Build und zurück).

    ( set -e
      test -s ~/maer-sync-backup/before-update.sqlite
      aside=~/maer-sync-backup/after-update-$(date +%Y%m%d-%H%M%S)
      mkdir -m 700 "$aside"
      docker compose stop maer-sync
      docker compose cp maer-sync:/var/lib/maer-sync "$aside"
      : > ~/maer-sync-backup/empty
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-wal
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-shm
      docker compose cp -a ~/maer-sync-backup/before-update.sqlite maer-sync:/var/lib/maer-sync/store.sqlite
      docker compose up -d --no-build maer-sync )
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**Die zwei leeren Dateien sind keine Verzierung.** `store.sqlite-wal` hält die
letzten Schreibvorgänge des neueren Builds, und SQLite würde sie in den
zurückgelegten Speicher spielen: ohne die leeren Dateien weist der ältere Build
ab wie zuvor, so gemessen.
Das Abbild hat keine Shell, mit der sich eine Datei löschen ließe, und eine
leere `-wal` sagt dasselbe wie keine. **`-a` gibt die Dateien dem Benutzer des
Dienstes**; ohne es kann der Dienst seinen Speicher nicht schreiben. Im Ordner
`after-update-…` liegt auch der private Schlüssel des Dienstes: halt ihn
privat und lösch ihn, wenn du ihn nicht mehr brauchst.

**Auch die Passwörter und Anmeldungen der Sicherung sind wieder da.** Wurde danach ein
Passwort geändert oder ein Gerät abgemeldet, führ einmal je Konto
`docker compose exec maer-sync /maer-sync reset <owner>` aus; warum, steht in
[Einen laufenden Server betreiben](operation.de.md#einen-laufenden-server-aktualisieren-und-der-rückweg).

**Kam der Speicher nicht aus `backup`**, sondern aus einer Kopie des Volumes, oder
stammt die Sicherung von einem Build, der `after-restore` nicht kennt, muss der Befehl
einmal laufen, mit einem Build, der ihn kennt (warum, steht in
[Einen laufenden Server betreiben](operation.de.md#einen-laufenden-server-aktualisieren-und-der-rückweg)).
Das vorherige Abbild kann dafür zu alt sein: Dann sagt es `no such command:
after-restore`, ändert nichts, und der Dienst läuft ohne ihn. Mach weiter wie oben und führ
den Befehl **nach dem nächsten Update** aus, sobald das neue Abbild gebaut ist:

    docker compose stop maer-sync
    docker compose run --rm maer-sync after-restore

    from here on every document gets versions no device has seen; nothing else was changed
    the passwords and sign-ins of the copy count again, also those ended since it was made; to end them: maer-sync reset <owner>
    accounts: someone

    docker compose up -d --no-build maer-sync

Führ ihn nicht mit dem neueren Abbild aus, solange das vorherige laufen soll: Schon
das Öffnen kann das Schema des Speichers heben, und das vorherige weist ihn dann ab.

**Ein älterer Tag baut womöglich nicht mehr, also verlass dich nicht darauf,
ihn neu zu bauen.** Gemessen in der Probe vom 28.11.2026: `v0.3.0` pinnt das Baupaket
auf seine Revision (`musl-dev=1.2.5-r11`), Alpine führt inzwischen nur noch
`r12`, und der Bau bricht ab mit `breaks: world[musl-dev=1.2.5-r11]`. Ab
`v0.4.0` hält der Pin die Version und nicht die Revision (siehe *Was die
beiden Dateien entscheiden* unten). Was vor einem Update zu proben ist, steht
im Abschnitt zum Aktualisieren und zum Rückweg in [Einen laufenden Server betreiben](operation.de.md).

### Einmal nach dem Update: früher gelöschter Text

Ein Speicher von `v0.4.1` oder älter kann noch gelöschten Text enthalten (siehe
[Einen laufenden Server betreiben](operation.de.md#einmal-nach-dem-update-früher-gelöschter-text)).
Das Abbild hat kein `sqlite3`; eine Sicherung an der Stelle des Speichers
räumt ihn weg. Gelaufen am 23.12.2026, nach dem Update:

    ( set -e
      mkdir -p -m 700 ~/maer-sync-backup
      docker compose stop maer-sync
      docker compose run --rm maer-sync backup /var/lib/maer-sync/compact.sqlite
      docker compose cp maer-sync:/var/lib/maer-sync/compact.sqlite ~/maer-sync-backup/compact.sqlite
      : > ~/maer-sync-backup/empty
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-wal
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-shm
      docker compose cp -a ~/maer-sync-backup/compact.sqlite maer-sync:/var/lib/maer-sync/store.sqlite
      docker compose up -d --no-build maer-sync )

    fits: 10 documents, 470 bytes, came back unchanged

Der Block endet, bevor er den Speicher anfasst, wenn die Sicherung nicht `fits`
sagt; der Dienst ist dann gestoppt, und `docker compose up -d --no-build maer-sync` startet
ihn wieder.

**`before-update.sqlite` und `compact.sqlite` bleiben im Volume liegen.** Sie
schaden dort nicht, und die nächste Sicherung mit demselben Namen ersetzt sie.
Aber jede behält, was galt, als sie entstand: Text, der seitdem gelöscht wurde,
steht noch in ihr, am längsten in `before-update.sqlite`. Sobald die Kopie in
`~/maer-sync-backup` liegt, leer die im Volume; der Dienst darf dabei laufen:

    : > ~/maer-sync-backup/empty
    docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/before-update.sqlite
    docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/compact.sqlite

Eine Datei mit 0 Bytes bleibt übrig, weil das Abbild keine Shell hat, um sie zu
löschen. Nimm hier nur die Namen von Sicherungen, nie `store.sqlite`. Die Kopien
in `~/maer-sync-backup` enthalten denselben Text: lösch sie, wenn du den Rückweg
nicht mehr brauchst. Gelaufen am 23.12.2026 mit `before-update.sqlite`.

### Der Katalogindex im Container

Gelaufen in der Probe am 28.11.2026 bei `v0.4.0`; der Bau des
Abrufprogramms und der Start beider dauerten 72 Sekunden, damals mit dem Wert vor
dem Befehl statt in `.env`:

    echo MAER_SYNC_KATALOG=/var/lib/maer-sync-katalog/katalog.db >> .env
    docker compose --profile katalog up -d --build
    docker compose logs --no-log-prefix maer-sync-abruf

    abruf: started, catalog /var/lib/maer-sync-katalog/katalog.db
    lauf quelle=archive-buch art=voll gelesen=0 version=0->0 dauer_ms=604 ausgang=abgewiesen grund=Echo { ... }

Die Zeile ist hier gekürzt. archive.org gibt die Anfrage in anderer Schreibweise
zurück, und `v0.4.0` weist deshalb vier Quellen ab; ab `v0.4.1`
gehen sie durch. Was der Katalog tut und wie du ihn wieder abschaltest: [Der
Katalogindex (optional)](catalog.de.md).

**Aufräumen nach einer Probe, mit dem Namen der Probe im Befehl.** Ohne `-p`
nimmt Compose das Projekt dieses Ordners, `maer-sync`, und `-v` löscht dann
den Speicher und den Schlüssel deines echten Dienstes:

    docker compose -p maer-sync-probe --profile katalog down -v

Das entfernt die Container, beide Volumes und das Netz der Probe. Die Abbilder
`maer-sync:local` und `maer-sync-abruf:local` bleiben; alle Projekte auf dem
Server teilen sich diese Namen, also entfern sie mit `docker image rm` nur, wenn
kein Dienst hier auf ihnen läuft. Gezählt nach der
Probe: kein Container, kein Volume und kein Netz der Probe übrig.

## Mehr zum Container

Die Schritte stehen oben im [Schnellstart mit Docker](#schnellstart-mit-docker). Dieser Abschnitt sagt, was das
Abbild und die Compose-Datei entscheiden, und warum.

**Die Messungen in diesem Abschnitt stammen von einem Debian-Server, vom
24.09.2026**, mit einem Speicher von 78 Dokumenten.

Das Abbild hat zwei Stufen. Die erste baut die Binärdatei in derselben
gepinnten Umgebung wie `werkzeug/bau.sh`; die zweite ist leer (`FROM scratch`)
und bekommt die Binärdatei, das Datenverzeichnis, ein leeres `/tmp` und die
beiden Lizenztexte. Keine Shell, keine C-Bibliothek, kein Paketmanager, und
damit nichts unter der Binärdatei, das zu aktualisieren wäre. Gemessen am
02.01.2027 mit `v0.6.0`: der Dateibaum ist exportiert 5433856 Bytes groß, davon
die Binärdatei 5383456 und die beiden Lizenztexte 37718; Docker führt das
gespeicherte Abbild mit 7927617 Bytes.

Ein Container beantwortet mehrere der Schritte aus [Von Hand einrichten](setup.de.md) auf einmal: Schritt
1 erledigt sich ohnehin, und `restart: unless-stopped` **ersetzt Schritt 8
vollständig**: keine Unitdatei, kein Systembenutzer und keine Rechte, die am
Speicher von Hand zu richten wären. **Schritt 7 ersetzt er nicht.** Der Proxy
davor beendet weiterhin TLS und muss weiterhin das WebSocket-Upgrade
durchreichen, und das bleibt der Teil, der still scheitert.

    docker compose build
    docker compose up -d
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**Wenn `8099` auf deinem Server belegt ist, setz den Port, statt die Datei zu bearbeiten:**

    echo MAER_SYNC_HOST_PORT=18099 >> .env
    docker compose up -d

Nur der veröffentlichte Port wandert; im Container bleibt der Dienst auf
`8099`, und ebenso alles, worauf der Proxy aus Schritt 7 eingestellt ist.

**Ein neues Volume erzeugt seinen Schlüssel beim ersten Start. Ein
wiederhergestellter Speicher nicht.** Gemessen mit einem kopierten Speicher
ohne Schlüsseldatei daneben: der Dienst verweigert den Start, und der Container
startet in einer Schleife neu (`restarting`, Exitcode 3, sieben Neustarts in den ersten zwölf
Sekunden, die Gesundheitsprüfung `unhealthy`), und jeder Versuch schreibt
denselben Satz mit dem Ausweg ins Log. Leg die Schlüsseldatei des alten Servers
in das Volume, und für kein Gerät ändert sich etwas (`-a` gibt die Datei dem
Benutzer des Dienstes, der sie sonst nicht lesen könnte):

    docker compose stop maer-sync
    docker compose cp -a ~/maer-sync-identity.key maer-sync:/var/lib/maer-sync/identity.key
    docker compose up -d

Nur wenn die alte Schlüsseldatei endgültig weg ist, erzeuge eine neue
Identität. Jedes Gerät weist den Dienst dann ab, bis jemand dort den neuen
Schlüssel annimmt, und eine App kann verlieren, was nur auf dem Gerät lag, zum
Beispiel den Hörverlauf:

    docker compose run --rm maer-sync key --new
    docker compose up -d

### Was die beiden Dateien entscheiden, und warum

**Nichts unter der Binärdatei.** Die letzte Stufe ist leer, und die Baustufe
ist per Digest gepinnt und wird nie ausgeliefert.

**Was gepinnt ist und was nicht.** Das Basisabbild der Baustufe, mit seiner
Rust-Toolchain, ist per Digest gepinnt. Das eine Paket, das daneben steht,
`musl-dev`, ist auf seine Version gehalten, `1.2.6`, und nicht auf eine
Revision: Alpine behält von einer Version nur die neueste Revision, also bricht
ein Pin auf eine Revision den Bau, sobald die nächste erscheint. Eine Revision
ist eine Korrektur derselben Version, also können zwei Rechner an zwei Tagen mit
zwei Revisionen bauen, nie mit zwei Versionen. Verlässt `1.2.6` den Index,
bricht der Bau ab, statt eine andere Version zu nehmen. `tests/abbild.rs` hält
beide Dockerfiles auf derselben Version.

**Der Speicher ist ein benanntes Volume, nie ein Pfad im Abbild.** Das ist die
Zeile, die Daten kostet, wenn sie falsch ist: ein Speicher im Abbild ist mit
dem nächsten Bau weg, und nichts davon ist beim Lesen der Datei zu sehen.
Gemessen: die Sicherung im Container sagte `fits: 78 documents, 3508517 bytes,
came back unchanged` nach dem ersten Start, wieder nach `docker compose
restart` und wieder nach einem vollen `down` und `up`, und `/v2/key` antwortete
jedes Mal mit demselben Fingerabdruck. Der Speicher stammte von einem Build der
Version 5 (Schema 2); ein Build der Version 6 hebt einen solchen Speicher beim
Öffnen auf Schema 3.

**Der Benutzer hat eine feste numerische ID, 10001.** Das Volume gehört einer
UID, und diese UID muss Neubauten des Abbilds überstehen, sonst kommt der
Dienst wieder hoch und steht vor seinem eigenen Speicher, ohne das Recht, ihn
zu betreten. `docker top` zeigt beide Prozesse, das Init und den Dienst, als
10001 laufen.

**Innen lauscht der Dienst auf allen Adressen (`MAER_SYNC_BIND=0.0.0.0:8099`),
außen nur auf `127.0.0.1`.** In einem Container erreicht der veröffentlichte
Port den Dienst nur, wenn er über Loopback hinaus lauscht; was von außerhalb
des Servers erreichbar ist, entscheiden die Portzeile und der Proxy aus
Schritt 7, der auch das Zertifikat hält.

**Hinter dem veröffentlichten Port ist die Gegenseite das Gateway des
Containernetzes, nicht `127.0.0.1`,** also ist der Proxy auf dem Server für den
Dienst nicht „der eigene Rechner“. Gemessen am 24.09.2026: ohne das Gateway in
`MAER_SYNC_TRUSTED_PROXIES` sperrten zehn fehlgeschlagene Anmeldungen von
einer Adresse auch eine zweite Adresse aus, weil beide unter dem Gateway
gezählt wurden. Die Compose-Datei legt ihr Netz deshalb auf ein festes
Subnetz (`10.89.12.0/29`, außerhalb der Bereiche, die Docker von sich aus
vergibt) und vertraut ihrem Gateway (`10.89.12.1`); damit gemessen, wurden
die beiden Adressen getrennt gezählt. Kollidiert dieses Subnetz mit einem
Netz auf deinem Server, setz `MAER_SYNC_SUBNET` und `MAER_SYNC_GATEWAY`
zusammen.

**Die Gesundheitsprüfung fragt die Binärdatei selbst.** Das Abbild hat kein
curl und keine Shell, also fragt `/maer-sync health` bei `/v1/health` nach und
endet mit 0 oder 1. Gemessen: bei gestopptem Dienst sagte `docker compose run
--rm maer-sync health` `not healthy: nothing answers on 127.0.0.1:8099:
Connection refused (os error 111)` und endete mit 1; wieder gestartet, sagte
sie `healthy` und endete mit 0.

**Vor dem Dienst steht ein Init (`init: true`).** Ohne eines ist der Dienst
PID 1, und PID 1 hat für ein Signal keine Standardaktion: `SIGTERM` bewirkt
nichts, und jedes `stop` und jedes `restart` wartete Dockers zehn Sekunden ab
und endete in `SIGKILL`, Exitcode 137. Mit Init gemessen: `stop` dauerte 409 ms
und `restart` 502 ms, Exitcode 143. Das Init ist das, das Docker mitliefert
(`docker-init`), kein Paket im Abbild. **Wenn du das Abbild ohne Compose
startest, gib `--init` mit.**

**`mem_limit: 384m` ist absichtlich hoch.** Gemessen mit dem Speicher von 78
Dokumenten: etwa 8 MB in Gebrauch, eine Spitze von 16,9 MB einschließlich einer
Sicherung. Die Grenze bleibt hoch, weil ein einzelner Schreibvorgang so groß
sein darf wie `MAER_SYNC_MAX_BODY_BYTES` (64 MiB) und im Arbeitsspeicher
gehalten wird, bevor er beurteilt wird. Der Dienst hält höchstens 64 MiB an
Bodys von Aufrufern, die er noch nicht kennt, und noch einmal so viel von
angemeldeten Geräten; darüber antwortet er `503` mit `Retry-After`. Die Suite
misst den vollsten Fall gegen diese Zeile. Auch eine Antwort, die noch nicht
gelesen ist, belegt dort ihren Platz: Eine einzelne zählt höchstens für die
Hälfte, alle zusammen lassen ein Achtel für das Schreiben frei, und ein Gerät,
das in 30 Sekunden weniger als 32 KiB liest, verliert seine Verbindung. **Wer
`MAER_SYNC_MAX_BODY_BYTES` anhebt, hebt die Grenze um das Fünffache des
Unterschieds an** (`mem_limit` in `compose.yaml`), und in nginx
`client_max_body_size` mit.

### Die Suite und das Abbild

Das Abbild enthält keine Suite und nichts, womit sich eine ausführen ließe.
Die Suite läuft im Baucontainer ([Schritt 3 in „Von Hand einrichten“](setup.de.md)), gegen dieselben
Quellen und dieselben Pins, und `tests/abbild.rs` hält die Pins in beiden
Dockerfiles und in `bau.sh` gleich, sodass das Abbild nicht still mit einer
anderen Toolchain bauen kann als der, auf der die Suite lief. **Und die
Binärdatei im Abbild ist die Binärdatei, die `bau.sh` baut**, Byte für Byte:
die Baustufe nutzt dieselben Pfade (`CARGO_HOME`, `CARGO_TARGET_DIR`), und am
24.09.2026 kam aus beiden dieselbe Datei mit demselben `sha256`. Ein Server, der per Kopie installiert, und ein Server, der den Container
betreibt, betreiben dasselbe Produkt.

### Warum der Port eine Variable ist und keine zweite Datei

Eine `compose.override.yaml` verlegt den Port nicht: **Compose führt
Listeneinträge zusammen, es ersetzt sie nicht.** Die zweite Datei fügt einen
*zweiten* Port hinzu, der Container versucht, beide zu binden, und scheitert an
dem, der belegt ist, also genau an dem, den du meiden willst. In beiden
Varianten gemessen: mit der zweiten Datei veröffentlicht `compose config` zwei
Ports, mit der Variable einen. `ports: !override` würde ersetzen (Compose 2.24
und neuer), braucht aber trotzdem eine zweite Datei für etwas, das eine Stelle
in der vorhandenen Datei erledigt.

---

Weitere Seiten: [Von Hand einrichten](setup.de.md) · [Im Container betreiben](container.de.md) · [Der Katalogindex (optional)](catalog.de.md) · [Einen laufenden Server betreiben](operation.de.md) · [Konten und Anmeldung](accounts.de.md) · [Wie es gebaut ist](design.de.md) · [Tests und Messungen](testing.de.md)

# Im Container betreiben

Der Schnellstart mit Docker, so wie er gelaufen ist, und was das Abbild und die Compose-Datei entscheiden. Zurück zur [README](../README.de.md).

## Schnellstart mit Docker

**Gelaufen am 27.12.2026 auf einem Debian-Wirt (x86_64, Docker 29.10.2, Compose
5.8.1)**, aus einem frischen Klon von `github.com/maer-lzs/maer-sync` beim Code
von `v0.5.0`, mit eigenem Projektnamen und Port neben einem laufenden Dienst
(`COMPOSE_PROJECT_NAME=maer-sync-probe`, `MAER_SYNC_HOST_PORT=18199`). Die
Ausgabe unter jedem Befehl ist die, die zurückkam; wo der veröffentlichte
Port erscheint, ist es dieser Port. **In dieser Probe nicht gelaufen: die
App (Schritt 6)**, denn die Anmeldung braucht ein Gerät mit ihr. Die Proxys
aus Schritt 4 liefen am selben Tag vor dem Programm, mit selbst
ausgestellten Zertifikaten: Anmeldung, Dokumente von 2,5 MB und der Socket
gingen durch beide.

Du brauchst einen Linux-Wirt mit Docker (mit Compose) und git, und einen
Namen, der auf ihn zeigt, hier `sync.example.com`. Sechs Schritte von nichts
bis zu einem angemeldeten Gerät:

**1. Holen und starten.** Der erste Start baut das Abbild und braucht das
Netz; der Bau dauerte auf dem gemessenen Wirt 76 Sekunden, das Grundabbild
war dort schon da; auf einem langsameren dauert er länger.

    git clone https://github.com/maer-lzs/maer-sync.git
    cd maer-sync
    git checkout v0.5.0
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
von diesem Wirt, und lösch sie hier. (Der Name oben gehörte zum Wegwerf-Dienst der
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

**`client_max_body_size` gehört dazu.** Ohne die Zeile nimmt nginx 1 MiB und
beantwortet ein größeres Dokument selbst mit `413`: diese Art gleicht nicht
mehr ab, und im Log des Dienstes steht nichts. `64m` ist die Grenze des
Dienstes; wer `MAER_SYNC_MAX_BODY_BYTES` anhebt, hebt beide an. Caddy setzt
von sich aus keine Grenze.

**5. Schlüssel und Socket durch den Proxy belegen.** `/v2/key` antwortet
mit der Vertragsversion in einem Header. Ohne Token beantwortet der Dienst
das Upgrade mit `403`: das Upgrade ist durchgekommen. Ein `404` heißt, der
Proxy hat es verworfen, und der Push wird fehlen, während alles andere gut
aussieht. In der Probe gingen beide ohne Proxy an den veröffentlichten Port:

    curl -s -D - -o /dev/null https://sync.example.com/v2/key | grep -i -E '^HTTP|x-maer'

    HTTP/1.1 200 OK
    x-maer-contract: 6

    curl -s -o /dev/null -w '%{http_code}\n' -N \
      -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
      -H 'Sec-WebSocket-Version: 13' \
      -H "Sec-WebSocket-Key: $(head -c16 /dev/urandom | base64)" \
      https://sync.example.com/v1/changes

    403

**6. Die App darauf zeigen lassen.** In Mär: Einstellungen, der Abschnitt
zum Mär-Sync-Dienst. Die Adresse mit ihrem Schema (`https://sync.example.com`),
der Besitzer (`someone`) und das Passwort aus Schritt 3. Die App fragt sofort
nach einem neuen Passwort, mindestens zwölf Zeichen.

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
**Behalte das Abbild, das gerade dient, unter einem eigenen Namen und sichere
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

**Mit dem [Katalog-Index](#der-katalog-index-im-container) ist das Abrufprogramm
ein eigenes Abbild**, und die Zeile oben lässt das alte weiterlaufen. Bau und starte
beide:

    docker compose --profile katalog up -d --build

Die Geräte warten, solange der Dienst steht, und holen danach auf.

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
letzten Schreibvorgänge des neueren Builds, und SQLite spielte sie in den
zurückgelegten Speicher: ohne sie gemessen, weist der ältere Build ab wie zuvor.
Das Abbild hat keine Shell, mit der sich eine Datei löschen ließe, und eine
leere `-wal` sagt dasselbe wie keine. **`-a` gibt die Dateien dem Benutzer des
Dienstes**; ohne es kann der Dienst seinen Speicher nicht schreiben. Im Ordner
`after-update-…` liegt auch der private Schlüssel des Dienstes: halt ihn
privat und lösch ihn, wenn du ihn nicht mehr brauchst.

**Auch die Passwörter und Anmeldungen der Sicherung sind wieder da.** Wurde danach ein
Passwort geändert oder ein Gerät abgemeldet, führ einmal je Konto
`docker compose exec maer-sync /maer-sync reset <owner>` aus; warum, steht in
[Einen laufenden Wirt betreiben](operation.de.md#einen-laufenden-wirt-aktualisieren-und-der-rückweg).

**Kam der Speicher nicht aus `backup`**, sondern aus einer Kopie des Volumes, oder
stammt die Sicherung von einem Build, der `after-restore` nicht kennt, muss der Befehl
einmal laufen, mit einem Build, der ihn kennt (warum, steht in
[Einen laufenden Wirt betreiben](operation.de.md#einen-laufenden-wirt-aktualisieren-und-der-rückweg)).
Das vorherige Abbild kann dafür zu alt sein: Dann sagt es `no such command:
after-restore`, ändert nichts und bedient ohne ihn. Mach weiter wie oben und führ
den Befehl **nach dem nächsten Update** aus, sobald das neue Abbild gebaut ist:

    docker compose stop maer-sync
    docker compose run --rm maer-sync after-restore

    from here on every document gets versions no device has seen; nothing else was changed
    the passwords and sign-ins of the copy count again, also those ended since it was made; to end them: maer-sync reset <owner>
    accounts: someone

    docker compose up -d --no-build maer-sync

Führ ihn nicht mit dem neueren Abbild aus, solange das vorherige bedienen soll: Schon
das Öffnen kann das Schema des Speichers heben, und das vorherige weist ihn dann ab.

**Ein älterer Tag baut womöglich nicht mehr, also verlass dich nicht darauf,
ihn neu zu bauen.** Gemessen in der Probe vom 28.11.2026: `v0.3.0` pinnt das Baupaket
auf seine Revision (`musl-dev=1.2.5-r11`), Alpine führt inzwischen nur noch
`r12`, und der Bau bricht ab mit `breaks: world[musl-dev=1.2.5-r11]`. Ab
`v0.4.0` hält der Pin die Version und nicht die Revision (siehe *Was die
beiden Dateien entscheiden* unten). Was vor einem Update zu proben ist, steht
im Abschnitt zum Aktualisieren und zum Rückweg in [Einen laufenden Wirt betreiben](operation.de.md).

### Einmal nach dem Update: früher gelöschter Text

Ein Speicher von `v0.4.1` oder älter kann noch gelöschten Text enthalten (siehe
[Einen laufenden Wirt betreiben](operation.de.md#einmal-nach-dem-update-früher-gelöschter-text)).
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
sagt; der Dienst steht dann, und `docker compose up -d --no-build maer-sync` startet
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

### Der Katalog-Index im Container

Gelaufen in der Probe am 28.11.2026 bei `v0.4.0`; der Bau des
Abrufprogramms und der Start beider dauerten 72 Sekunden:

    MAER_SYNC_KATALOG=/var/lib/maer-sync-katalog/katalog.db \
      docker compose --profile katalog up -d --build
    docker compose logs --no-log-prefix maer-sync-abruf

    abruf: started, catalog /var/lib/maer-sync-katalog/katalog.db
    lauf quelle=archive-buch art=voll gelesen=0 version=0->0 dauer_ms=604 ausgang=abgewiesen grund=Echo { ... }

Die Zeile ist hier gekürzt. Ihre Abweisung ist ein Fehler von `v0.4.0`:
archive.org gibt seine Anfrage in anderer Schreibweise zurück, und `v0.4.0`
wies deshalb vier Quellen ab. Die Korrektur kam mit `v0.4.1`; auf dem Wirt, der diesen Dienst
trägt (unter systemd, nicht im Container), liefen danach am 28.11.2026 alle
vier Quellen ohne Abweisung. Was der Katalog tut und wie du ihn wieder
abschaltest: [Der Katalog-Index (optional)](catalog.de.md).

**Aufräumen nach einer Probe, mit dem Namen der Probe im Befehl.** Ohne `-p`
nimmt Compose das Projekt dieses Ordners, `maer-sync`, und `-v` löscht dann
den Speicher und den Schlüssel deines echten Dienstes:

    docker compose -p maer-sync-probe --profile katalog down -v

Das entfernt die Container, beide Volumes und das Netz der Probe. Die Abbilder
`maer-sync:local` und `maer-sync-abruf:local` bleiben; jedes Projekt auf dem
Wirt teilt sich diese Namen, also entfern sie mit `docker image rm` nur, wenn
kein Dienst hier auf ihnen läuft. Gezählt nach der
Probe: kein Container, kein Volume und kein Netz der Probe übrig, und kein
Abbild davon.

## Mehr zum Container

Die Schritte stehen oben im [Schnellstart mit Docker](#schnellstart-mit-docker). Dieser Abschnitt sagt, was das
Abbild und die Compose-Datei entscheiden, und warum.

**Alles in diesem Abschnitt wurde am 24.09.2026 auf einem Debian-Wirt gebaut
und betrieben**, gegen eine Kopie eines laufenden Speichers mit 78
Dokumenten, nicht aus der Dokumentation geschrieben. Wo etwas von einem
sauberen Wirt abweichen musste, steht dabei, was und warum.

Das Abbild hat zwei Stufen. Die erste baut die Binärdatei in derselben
gepinnten Umgebung wie `werkzeug/bau.sh`; die zweite ist leer (`FROM scratch`)
und bekommt die Binärdatei, das Datenverzeichnis, ein leeres `/tmp` und die
beiden Lizenztexte. Keine Shell, keine C-Bibliothek, kein Paketmanager, und
damit nichts unter der Binärdatei, das zu aktualisieren wäre. Gemessen am
24.09.2026: der Dateibaum im Abbild ist exportiert 4867584 Bytes groß, davon
die Binärdatei 4818584 und die beiden Lizenztexte 37718; Docker führt das
gespeicherte Abbild mit 7162711 Bytes.

Ein Container beantwortet mehrere der Schritte aus [Von Hand einrichten](setup.de.md) auf einmal: Schritt 1
war schon keine Frage, und `restart: unless-stopped` **ersetzt Schritt 8
vollständig**: keine Unit-Datei, kein Systembenutzer und keine Rechte, die am
Speicher von Hand zu richten wären. **Schritt 7 ersetzt er nicht.** Der Proxy
davor beendet weiterhin TLS und muss weiterhin das WebSocket-Upgrade
durchreichen, und das bleibt der Teil, der still scheitert.

    docker compose build
    docker compose up -d
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**Wenn `8099` auf deinem Wirt belegt ist, setz den Port, statt die Datei zu bearbeiten:**

    MAER_SYNC_HOST_PORT=18099 docker compose up -d

Nur der veröffentlichte Port wandert; im Container bleibt der Dienst auf
`8099`, und ebenso alles, worauf der Proxy aus Schritt 7 eingestellt ist.

**Ein neues Volume erzeugt seinen Schlüssel beim ersten Start. Ein
wiederhergestellter Speicher nicht.** Gemessen mit einer Kopie eines
laufenden Speichers ohne Schlüsseldatei daneben: der Container verweigert und
startet in einer Schleife neu (`restarting`, Exit-Code 3, sieben Neustarts in
den ersten zwölf Sekunden, die Gesundheitsprüfung `unhealthy`), und jeder
Versuch schreibt denselben Satz mit dem Ausweg ins Log. Leg die
Schlüsseldatei des alten Wirts in das Volume, und für kein Gerät ändert sich
etwas (`-a` gibt die Datei dem Benutzer des Dienstes, der sie sonst nicht
lesen könnte):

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

**Nichts unter der Binärdatei.** Das frühere Python-Abbild musste ein
Basis-Abbild bis auf den Patch pinnen, weil das Basis-Abbild die Laufzeit
war. Hier gibt es keine: die letzte Stufe ist leer, und die Baustufe ist per
Digest gepinnt und wird nie ausgeliefert.

**Was gepinnt ist und was nicht.** Das Basis-Abbild der Baustufe, mit seiner
Rust-Toolchain, ist per Digest gepinnt. Das eine Paket, das daneben steht,
`musl-dev`, ist auf seine Version gehalten, `1.2.6`, und nicht auf eine
Revision: Alpine behält von einer Version nur die neueste Revision, und ein
Pin auf eine Revision (`1.2.5-r11`) brach am 08.11.2026 jeden Bau, als der
Index zu `1.2.5-r12` weitergezogen war. Eine Revision ist eine Korrektur
derselben Version, also können zwei Wirte an zwei Tagen mit zwei Revisionen
bauen, nie mit zwei Versionen. Verlässt `1.2.6` den Index, bricht der Bau ab,
statt eine andere Version zu nehmen. `tests/abbild.rs` hält beide Dockerfiles
auf derselben Version.

**Der Speicher ist ein benanntes Volume, nie ein Pfad im Abbild.** Das ist
die Zeile, die Daten kostet, wenn sie falsch ist: ein Speicher im Abbild ist
mit dem nächsten Bau weg, und nichts davon ist beim Lesen der Datei zu sehen.
Belegt an der Kopie eines laufenden Speichers statt behauptet: die Sicherung
im Container sagte `fits: 78 documents, 3508517 bytes, came back
unchanged` nach dem ersten Start, wieder nach `docker compose restart` und
wieder nach einem vollen `down` und `up`, und `/v2/key` antwortete jedes Mal
mit demselben Fingerabdruck. Die Kopie war von einem Build der Version 5
geschrieben (Schema 2); der Build der Version 6 öffnete sie, hob sie
unterwegs auf Schema 3 (so sagt es sein Code; die Zahl in der Kopie wurde
nicht gelesen) und lieferte sie aus. Das sind die Zahlen, die die nächtliche
Sicherung des Wirts selbst für genau diese Datei geschrieben hatte.

**Der Benutzer hat eine feste numerische ID, 10001.** Das Volume gehört einer
UID, und diese UID muss Neubauten des Abbilds überstehen, sonst kommt der
Dienst wieder hoch und steht vor seinem eigenen Speicher, ohne das Recht, ihn
zu betreten. `docker top` zeigt beide Prozesse, das Init und den Dienst, als
10001 laufen.

**Innen lauscht der Dienst auf allen Adressen (`MAER_SYNC_BIND=0.0.0.0:8099`),
außen nur auf `127.0.0.1`.** In einem Container erreicht der veröffentlichte
Port den Dienst nur, wenn er über Loopback hinaus lauscht; was von außerhalb
des Wirts erreichbar ist, entscheiden die Port-Zeile und der Proxy aus
Schritt 7, der auch das Zertifikat hält.

**Hinter dem veröffentlichten Port ist die Gegenseite das Gateway des
Container-Netzes, nicht `127.0.0.1`,** also ist der Proxy auf dem Wirt für den
Dienst nicht „sein eigener Wirt“. Gemessen am 24.09.2026: ohne das Gateway in
`MAER_SYNC_TRUSTED_PROXIES` sperrten zehn fehlgeschlagene Anmeldungen von
einer Adresse auch eine zweite Adresse aus, weil beide unter dem Gateway
gezählt wurden. Die Compose-Datei legt ihr Netz deshalb auf ein festes
Subnetz (`10.89.12.0/29`, außerhalb der Bereiche, die Docker von sich aus
vergibt) und vertraut ihrem Gateway (`10.89.12.1`); damit gemessen, wurden
die beiden Adressen getrennt gezählt. Kollidiert dieses Subnetz mit einem
Netz auf deinem Wirt, setz `MAER_SYNC_SUBNET` und `MAER_SYNC_GATEWAY`
zusammen.

**Die Gesundheitsprüfung fragt die Binärdatei selbst.** Das Abbild hat kein
curl und keine Shell, also fragt `/maer-sync health` bei `/v1/health` nach und
endet mit 0 oder 1. Ihre rote Probe ist gelaufen: bei gestopptem Dienst sagte `docker compose run --rm
maer-sync health` `not healthy: nothing answers on 127.0.0.1:8099:
Connection refused (os error 111)` und endete mit 1; wieder gestartet, sagte
sie `healthy` und endete mit 0.

**Vor dem Dienst steht ein Init (`init: true`).** Ohne eines ist der Dienst
PID 1, und PID 1 hat für ein Signal keine Standardaktion: `SIGTERM` bewirkt
nichts, und jedes `stop` und jedes `restart` wartete Dockers zehn Sekunden ab
und endete in `SIGKILL`, Exit-Code 137. Damit gemessen: `stop` dauerte 409 ms
und `restart` 502 ms, Exit-Code 143. Das Init ist das, das Docker mitliefert
(`docker-init`), kein Paket im Abbild. **Wenn du das Abbild ohne Compose
startest, gib `--init` mit.**

**`mem_limit: 384m` ist absichtlich hoch.** Gemessen an der Kopie mit 78
Dokumenten: etwa 8 MB in Gebrauch, eine Spitze von 16,9 MB einschließlich
einer Sicherung. Die Grenze bleibt hoch, weil ein einzelner Schreibvorgang so
groß sein darf wie `MAER_SYNC_MAX_BODY_BYTES` (64 MiB) und im Arbeitsspeicher
gehalten wird, bevor er beurteilt wird. Der Dienst hält höchstens 64 MiB an
Körpern von Rufern, die er noch nicht kennt, und noch einmal so viel von
angemeldeten Geräten; darüber antwortet er `503` mit `Retry-After`. Die Suite
misst den vollsten Fall gegen diese Zeile. Auch eine Antwort, die noch nicht
gelesen ist, belegt dort ihren Platz: Eine einzelne zählt höchstens für die
Hälfte, alle zusammen lassen ein Achtel für das Schreiben frei, und ein Gerät,
das in 30 Sekunden weniger als 32 KiB liest, verliert seine Verbindung. **Wer `MAER_SYNC_MAX_BODY_BYTES`
anhebt, hebt die Grenze um das Fünffache des Unterschieds an** (`mem_limit` in
`compose.yaml`), und in nginx `client_max_body_size` mit.

### Die Suite und das Abbild

Das Abbild enthält keine Suite und nichts, womit sich eine ausführen ließe.
Die Suite läuft im Bau-Container ([Schritt 3 in „Von Hand einrichten“](setup.de.md)), gegen dieselben
Quellen und dieselben Pins, und `tests/abbild.rs` hält die Pins in beiden
Dockerfiles und in `bau.sh` gleich, sodass das Abbild nicht still mit einer
anderen Toolchain bauen kann als der, auf der die Suite lief. **Und die
Binärdatei im Abbild ist die Binärdatei, die `bau.sh` baut**, Byte für Byte:
die Baustufe nutzt dieselben Pfade (`CARGO_HOME`, `CARGO_TARGET_DIR`), und am
24.09.2026 kamen beide als dieselben 4818584 Bytes mit demselben `sha256`
heraus. Ein Wirt, der per Kopie installiert, und ein Wirt, der den Container
betreibt, betreiben dasselbe Produkt.

### Warum der Port eine Variable ist und keine Override-Datei

Der erste Versuch, den Port zu verlegen, am 16.09.2026, nutzte eine
`compose.override.yaml`, und der Container startete nicht: **Compose führt
Listeneinträge zusammen, es ersetzt sie nicht**: die Override-Datei fügt einen
*zweiten* Port hinzu, der Container versucht, beide zu binden, und scheitert
an dem, der belegt war. Das ist genau der Port, den du meiden wolltest. In
beiden Varianten gemessen: mit der Override-Datei veröffentlicht
`compose config` zwei Ports, mit der Variable einen. `ports:
!override` würde ersetzen (Compose 2.24 und neuer), braucht aber trotzdem
eine zweite Datei für etwas, das eine Stelle in dieser einen erledigt.

---

Weitere Seiten: [Von Hand einrichten](setup.de.md) · [Im Container betreiben](container.de.md) · [Der Katalog-Index (optional)](catalog.de.md) · [Einen laufenden Wirt betreiben](operation.de.md) · [Konten und Anmeldung](accounts.de.md) · [Wie es gebaut ist](design.de.md) · [Tests und Messungen](testing.de.md)

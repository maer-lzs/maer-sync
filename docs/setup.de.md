# Von Hand einrichten

Der Weg ohne Docker, Schritt für Schritt, und die Umgebung, die der Dienst liest. Zurück zur [README](../README.de.md).

## Einrichten

Wo ein Schritt eine Ausgabe zeigt, lief er am 24.09.2026 auf einem Debian-Server
gegen einen Wegwerfspeicher, und genau diese Ausgabe kam zurück. Wo ein Schritt nicht so lief, wie er dasteht, sagt er das an Ort
und Stelle.

### 1. Was es braucht

**Nichts auf dem Server.** Das Binary ist statisch gegen musl gelinkt und bringt
seine eigene Laufzeit mit: kein Interpreter, keine virtuelle Umgebung, keine
Systembibliothek. Was du brauchst, ist eine Maschine, die es bauen kann, und
diese Maschine braucht Docker: der Build läuft in einem gepinnten Image,
damit die Toolchain nicht wegdriften kann. `werkzeug/README.md` erklärt,
warum, und was das Pinnen abdeckt. Bau nicht mit einem lokal installierten
cargo, außer du bist bereit zu erklären, worin sich deine Toolchain
unterscheidet.

Der bauende Rechner und das Ziel müssen zusammenpassen: das Werkzeug weigert sich, quer zu
kompilieren, also baut ein Rechner mit x86_64 das Ziel für x86_64 und einer mit aarch64
sein eigenes.

**Was in diesem Repository Python ist, ist nicht der Dienst.** Die Zäune in
`tests/test_*.py` prüfen das Repository selbst: Lizenzköpfe, was `git`
verfolgt, die Tore, beide Sprachen dieser Seiten. Sie fragen `git`, und das
lebt auf dem Rechner und nicht im Bauabbild, also laufen sie auf dem Rechner, in
Python nur mit der Standardbibliothek. Du brauchst `python3` und `git`, um sie
auszuführen, nie, um den Dienst zu betreiben.

### 2. Holen und das Produkt bauen

    git clone https://github.com/maer-lzs/maer-sync.git
    cd maer-sync
    werkzeug/bau.sh build --release

Liegt das gepinnte Bauabbild noch nicht auf dieser Maschine, hält das
Werkzeug an und nennt das `docker pull`, das es holt; führ diese Zeile aus und
wiederhol den Bau.

**Der erste Build braucht das Netz**: er holt die Crates, die `Cargo.lock`
festlegt, nach `ziel/cargo-home` im Projekt und nicht in dein Home.
Danach hält `--offline` jeden späteren Build genau an das, was geholt wurde:

    werkzeug/bau.sh build --release --offline

Das Ergebnis landet in
`ziel/abbau/<target>-unknown-linux-musl/release/maer-sync`, zum Beispiel
`ziel/abbau/x86_64-unknown-linux-musl/release/maer-sync`, etwa 5,3 MB.

Prüf, was du gebaut hast, denn ein Binary sagt nichts über sich selbst (siehe
[Einen laufenden Server betreiben, Abschnitt „Wissen, welcher Build
läuft“](operation.de.md#wissen-welcher-build-läuft)):

    ls -l ziel/abbau/*/release/maer-sync
    sha256sum ziel/abbau/*/release/maer-sync

### 3. Die Tests laufen lassen, bevor du es irgendwohin trägst

    werkzeug/vor-dem-commit.sh

Das führt `git add -A` aus und dann das ganze Tor, `werkzeug/tor.sh`: die
Rust-Suiten des Dienstes und des Abrufprogramms, die Zäune des Repositorys, die
Zeugen der Haken und die des Tors auf dem Server. Ein Push und der CI-Lauf
nehmen dasselbe Tor. `git add -A` kommt mit Absicht zuerst: der Lizenzzaun fragt git, was verfolgt wird, also käme eine unverfolgte Datei ungesehen durch.
Der erste Lauf braucht das Netz, für die Crates des Abrufprogramms.

Ein grüner Lauf endet mit `clear to commit`. Ein roter endet mit `HOLD` und
nennt die Datei, in der der ganze Lauf steht. Die Rust-Suiten allein, der
Dienst und das Abrufprogramm:

    werkzeug/bau.sh test --offline
    werkzeug/bau.sh test --offline --manifest-path abruf/Cargo.toml

**Übersprungen ist nicht bestanden, und der Lauf zählt beides getrennt.** Was er
als `ignored` zählt, sind Messungen von Hand, die ein einfacher Lauf mit Absicht
auslässt. Sie stehen in den Tests als `#[ignore]` und laufen, wenn man sie
verlangt:

    werkzeug/bau.sh test --offline -- --ignored --nocapture

### 4. Auf den Server bringen

Das Binary braucht einen Ort, eine Datenbank und einen Schlüssel. Sonst nichts.

    sudo install -o <serviceuser> -g <serviceuser> -m 755 maer-sync /srv/maer-sync/maer-sync

Der Dienstbenutzer braucht Schreibzugriff auf das Verzeichnis mit der
Datenbank und dem Schlüssel, und nichts darüber hinaus. **Hier nicht so
gelaufen, wie es dasteht**: Pfad und Benutzer sind Beispiele.

### 5. Der Schlüssel: der erste Start macht ihn, und danach ist er Pflicht

**Bei einem neuen Speicher macht der erste Start den Schlüssel selbst** und
sagt das:

    a static key was made: M2KZ-6KRX-4CTH-KR3K-65ZK-J3EM (every device that connects will pin it)
    this service now answers as M2KZ-6KRX-4CTH-KR3K-65ZK-J3EM
    serving on 127.0.0.1:18231

**Ab dann merkt sich der Speicher ihn**, den Fingerabdruck und nie die private
Hälfte, und eine Schlüsseldatei, die fehlt oder anders ist, hält den Dienst
an. Er beendet sich mit Code **3** und bindet keinen Port, statt sich eine neue
Identität zuzulegen, die jedes Gerät ablehnen würde. Genau das passiert bei
einer Wiederherstellung auf einer neuen Maschine; siehe
[Einen laufenden Server betreiben, Abschnitt „Die Identität dieses Dienstes“](operation.de.md).

Um den Schlüssel vor dem ersten Start zu machen oder ihn bewusst zu ersetzen:

    sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      MAER_SYNC_KEY=/srv/maer-sync/data/identity.key \
      /srv/maer-sync/maer-sync key --new

Er gibt den Fingerabdruck aus. **Kopier diese Schlüsseldatei jetzt an einen
sicheren Ort.** Clients halten den Fingerabdruck beim ersten Kontakt fest, also
heißt ein verlorener Schlüssel, dass jedes Gerät dem Dienst wieder von vorn
vertrauen muss, und eine App kann verlieren, was nur auf dem Gerät lag, zum
Beispiel den Hörverlauf. Einen Schlüssel zu ersetzen, den Geräte schon kennen,
kostet dasselbe: gibt es die alte Schlüsseldatei noch, leg sie zurück.

### 6. Ein Konto anlegen

    printf '%s' "$SECRET" | sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      /srv/maer-sync/maer-sync account someone

    account someone laid down

**Das Passwort kommt über stdin und nie über die Befehlszeile**, weil ein
Argument für jeden anderen Prozess auf der Maschine sichtbar ist und
im Verlauf der Shell landet. Der Dienst speichert einen scrypt-Hash, nie das
Passwort.

**Dieses Passwort kennt der Betreiber, also taugt es nur dazu, ein neues zu setzen.**
Das Konto beginnt in der Form `secret`; das erste Gerät, das sich anmeldet,
liest das und setzt im selben Schritt ein neues Passwort, und ab dann meldet
nur noch das neue an, als Nachweis, den der Dienst nicht in ein Passwort
zurückverwandeln kann. Ein Passwort, das der Dienst oder der Betreiber einmal
kannte, wird nie zum Schlüssel der Zugangsdaten für Feeds.

**Ein Konto, das schon da ist, wird abgelehnt**, und der Befehl endet mit 1:

    refused: an account named '<owner>' is already here

Ein bestehendes Konto wird nicht stillschweigend überschrieben.

Prüf es:

    $ maer-sync devices someone
    account someone: form=secret set-by-operator=no moved-at=not yet
    no device has signed in since version 6

**Eine Anmeldung lässt sich nicht mit curl ausprobieren, und genau darum geht
es.** Die drei Anmeldewege antworten nur innerhalb einer verschlüsselten
Sitzung, egal, was `MAER_SYNC_PLAIN_WAYS` sagt:

    $ curl -s -X POST http://127.0.0.1:18231/v1/token \
        -H 'Content-Type: application/json' -d '{"owner":"someone","secret":"x","device":"d"}'
    {"reason":"the sign-in paths speak only inside a session"}

mit Status `426`. Gelaufen am 24.09.2026 auf dem freien Port `18231`. Die
ganze Anmeldung, vom Handshake über den Wechsel bis zur Versuchsgrenze, fährt
`werkzeug/geheimnisprobe.py` auf einem laufenden Build durch, gegen einen
Wegwerfspeicher.

### 7. Einen Proxy davorsetzen und den Socket beweisen

**Das ist der Schritt, der leise schiefgeht.** Ein Proxy, der REST weiterreicht,
aber das WebSocket-Upgrade fallen lässt, hinterlässt einen Dienst, der völlig
gesund aussieht: die Anmeldung geht, Dokumente reisen, und nur der Push fehlt,
also kommt eine Änderung dreißig Sekunden zu spät statt sofort. Ein Fehler wird
nirgends protokolliert.

**Das nginx-Beispiel lief mit nginx 1.29.8 vor dem Dienst, mit einem anderen
Port und einem selbst ausgestellten Zertifikat:** Anmeldung, ein Dokument von
60 MB und ein Änderungssocket, der 125 Sekunden still war, gingen durch.

**Mit den drei Zeilen für das Upgrade** antwortet der Handshake mit Token `101` und
ohne `403` mit leerem Body. Ohne sie antwortet REST weiter `200`, und das
Upgrade liefert mit Token **`404`** und ohne `401`: kein Hänger und kein 502,
und genau deshalb sieht nichts kaputt aus. Ohne `proxy_read_timeout` schließt
nginx einen Socket, auf dem 60 Sekunden nichts gesagt wurde.

Das Beispiel nennt jede Zeile, die der Dienst braucht; ob es auf deinem Server
wirkt, zeigt der Beweis danach.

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
beantwortet ein größeres Dokument selbst mit `413`: diese Art von Dokument wird
nicht mehr abgeglichen, und im Log des Dienstes steht nichts. `64m` ist die Grenze des
Dienstes; wer `MAER_SYNC_MAX_BODY_BYTES` anhebt, hebt beide an. Caddy setzt
von sich aus keine Grenze.

**`X-Real-IP` ist keine Verzierung, und es steht in beiden Blöcken.** Raten hat eine Grenze: zehn
fehlgeschlagene Anmeldungen für einen Besitzernamen von einer Adresse
innerhalb von fünfzehn Minuten, und die nächste antwortet `429`. Der Dienst
nimmt die Adresse aus `X-Real-IP` **nur, wenn die Verbindung von einem Proxy
kommt, dem er vertraut**: von Haus aus der eigene Rechner (`127.0.0.1` und
`::1`), denn dort sitzt der Proxy. Von überall sonst nimmt er die Gegenstelle
und übergeht den Header, also kann sich niemand die Adresse aussuchen, unter
der er gezählt wird. Ohne die Zeile ist jedes Gerät hinter dem Proxy eine
einzige Adresse, und eine Person, die einen Namen rät, sperrt alle aus, die
sich unter ihm anmelden. Auch die Grenze von 64 Verbindungen je
Adresse gälte dann für alle zusammen. Schickt ein Proxy die Kopfzeile, ohne
dass ihm vertraut wird, sagt der Dienst es einmal in seinem Protokoll.

**Ein Proxy anderswo muss genannt werden.** `MAER_SYNC_TRUSTED_PROXIES` ist
eine kommagetrennte Liste von Adressen, je eine Maschine und keine Bereiche.
Der Dienst gibt beim Start die Liste aus, der er vertraut
(`trusting X-Real-IP from: …`), und ein Eintrag, den er nicht lesen kann, hält den Start mit
Exitcode 6 an und nennt den Eintrag, weil eine Liste, die still kürzer wurde,
wieder jedes Gerät als eines zählen würde. Der Container setzt das für dich;
siehe [Im Container betreiben](container.de.md).

**Der Beweis, und lass ihn gegen den PROXY laufen, nicht gegen 127.0.0.1:**

    $ curl -s -o /dev/null -w '%{http_code}\n' -N \
        -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
        -H 'Sec-WebSocket-Version: 13' \
        -H "Sec-WebSocket-Key: $(head -c16 /dev/urandom | base64)" \
        -H "Authorization: Bearer $TOKEN" \
        https://sync.example.com/v1/changes
    101

**101 heißt, das Upgrade ist durchgekommen.** Ein `403` hier heißt „nicht
berechtigt“ und nicht „falsches Netz“; siehe den Vertrag, der diesen
Unterschied ausbuchstabiert, weil man ihn leicht falsch herum liest.

**Lass den Proxy mit seinem Zertifikat davor (TLS).** Über unverschlüsseltes http ist ein Gerät versiegelt, das in
einer Sitzung spricht. Ein Gerät, das keine Sitzung kennt, schickt sein Token und
seine Dokumente aber im Klartext, und den ersten Kontakt kann jemand anderes beantworten. Was
geschützt ist und was nicht, steht in [Betrieb](operation.de.md).

### 8. Es von selbst starten lassen

**Oder überspring diesen Schritt ganz und nimm den Container** (siehe [Im Container betreiben](container.de.md)): `restart: unless-stopped` ist dieser Schritt, und er braucht
keine Unitdatei, keinen Systembenutzer und keine von Hand gerichteten Rechte.

**Der Speicher und sein Verzeichnis müssen dem Dienstbenutzer gehören**, sonst
kommt der Dienst hoch und kann nicht schreiben, oder er kommt gar nicht hoch.
**Hier nicht so gelaufen, wie es dasteht**: Pfade und Benutzer sind Beispiele.

    [Unit]
    Description=Maer sync service
    After=network-online.target
    Wants=network-online.target

    [Service]
    Type=simple
    User=<serviceuser>
    Group=<serviceuser>
    WorkingDirectory=/srv/maer-sync
    Environment=MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite
    Environment=MAER_SYNC_KEY=/srv/maer-sync/data/identity.key
    Environment=MAER_SYNC_BIND=127.0.0.1:8099
    ExecStart=/srv/maer-sync/maer-sync serve
    Restart=on-failure
    RestartSec=5
    NoNewPrivileges=true
    PrivateTmp=true
    ProtectSystem=strict
    ReadWritePaths=/srv/maer-sync/data
    ProtectHome=true

    [Install]
    WantedBy=multi-user.target

**`MAER_SYNC_BIND` ist eine Adresse, IP und Port zusammen.** Eine Variable
für den Port allein liest der Dienst nicht. Siehe [Umgebung](#umgebung) unten.

### 9. Sichern, und die Sicherung sich selbst beweisen lassen

    sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      /srv/maer-sync/maer-sync backup /backups/store-$(date +%F).sqlite

    fits: 1 documents, 7 bytes, came back unchanged

Der Befehl schreibt mit SQLite (`VACUUM INTO`) eine Kopie des laufenden Speichers, öffnet
sie so, wie es eine Wiederherstellung täte, vergleicht jedes Dokument nach
Größe und endet nur dann mit 0, wenn die Kopie passt. Plan ihn ein und lass dich
nach dem Exitcode alarmieren: **eine Sicherung, die nie geöffnet wurde, ist
eine Datei, keine Sicherung.** Die Kopie bekommt den angegebenen Namen erst,
wenn sie diese Prüfung bestanden hat; eine Sicherung, die dort schon liegt, bleibt also,
wenn die neue scheitert. Ersetzt wird nur eine Datenbank oder eine leere Datei,
sonst nichts: Nennst du die Schlüsseldatei, endet der Befehl mit 1, und der
Schlüssel bleibt. Dasselbe gilt für eine alte Sicherung, die an ihrem Anfang
beschädigt ist; leg sie vorher beiseite. Ein Pfad ohne Speicher endet mit
Exitcode 2, und dort entsteht nichts.

**Die Sicherung eines Speichers, in dem nichts liegt, besteht nicht.** Sie sagt

    not_measured: not measured, the backup held no documents

und endet mit 1, weil eine Probe, die nichts verglichen hat, nichts bewiesen
hat.

**Eine Sicherung trägt die Rechte des Speichers.** Ein Speicher mit `600` ergibt
Sicherungen mit `600`, und sie gehören dem Benutzer, der den Befehl ausgeführt
hat: ein Job eines anderen Benutzers, der sie abholt, kann sie dann nicht
mehr lesen. Lass ihn als Dienstbenutzer laufen, oder gib dem Speicher eine
Gruppe, die lesen darf.

**Der Befehl kopiert den Speicher und NICHT die Schlüsseldatei des Dienstes**, mit
Absicht: ein privater Schlüssel in einer Sicherung ließe jeden, der eine alte
Kopie hat, als dieser Dienst antworten. Zur Sicherung gehören also zwei
Dinge: die Datenbank und die Schlüsseldatei. Kopier `identity.key` getrennt und
bewahr sie dort auf, wo keine Datenbanksicherung hingeht. Siehe
[Einen laufenden Server betreiben, Abschnitt „Die Identität dieses Dienstes“](operation.de.md).

**Der Build, der sichert, darf neuer sein als der, der gerade läuft.** `backup`,
`key`, `devices` und `forget-versions` ohne `--yes` lesen den Speicher nur: sein Schema bleibt, wie es ist, und
die Kopie behält es, also kann der ältere Build Speicher und Kopie öffnen. **Bis `v0.4.1`
gilt das nicht:** diese Builds heben ein älteres Schema beim Öffnen an, auch für
eine Sicherung. Nimm bei ihnen das Binary, das gerade läuft. Die übrigen Befehle
(`account`, `account-remove`, `reset`, `forget-versions --yes`, `after-restore`, `key --new`,
`key --adopt`) heben es in jeder Version an, sie gehören also zu dem Binary, das gerade läuft.

### 10. Beweisen, dass das Richtige läuft

Nicht, dass irgendetwas antwortet, sondern dass es deines ist:

    $ maer-sync health
    healthy: 127.0.0.1:18231

    $ curl -s -D - http://127.0.0.1:18231/v2/key
    HTTP/1.1 200 OK
    x-maer-contract: 6
    …
    {"fingerprint":"…","key":"…"}

(`18231` war der freie Port der Läufe, aus denen diese Zeilen stammen.)

`health` fragt `/v1/health` an der Adresse in `MAER_SYNC_BIND` (eine Adresse
wie `0.0.0.0` wird über Loopback gefragt) und endet mit 0, wenn die Antwort
`200` mit `{"ok":true}` ist, sonst mit 1:

    not healthy: nothing answers on 127.0.0.1:18231: Connection refused (os error 111)

Es beweist, dass ein Dienst läuft und ordentlich antwortet, nicht welcher.
`/v2/key` antwortet mit dem Fingerabdruck und nennt die Version des Vertrags,
die der Dienst spricht. Erst der Vergleich mit dem Fingerabdruck, den du dir in
Schritt 5 notiert hast, beweist, dass der Dienst der ist, den du angelegt hast,
und kein Fremder auf einem Port, den du für frei gehalten hast.

Den Rest sagt dir das Log. Der Dienst schreibt eine Zeile pro Anfrage, mit dem
inneren Pfad, dem Status und der Dauer:

    2026-09-23T22:23:28.219Z INFO maer.sync access from=127.0.0.1:39738 session=- inner=false method=GET path=/v1/health scope=- status=200 ms=0

Ein Dienst, der unter Last gar nichts protokolliert, ist nicht untätig, er ist
ein Build aus der Zeit vor `v0.2.0`.

### 11. Die App mit dem Dienst verbinden

In Mär: Einstellungen, der Abschnitt Mär-Sync-Dienst. Drei Felder: die Adresse
mit ihrem Schema (`https://sync.example.com`), der Besitzer und das Passwort
aus Schritt 6. Das erste Gerät fragt sofort nach einem neuen Passwort (Schritt
6 sagt, warum); die Regel dafür, mindestens zwölf Zeichen, lebt in der App,
weil der Dienst nie ein Passwort zu sehen bekommt, das er beurteilen könnte.
Die Anmeldung tauscht einen Nachweis gegen ein Token, das das Gerät in seinem
Schlüsselbund behält.

Der Schalter darüber entscheidet, ob überhaupt etwas reist. Ist der Abgleich
eingerichtet, aber abgeschaltet, bewegt sich nichts, und die Seite sagt das.

## Umgebung

Jede Variable, die der Dienst liest, mit ihrer Vorgabe.

| Variable | Vorgabe |
|---|---|
| `MAER_SYNC_DB` | `maer-sync.sqlite` |
| `MAER_SYNC_KEY` | `identity.key` neben dem Speicher |
| **`MAER_SYNC_BIND`** | **`127.0.0.1:8081`** |
| `MAER_SYNC_PLAIN_WAYS` | an |
| `MAER_SYNC_MAX_BODY_BYTES` | 67108864 (64 MiB) |
| `MAER_SYNC_TRUSTED_PROXIES` | `127.0.0.1,::1`: wessen `X-Real-IP` geglaubt wird, siehe Schritt 7 |
| `MAER_SYNC_KATALOG` | leer: kein Katalog, siehe „Der Katalogindex (optional)“ |

**`MAER_SYNC_BIND` ist die Falle.** `MAER_SYNC_HOST` und `MAER_SYNC_PORT` liest
der Dienst nicht. Eine Unit- oder Compose-Datei, die sie stattdessen setzt,
bekommt keinen Fehler: der Dienst fällt auf seine Vorgabe `127.0.0.1:8081`
zurück, startet sauber, protokolliert nichts Ungewöhnliches und antwortet auf
einem Port, den niemand fragt. Die Zeile `serving on` beim Start nennt die
Adresse, die er wirklich bekam. Es gibt keinen Fehler zu finden, weil aus Sicht
des Dienstes nichts schiefging.

`MAER_SYNC_PLAIN_WAYS` liest `off`, `0`, `no` und `false` als aus, ohne
Rücksicht auf Groß- und Kleinschreibung und ohne die Leerzeichen um den Wert.
Jedes andere Wort lässt die unverschlüsselten Wege an, und der Dienst sagt das beim
Start mit dem Namen der Variable. Ob es gewirkt hat, zeigt das Verhalten: mit
abgeschalteten unverschlüsselten Wegen antwortet `/v1/doc/...` mit **426** statt 401,
und das sogar mit einem gültigen Token, weil die Sperre vor der Tokenprüfung
sitzt.

---

Weitere Seiten: [Von Hand einrichten](setup.de.md) · [Im Container betreiben](container.de.md) · [Der Katalogindex (optional)](catalog.de.md) · [Einen laufenden Server betreiben](operation.de.md) · [Konten und Anmeldung](accounts.de.md) · [Wie es gebaut ist](design.de.md) · [Tests und Messungen](testing.de.md)

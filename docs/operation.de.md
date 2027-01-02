# Einen laufenden Server betreiben

Updates und der Rückweg, welcher Build läuft, die Identität des Dienstes und die Sitzung. Zurück zur [README](../README.de.md).

## Einen laufenden Server aktualisieren, und der Rückweg

Das ist der eine Ablauf, bei dem ein Fehler echte Daten trifft.

**Bevor du irgendetwas stoppst.** Bau das Produkt ([Schritte 2 und 3 von „Von Hand einrichten“](setup.de.md)), kopier es auf den
Server und probe gegen eine **Kopie** des laufenden Speichers, nie gegen den laufenden
selbst. Die Sicherung aus Schritt 9 in [„Von Hand einrichten“](setup.de.md#9-sichern-und-die-sicherung-sich-selbst-beweisen-lassen) ist diese Kopie.
Dann lass den neuen Build auf einem freien Port gegen die Kopie laufen und lies die Dokumente
zurück. Hebt der neue Build das Schema des Speichers an, tut er das an dieser Kopie, und
es ist der Lauf, der das zeigt, nicht das Lesen.

Probe noch eine Sache, die keine Checkliste nennt: **ob bestehende Tokens
noch gehen.** Leg dem neuen Build auf der Kopie ein Token vor, das der laufende Dienst ausgestellt hat.
Antwortet er 200, muss sich kein Gerät neu anmelden.

**Der Wechsel selbst.**

1. Stopp den Dienst und **miss**, dass der Port frei ist; nimm es nicht an.
2. Sichere den Speicher, solange der Dienst gestoppt ist (bis `v0.4.1` mit der Binärdatei,
   die zuletzt lief, siehe Schritt 9 in „Von Hand einrichten“), und prüf, dass die Sicherung `fits` sagt. Sie enthält nur die Datenbank: sorg dafür,
   dass auch eine Kopie von `identity.key` anderswo liegt.
3. Leg die neue Binärdatei an ihren Platz und heb die vorherige daneben auf, unter ihrem eigenen
   Namen.
4. Lass die Schlüsseldatei, wo sie ist. Eine neue Binärdatei ist keine neue Identität.
5. `systemctl daemon-reload`, falls sich die Unit geändert hat, starten und
   `is-active` prüfen.
6. Beweis es mit `health` **und** `/v2/key`, lokal und durch den Proxy.
7. Zähl die Dokumente mit einer Sicherung und vergleich mit Schritt 2.

**Der Rückweg, zuerst nur die Binärdatei.** Stopp den Dienst, leg die vorherige
Binärdatei zurück, starte ihn und prüf ihn mit `health`. So bleibt alles erhalten, was
seitdem geschrieben wurde. Das genügt, solange die neue Version das Schema des Speichers
nicht verändert hat. `v0.5.0` und `v0.6.0` verwenden denselben Speicher, zwischen diesen
beiden muss also nichts zurückgespielt werden.

    sudo systemctl stop maer-sync.service
    sudo install -o <serviceuser> -g <serviceuser> -m 755 \
      "<the previous binary>" /srv/maer-sync/maer-sync
    sudo systemctl start maer-sync.service
    sleep 2
    MAER_SYNC_BIND=127.0.0.1:8099 /srv/maer-sync/maer-sync health

    healthy: 127.0.0.1:8099

**Die Sicherung aus Schritt 2 muss nur dann auch zurück, wenn die vorherige Binärdatei den
Speicher wegen seines Schemas abweist.** Was nach dieser Sicherung geschrieben wurde, fehlt
dann im Dienst. Die Befehle darunter gelten für diesen Fall.

**Der Speicher besteht aus bis zu drei Dateien, leg sie immer zusammen beiseite.**
`sync.sqlite-wal` hält die letzten Schreibvorgänge, `sync.sqlite-shm` gehört dazu,
und nach einem Stopp liegen meist beide noch da. Eine Sicherung neben der alten
`-wal` bleibt nicht, wie sie war: SQLite spielt die alte Datei in sie hinein, und der Dienst steht
wieder beim neueren Schema und weist ab. Verschieb die drei, lösch sie nicht:
was nach der Sicherung geschrieben wurde, liegt dort und sonst nirgends. Auch nach `backup`,
`key` oder `devices` bei gestopptem Dienst können die beiden daliegen, die `-wal` leer,
wenn nichts mehr in ihr stand; der nächste Start des Dienstes übernimmt sie. Wer den Speicher
von Hand kopiert, nimmt also immer alle drei.

    sudo sh -e -c '
      test -s "/backups/<the backup from step 2>"
      systemctl stop maer-sync.service
      cd /srv/maer-sync/data
      aside=after-update-$(date +%Y%m%d-%H%M%S)
      mkdir -m 700 "$aside"
      for f in sync.sqlite sync.sqlite-wal sync.sqlite-shm; do
        [ ! -e "$f" ] || mv "$f" "$aside"/
      done
      install -o <serviceuser> -g <serviceuser> -m 600 \
        "/backups/<the backup from step 2>" sync.sqlite'

Das endet an der ersten Zeile, die scheitert, und der Ordner trägt die Uhrzeit: Ein
zweiter Rückweg rührt nie an, was der erste beiseitegelegt hat. Dann leg die vorherige
Binärdatei zurück und starte. `identity.key` bleibt, wo sie ist.
Gelaufen am 23.12.2026 in einem Wegwerfordner ohne `sudo` und systemd, mit einem
Build, der das Schema angehoben hatte: der ältere Build wies ab, solange die `-wal`
dalag, und lieferte nach diesen Zeilen jedes Dokument der Sicherung aus. Der
Container hat für denselben Weg [eigene Befehle](container.de.md#den-container-aktualisieren-und-der-rückweg).

**Mit der Sicherung kommen auch ihre Passwörter und Anmeldungen zurück.** Ein
Passwort, das nach der Sicherung ersetzt wurde, meldet wieder an, das neue nicht, und
jedes seither zurückgezogene Token öffnet die Dokumente wieder: auch das auf einem
gestohlenen Telefon, falls das der Grund für den Wechsel war. Wurde nach der Sicherung
ein Passwort geändert oder ein Gerät abgemeldet, setz das Konto einmal zurück, und im
Zweifel jedes Konto:

    sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      /srv/maer-sync/maer-sync reset <owner>

Das beendet jedes Token und jedes Passwort des Kontos und zeigt ein Einmalpasswort.
Melde dich damit auf einem Gerät an und wähl ein neues Passwort; jedes andere Gerät
meldet sich danach mit dem neuen an. Die Dokumente bleiben, wie sie sind.

**Nach einem Rückweg wird keine Fassung zweimal vergeben.** Ein Gerät nennt beim
Schreiben die Fassung, die es zuletzt gelesen hat, und nach der Sicherung kann der
Speicher Fassungen vergeben haben, von denen sie nichts weiß. Darum sagt eine
Sicherung, dass sie eine ist, und das erste Schreiben nach ihrer Rückkehr hebt die
Fassungen des ganzen Speichers über alle diese. Zu tun ist dafür nichts. **In
drei Fällen musst du selbst einen Befehl ausführen,** einmal, bei gestopptem Dienst, wenn der Speicher an
seinem Platz liegt, und mit einem Build, der den Befehl kennt:

    sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      /srv/maer-sync/maer-sync after-restore

- ein Speicher, der aus einer Kopie des Datenträgers, einem Schnappschuss oder einem
  beiseitegelegten Ordner zurückkam und nicht aus `backup`,
- eine Sicherung von einem Build, der diesen Befehl nicht kennt (er sagt `no such
  command`),
- beides auch nach dem Update auf einen Build, der ihn kennt, wenn zuerst der
  ältere Build mit dem zurückgelegten Speicher gelaufen ist.

**Ein älterer Build sagt `no such command: after-restore` und ändert nichts.** Lass
ihn ohne den Befehl laufen und führ den Befehl nach dem nächsten Update aus, bevor der neue Build
startet. Leih dir dafür nicht den neueren Build, solange der ältere laufen soll: Schon
das Öffnen kann das Schema des Speichers heben, und der ältere weist ihn dann ab. Bis der
Befehl gelaufen ist, kann ein Gerät, das seit dem Rückweg nicht gefragt hat, eine Fassung
nennen, die ein zweites Mal vergeben wurde.

Ein älterer Build liest das Zeichen einer Sicherung nicht und zählt von der Zahl
weiter, die er findet. Das Zeichen bleibt, und das erste Schreiben eines neueren
Builds hebt die Fassungen. Im Zweifel führ den Befehl aus: ein zweites Mal kostet nur Zahlen,
und die reichen für mindestens 4096 Rückwege. Wären sie je aufgebraucht, wiese der
Dienst das Schreiben ab (`there is no version left to give in this store`) und finge
nie von vorn an.

**Der Umstieg auf Version 6 hat zwei Bedingungen, die keine Probe auf dem Server
zeigt.** Version 6 hebt das Schema des Speichers auf 3, also weist ein älterer Build den
Speicher danach ab, und der Rückweg ist die Sicherung. Und `/v1/key` antwortet in Version 6
mit `404`, was eine App der Version 5 als „der Dienst ist älter als
ich“ liest, und sie hört auf abzugleichen, bevor sie ein Passwort sendet. **Jedes
Gerät jedes Kontos muss Version 6 sprechen, bevor der Dienst es tut.** Nach dem Wechsel sagt
`maer-sync devices <owner>` je Gerät, wie es sich zuletzt angemeldet hat.

**Die Grenze dieses Rückwegs, offen gesagt:** er trägt, solange die
Clients noch sprechen, was der vorherige Build beantwortet. Sobald sich ein Client auf
etwas verlässt, das nur der neuere Vertrag hat, kann der vorherige Build es nicht beantworten,
und das Update wird zur Einbahnstraße. Daher kommt die übliche Reihenfolge:
erst der Dienst, dann die Clients. Der Umstieg auf Version 6 oben ist die
Ausnahme: Dort kommen zuerst die Geräte.

### Einmal nach dem Update: früher gelöschter Text

Diese Version überschreibt, was sie löscht: eine weggefallene Version eines Dokuments ist
nach dem nächsten Checkpoint aus den Dateien des Speichers verschwunden. Eine ältere
Version gab den Platz nur frei, also kann Text, der vor dem Update gelöscht wurde, noch in
der Datei stehen. Einmal neu geschrieben, ist der Speicher davon frei. Mach vorher eine
Sicherung, stopp den Dienst und halt doppelt so viel Platz frei, wie der Speicher groß ist:

    sudo systemctl stop maer-sync.service
    sudo -u <serviceuser> sqlite3 /srv/maer-sync/data/sync.sqlite 'VACUUM;'
    sudo systemctl start maer-sync.service

Das braucht das Programm `sqlite3` auf dem Server. Das Abbild des Containers hat keines und
braucht keines: dort leistet [eine Sicherung an der Stelle des
Speichers](container.de.md#einmal-nach-dem-update-früher-gelöschter-text) dasselbe,
weil eine Sicherung neu geschrieben wird und nur enthält, was noch gilt. Gemessen am
23.12.2026 mit einem Speicher von `v0.4.1`, in dem zwei weggefallene Versionen standen: beide
Wege ließen nichts von ihrem Text übrig (das `VACUUM` lief über das SQLite von Python).

**Was anderswo liegt, bleibt dort:** in Sicherungen aus der Zeit, als der Text noch galt,
in den Sicherungen, die `account-remove` und `forget-versions` anlegen, und in einem
Ordner, der für einen Rückweg beiseitegelegt wurde. Lösch sie von Hand, wenn du sie nicht mehr brauchst.

**Ein hart abgebrochener Befehl kann eine Datei liegen lassen, die keine Sicherung ist,**
mit `.im-entstehen-` im Namen. Lösch sie; sie kann Dokumente enthalten, ebenso ein Ordner
`maer-probe-…` im Verzeichnis für temporäre Dateien. Eine leere
`….before-remove-….sqlite` stammt von einem älteren Build; lösch auch sie.

## Wie lange eine ältere Version eines Dokuments bleibt

Der Speicher hält von jedem Dokument die zehn neuesten Versionen, egal wie alt sie sind.
Eine Grenze in Tagen gibt es nicht: der elfte Schreibvorgang lässt die erste wegfallen, und
ein Dokument, das niemand schreibt, behält, was es hat. Ein Dokument mit einem Passwort,
das du inzwischen geändert hast, kann also in einer älteren Version noch dort liegen,
so wie das Gerät es geschickt hat: Mär versiegelt die Zugänge von Feeds, bevor es sie
schickt. Wertlos wird das alte Passwort, indem du es bei dem Server änderst, zu dem es
gehört.

**`forget-versions` lässt von jedem Dokument nur die neueste Version.** Ohne `--yes`
ändert es nichts und sagt, wie viele gehen würden:

    maer-sync forget-versions <owner>                        # zählt, für das ganze Konto
    maer-sync forget-versions <owner> --yes                  # und jetzt gehen sie
    maer-sync forget-versions <owner> <kind> <scope> --yes   # nur die eines Dokuments

Die Zählung nennt Art und Bereich; ein `-` ist dort der leere Bereich, den du in
der Shell als `''` schreibst. Im Container steht der Befehl hinter `docker compose run --rm maer-sync`. Der
Dienst darf dabei laufen, und die Geräte merken nichts davon: Sie bekommen immer nur die
neueste Version, und die behält ihre Nummer.

**Die Sicherung, die der Befehl vorher macht, enthält die alten Versionen noch.** Er
entfernt sie erst, wenn diese Sicherung neben dem Speicher liegt und probeweise
wiederhergestellt wurde, und gibt ihren Namen aus. Bis du sie löschst, und jede frühere
Sicherung aus der Zeit des Textes, ist der Text nicht weg. Was ein Gerät nach der
Sicherung schreibt, bleibt; der Befehl sagt, wie viele ältere Versionen das übrig lässt,
und ein zweiter Lauf entfernt sie. Mittendrin abgebrochen, hat er alle entfernt oder keine.
Scheitert er nach der Sicherung, nennt die Antwort diese Datei, und sie bleibt.

## Wissen, welcher Build läuft

Die Binärdatei trägt ihre Version nicht: `Cargo.toml` sagt `0.0.0`, und der
Dienst gibt beim Start keine aus. Diese Befehle sagen es indirekt:

    systemctl show maer-sync.service -p ExecStart --value
    sha256sum /srv/maer-sync/maer-sync

und, für die Frage, die in der Praxis wirklich zählt, ob der laufende
Build das Anfragelog mitbringt:

    grep -c 'access from=' /srv/maer-sync/maer-sync

Ein Build ab `v0.2.0` enthält diese Zeichenkette, ein älterer nicht.
Das ist ein Behelf, keine Funktion, und er steht hier, weil die
Alternative, `/v1/health` zu erweitern, vom Vertrag verboten ist: dieser Weg
antwortet mit 200 und `{"ok":true}` und sagt sonst nichts.

## Betrieb

**Setz einen Proxy mit einem Zertifikat davor (TLS, die Adresse beginnt dann
mit `https`).** Der Dienst selbst bindet an `127.0.0.1`; der Proxy muss das
WebSocket-Upgrade auf `/v1/changes` durchreichen.

**Über unverschlüsseltes http liegt nicht alles offen, und nicht alles ist geschützt.**
Ein Gerät, das in einer Sitzung spricht, schickt sein Token und seine
Dokumente versiegelt. Ein Gerät, das keine Sitzung kennt, schickt sein Token
und seine Dokumente im Klartext, und alles zwischen ihm und dem Dienst kann sie
lesen; `MAER_SYNC_PLAIN_WAYS=off` weist solche Anfragen ab, nachdem sie über
die Leitung gegangen sind. Das Anmelden geht nie auf diesem Weg: Es braucht
eine Sitzung. Beim ersten Kontakt kann jemand auf dem Weg mit einem eigenen
Schlüssel antworten, siehe `/v2/key` weiter unten. TLS deckt das alles ab.

    MAER_SYNC_DB=maer-sync.sqlite       # the store
    MAER_SYNC_KEY=<beside the store>    # the static key file, default identity.key
    MAER_SYNC_BIND=127.0.0.1:8081       # one address, host and port together
    MAER_SYNC_MAX_BODY_BYTES=67108864   # host protection, 413 above it
    MAER_SYNC_PLAIN_WAYS=on             # off: documents, changes and the catalog answer only inside a session
    MAER_SYNC_TRUSTED_PROXIES=127.0.0.1,::1   # whose X-Real-IP is believed
    MAER_SYNC_KATALOG=                  # empty: no catalog; a path: read this catalog file

**Im Container** setzt du drei davon selbst: `MAER_SYNC_PLAIN_WAYS`,
`MAER_SYNC_MAX_BODY_BYTES` und `MAER_SYNC_KATALOG`; die anderen legt `compose.yaml`
fest. Schreib sie in eine Datei `.env` neben `compose.yaml` und führ
`docker compose up -d` aus. Ein Wert, der nur in der Shell steht, ist mit dem
nächsten `up` aus einer anderen Shell weg.

**Einen Wert, den der Dienst nicht lesen kann, nennt er beim Start.** Bei
`MAER_SYNC_PLAIN_WAYS` und `MAER_SYNC_MAX_BODY_BYTES` gilt dann die Vorgabe, und eine
Zeile nennt die Variable; eine Grenze von `0` gilt als unlesbar, ein leerer Wert als
nicht gesetzt. Ein unlesbarer Eintrag in `MAER_SYNC_TRUSTED_PROXIES` hält dagegen den
Start an (Exitcode 6). Dasselbe tut ein Wert jeder anderen Variablen, der kein Text in
UTF-8 ist, bei jedem Befehl, der sie liest: Die Vorgabe an seiner Stelle wäre ein leerer
Speicher in einem anderen Ordner. Die eine Zeile nennt die Variable. Ebenso endet ein
leeres `MAER_SYNC_DB` oder `MAER_SYNC_BIND`, und ein Speicher, der `:memory:` heißt oder
mit `file:` beginnt: Was dort geschrieben wird, kann mit dem Befehl weg sein. Ein leeres
`MAER_SYNC_KEY` oder `MAER_SYNC_KATALOG` gilt als nicht gesetzt.

    MAER_SYNC_PLAIN_WAYS: 'of' is neither on nor off; the plain ways stay on

### Die Identität dieses Dienstes

**`/v2/key`, `/v1/session` und `/v2/session` tragen kein Token, und das ist
Absicht, kein Versäumnis.** `/v2/key` gibt die öffentliche Hälfte heraus, damit ein Gerät sie
festhalten kann, und `/v1/session` und `/v2/session` tauschen einen Noise-Handshake (der zweite hybrid) gegen eine verschlüsselte Sitzung. Wer anfragt, beweist INNERHALB der Sitzung, wer er ist,
und genau dadurch lässt sich eine Anmeldung schützen: eine Anmeldung trägt das Geheimnis des
Kontos und geschieht, bevor es irgendein Token gibt, mit dem sich etwas beweisen ließe.

**`/v2/key` ist der Kanal für Vertrauen beim ersten Kontakt, und über eine
unverschlüsselte Verbindung kann jeder, der dazwischensitzt, mit seinem eigenen
Schlüssel antworten.** Ein Gerät vertraut dem Schlüssel deshalb beim ersten Mal
und hält ihn danach fest. Das Festhalten geschieht auf dem Gerät, und es sorgt
dafür, dass ein späterer Austausch auffällt.

Beim ersten Start macht sich der Dienst ein statisches Schlüsselpaar und gibt den
Fingerabdruck aus. Von da an ist dieser Fingerabdruck seine Identität, und
Geräte halten ihn fest.

    $ maer-sync key
    key file: /var/lib/maer-sync/identity.key
    fingerprint: <fingerprint>
    this store expects: <fingerprint>
    the key <fingerprint> is the one this store expects

(Im Container gelaufen; der Fingerabdruck ist hier ausgelassen.)

Ohne Schalter zeigt der Befehl nur: er macht keinen Schlüssel und keinen Speicher, hält
nichts fest und lässt einem älteren Speicher seine Form.

**Die private Hälfte ist eine Datei neben dem Speicher, und mit Absicht nicht in der
Datenbank.** Eine Kopie der Datenbank reist dorthin, wohin Sicherungen reisen, und ein
privater Schlüssel darin ließe jeden, der eine alte Kopie hält, als dieser
Dienst jedem Gerät antworten, das ihn je festgehalten hat. Der Speicher merkt sich nur den
Fingerabdruck, der den Dienst benennt, aber nichts beweist, und gefahrlos in einer Sicherung liegen darf.

**Also gehören zur Sicherung zwei Dinge, die Datenbank und die Schlüsseldatei, getrennt
aufbewahrt.** Spielst du auf dieselbe Maschine zurück, ist der Schlüssel noch
da, und nichts wird gefragt. Auf einer neuen Maschine leg beide zurück, die Datenbank und `identity.key`:
dann merkt kein Gerät den Umzug. Mit der Datenbank allein startet der Dienst nicht.

**Ein Schlüssel, der sich geändert hat oder fehlt, stoppt den Dienst, statt
einen neuen zu erzeugen.** Die Abweisung nennt den erwarteten Fingerabdruck, den
gefundenen und den Ausweg. Der Dienst endet mit 3 und bindet keinen Port.

Zwei Befehle sagen, dass eine Änderung gewollt ist, und nichts anderes im Dienst
ändert je eine Identität:

    maer-sync key --adopt   # the key here is the right one now
    maer-sync key --new     # make a new identity

**Ein anderer Schlüssel kostet etwas, bei beiden Befehlen.** Jedes Gerät weist den Dienst
ab, bis jemand dort den neuen Schlüssel annimmt, und eine App kann dann von vorn beginnen und
verlieren, was nur auf dem Gerät lag, zum Beispiel den Hörverlauf. **Gibt es die alte
Schlüsseldatei noch, leg sie zurück, statt einen neuen Schlüssel zu machen.** Merkt sich der
Speicher schon einen anderen, nimmt `key --adopt` den alten wieder an.

`--adopt` ist dafür, einen Dienst auf eine Maschine umzuziehen, die ihren eigenen Schlüssel behält.
`--new` ist ein bewusster Wechsel: **jedes Gerät, das den alten Schlüssel festgehalten hat,
weist diesen Dienst ab, bis jemand den neuen annimmt.** Der neue Schlüssel liegt
vollständig auf der Platte, bevor sich etwas ändert, und der alte bleibt an seinem Platz,
bis der neue ihn einnimmt. Der Befehl bewahrt die
vorherige Schlüsseldatei neben der neuen als `identity.key.was-<date>-<time>` auf,
weil ein versehentlicher Wechsel nicht unumkehrbar sein darf. **Jeder
Wechsel behält seine eigene Datei**, also schreibt der zweite nicht über das, was
der erste beiseitegelegt hat; der Befehl gibt den Namen aus, den er benutzt hat.

Liegt der erwartete Schlüssel in einer solchen aufbewahrten Datei neben seinem Platz,
weil ein Wechsel abbrach, nennen `serve` und `key` diese Datei. Sie suchen nur unter
solchen Namen, nicht nach einer anders benannten Datei. Gib ihr wieder den Namen der
Schlüsseldatei; kein Gerät merkt etwas davon. Auch eine aufbewahrte Datei, die sich nicht
lesen lässt, wird genannt und übergangen.

**Ein hart abgebrochenes `key --new` oder ein abgebrochener erster Start kann eine Datei
`identity.key.` mit 32 der Zeichen `0-9a-f` dahinter liegen lassen.** Sie enthält einen
privaten Schlüssel, der nie benutzt wurde. Lösch sie, außer `MAER_SYNC_KEY` nennt genau sie.
Die Dateien `identity.key.was-…` sind etwas anderes: Die waren in Gebrauch, behalte sie.

### Innerhalb einer Sitzung

Sobald ein Gerät den Schlüssel hält, öffnet es einen Handshake auf `/v1/session` und sendet
von da an jede gewöhnliche Anfrage VERSIEGELT: `POST /v1/session` mit dem
Namen der Sitzung in `X-Maer-Session` und einem versiegelten Rahmen als Body. Der
Rahmen enthält die ganze gewöhnliche Anfrage (Methode, Ziel, Header, Body). Der
Dienst schickt sie durch dieselben Türen, durch die eine unverschlüsselte
Anfrage geht, und die Antwort kommt versiegelt zurück. Niemand zwischen dem Gerät und diesem Prozess liest das Token, den
Pfad oder das Dokument. Die genaue Form steht in `CONTRACT.md`.

**Anfragen außerhalb einer Sitzung werden beantwortet, bis du sie abschaltest.**
Ein Gerät, das nicht aktualisiert wurde, spricht im Klartext, und es muss weiter abgleichen,
bis es aktualisiert ist. Wenn jedes Gerät in einer Sitzung spricht, setz `MAER_SYNC_PLAIN_WAYS=off`:
eine unverschlüsselte Anfrage bekommt dann ein `426` mit einer Meldung, und `/v1/health`,
`/v2/key`, `/v1/session` und `/v2/session` antworten weiter. Im Container gehört die Zeile in
`.env`, siehe oben. Die Suite fährt beide Einstellungen;
**welche deine Geräte brauchen, wird an ihnen gemessen, nicht hier.**

**Ein Neustart beendet jede Sitzung, mit Absicht.** Die Schlüssel leben im Arbeitsspeicher und
nirgends sonst, also wäre eine Sitzung, die einen Neustart überlebt, eine, deren Schlüssel
auf der Platte lagen. Das Gerät beantwortet ein `410` mit einem neuen Handshake und einem
neuen Versuch, und niemand sieht eine Meldung.

**Ein Socket, der nicht öffnen darf, wird vor dem Upgrade abgewiesen, mit einem `403` und
einem leeren Body**, was auch immer der Grund ist: ein falscher Pfad, kein Token, ein unbekanntes
Token, eine Sitzung, die zu Ende ist, oder ein unverschlüsselter Socket, während die
unverschlüsselten Wege aus sind. Der Grund geht nicht verloren:
die Logzeile nennt ihn, mit dem Schließcode, für den er steht (zum Beispiel 4401
für ein fehlendes Token, 4410 für eine Sitzung, die zu Ende ist, 4426 für einen
unverschlüsselten Socket).
Ein Client, der mit einem Token gefragt hat, liest das `403` als „nicht berechtigt“, genauso wie ein REST-401, nie als
„nicht erreichbar“; seine REST-Aufrufe tragen dasselbe Token und antworten zuerst, also
entscheidet sich die Berechtigung dort, und der Socket beschleunigt nur und wird
still wieder geöffnet. Ein Client, der mit einer Sitzung gefragt hat, liest es als
das Ende dieser Sitzung: Er macht einen neuen Handshake und versucht es noch einmal, und sein
Token steht nicht in Frage.

**Jede Abweisung hinterlässt eine Zeile** im Log (`maer.sync`): die Adresse,
von der die Verbindung kam, den Besitzer, das Dokument, den Status und den Satz
des Tors; eine fehlgeschlagene Anmeldung hinterlässt diese Adresse und den
Besitzer, eine gelungene auch den Gerätenamen. Hinter einem Proxy ist das die
Adresse des Proxys; nur die Zeile einer Anmeldung, die wegen zu vieler Versuche
zurückgehalten wird, nennt die Adresse aus `X-Real-IP`. Nie ein Token, nie ein
Geheimnis, nie einen Body, und ein Fall in der Suite liest das Log, um das
sicherzustellen. Ohne diese Zeilen wäre der Fall, für den der Dienst gebaut ist
(ein Gerät, das beim Start leer schreibt, und ein Client, der das 409
verschluckt), unsichtbar, solange er dauert.

**Was ein Aufrufer gewählt hat, steht als ein Wort im Log.** Im Pfad, in der Art, im
Scope, im Gerät, im Besitzer und in der Quelle des Katalogs steht ein Leerzeichen als `\u{20}`, ein
Zeilenumbruch als `\u{a}`, jedes andere Steuerzeichen ebenso als Zahl, und ein
Rückstrich ist verdoppelt; nach 200 Zeichen endet ein Wert mit `...<n>-more`. Ein
Filter auf ein Konto `anna b` sucht also nach `owner=anna\u{20}b`.

**Die Grenze für den Body ist Schutz für den Server, keine Obergrenze für Daten.** Ein
Dokument, das größer ist als `MAER_SYNC_MAX_BODY_BYTES`, wird mit 413 abgewiesen, bevor es
im Arbeitsspeicher gehalten wird. Sie ist mit Absicht großzügig und wird je
Installation gesetzt; das Schrumpftor schützt die Daten, dies schützt die Maschine.

---

Weitere Seiten: [Von Hand einrichten](setup.de.md) · [Im Container betreiben](container.de.md) · [Der Katalogindex (optional)](catalog.de.md) · [Einen laufenden Server betreiben](operation.de.md) · [Konten und Anmeldung](accounts.de.md) · [Wie es gebaut ist](design.de.md) · [Tests und Messungen](testing.de.md)

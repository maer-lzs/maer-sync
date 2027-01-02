# Konten und Anmeldung

Konten anlegen, und wie sich ein Gerät seit Vertragsversion 6 anmeldet. Zurück zur [README](../README.de.md).

## Konten

Jeder Pfad außer `/v1/health`, `/v2/key`, `/v1/session`, `/v2/session` und den drei Anmeldepfaden
braucht den Header `Authorization: Bearer`, gefolgt vom Token. Das Konto, auf
das die Anfrage wirkt, kommt
aus der Antwort des Speichers auf dieses Token, nie aus irgendetwas, das der Aufrufer geschrieben hat.

    maer-sync account <owner>            # password on stdin, never in argv
    maer-sync account-remove <owner>     # the account and its documents leave,
                                         # after a backup that rehearsed its restore
    maer-sync reset <owner>              # a one-time password that only changes the password
    maer-sync devices <owner>            # how each device of an account signed in last
    maer-sync forget-versions <owner>    # how many older versions its documents have,
                                         # and with --yes they go

**`account-remove` schreibt nie über eine Sicherung.** Ihre Datei steht neben dem
Speicher unter dem Namen, den der Befehl ausgibt; ist er vergeben, bekommt der
neue die nächste Nummer. Das Konto wird erst entfernt, wenn die neue Datei an
ihrem Platz liegt und probeweise wiederhergestellt wurde, und bei einem Namen,
den es nicht gibt, bleibt alles, wie es ist. **Das Dateisystem des Speichers
muss Hardlinks unterstützen**: Einen anzulegen ist der einzige Schritt, der nie
eine andere Datei ersetzt. Ohne sie, auf FAT, exFAT und manchen Netzlaufwerken, lehnt der
Befehl ab und entfernt nichts. Scheitert ein späterer Schritt, nennt die Antwort die
Sicherung, und sie bleibt.

**Er entfernt nur, was die Sicherung enthält, auch bei laufendem Dienst.** Schreibt
ein Gerät zwischen Sicherung und Entfernen, wird die Sicherung neu gemacht. Nach
fünf so überholten Sicherungen endet der Befehl mit Code 1, sagt das und
entfernt nichts. Melde dann zuerst die Geräte des Kontos mit `reset` ab, oder
stopp den Dienst. Ist das Konto weg, öffnen seine
Tokens nichts mehr, weder für ein verbundenes Gerät noch bei einem späteren Konto
desselben Namens, und dieses beginnt leer.

**Ein Name mit Dokumenten, aber ohne Konto, bekommt keines.** Ein Speicher aus der
Zeit vor den Konten oder einer, an dem jemand von Hand gearbeitet hat, kann solche
Dokumente enthalten. Das neue Konto fände sie, also endet `account` mit Code 1 und
nennt `account-remove`, das sie nach einer Sicherung entfernt.

### Anmelden (Version 6)

Das genaue Protokoll steht in `CONTRACT.md`; hier steht, was jemand, der den Dienst betreibt, davon
wissen muss.

- **Drei Pfade, nur innerhalb einer Sitzung.** `/v1/salt` nennt einem Gerät das Salz
  und die Form eines Kontos, `/v1/token` tauscht einen Nachweis gegen ein Token,
  `/v1/password` ändert das Passwort. Eine unverschlüsselte Anfrage bekommt `426`.
- **Der Dienst hält einen Nachweis, noch einmal mit scrypt gestreckt**, nie ein
  Passwort. Wer den Speicher stiehlt, kann weiter Passwörter raten, zum Preis
  beider Streckungen je Versuch; der laufende Dienst erfährt nichts, womit er
  ein versiegeltes Dokument öffnen könnte. Tokens liegen als Digests im Speicher, also
  gibt ein entwendeter Speicher keine gültige Zugangsberechtigung heraus.
- **Ein falscher Nachweis und ein Besitzer, den es hier nicht gibt, bekommen dieselbe Antwort**, und
  `/v1/salt` antwortet jedem Namen mit einem Salz derselben Form. **Eine Antwort
  verrät es doch:** solange der Dienst das Passwort eines Kontos kennt (du hast es
  angelegt, und noch kein Gerät hat es geändert, oder es stammt aus der Zeit vor
  Version 6), lautet die Form `secret`, weil das Gerät wissen muss, dass es ein
  neues Passwort zu setzen hat. Mit dem ersten Passwortwechsel endet das.
- **Eine Passwortänderung zieht jedes andere Token des Besitzers zurück**, und
  ein Gerät, das eines hält, erfährt, warum (`X-Maer-Refusal: password-changed`).
- **Abmelden in einer App beendet das Token hier noch nicht.** Die App vergisst
  das Token, und der Dienst nimmt es weiter an, bis zu einer Passwortänderung
  oder `reset`. `devices` zeigt das Gerät deshalb weiterhin.
- **Der Dienst kann schon mehr:** Ein Gerät kann sein eigenes Token beenden
  (`/v1/sign-out`), und die anderen Geräte merken nichts. Ein Gerät, das sein Token
  aus einem Backup hat, kann sich vorher ein eigenes holen (`/v1/own-token`),
  damit sich das frühere Gerät allein abmelden kann; `devices` zeigt es als
  `form=own-token` mit dem Zeitpunkt. Keine veröffentlichte Fassung der
  Mär-Apps ruft bisher eines davon auf. Gegen ein gestohlenes Token hilft beides
  nicht: das tun nur eine Passwortänderung oder `reset`.
- **Zehn Fehlversuche je Besitzername und Adresse in fünfzehn Minuten**, und
  der nächste bekommt `429` mit `Retry-After`. Sechzig von einer Adresse über alle
  Namen zusammen führen zum selben. Eine gelungene Anmeldung zählt nie, ein
  Haushalt hinter einer Adresse meldet sich also an wie bisher. Welche Adresse
  hinter einem Proxy zählt, steht in [„Von Hand einrichten“, Schritt 7](setup.de.md#7-einen-proxy-davorsetzen-und-den-socket-beweisen).
- **`reset <owner>` macht ein Einmalpasswort und zeigt es einmal.** Es meldet
  niemanden an (`428`); es lässt ein Gerät nur ein neues Passwort setzen, und jedes
  Token des Kontos wird zurückgezogen. Wer den Dienst betreibt, kennt es, und genau
  deshalb kann es nie der Schlüssel der Zugangsdaten für Feeds werden.

Das Token reist in einem Header, nie in der Adresse: Was in einer Adresse steht, wird
in jedes Zugriffslog und jeden Proxyeintrag zwischen dem Gerät und dem Dienst kopiert.
Der WebSocket-Handshake nimmt auch Header: ein nativer Client setzt sie, und
nur Browser können es nicht, weshalb so viele Dienste am Ende
Tokens in URLs stecken.

---

Weitere Seiten: [Von Hand einrichten](setup.de.md) · [Im Container betreiben](container.de.md) · [Der Katalogindex (optional)](catalog.de.md) · [Einen laufenden Server betreiben](operation.de.md) · [Konten und Anmeldung](accounts.de.md) · [Wie es gebaut ist](design.de.md) · [Tests und Messungen](testing.de.md)

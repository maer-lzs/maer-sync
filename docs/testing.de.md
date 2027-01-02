# Tests und Messungen

Wie du die Suiten laufen lässt, und was gemessen ist und was nicht. Zurück zur [README](../README.de.md).

## Die Tests laufen lassen

    werkzeug/vor-dem-commit.sh          # adds the tree and runs the whole gate
    werkzeug/tor.sh <log>               # the gate: both Rust suites, fences, hooks, server gate
    werkzeug/bau.sh test --offline      # the Rust suite of the service alone
    werkzeug/bau.sh test --offline --manifest-path abruf/Cargo.toml   # the one of the fetch program

Die Rust-Suiten laufen im festgenagelten Build-Image und geben ihre Zahlen je Datei aus.
Hol in einem frischen Klon zuerst die Crates beider (`werkzeug/bau.sh fetch
--locked`, und noch einmal mit `--manifest-path abruf/Cargo.toml`): die Läufe mit
`--offline` tun das nicht.
Die Zäune des Repositorys laufen auf dem Wirt, weil sie git fragen. Ein Fall, der
seine Frage an dieser Kopie nicht stellen kann, wird mit seinem Grund übersprungen, statt zu bestehen.

## Was gemessen ist, und was nicht

- Die Suiten fahren den Dienst allein, als Einheiten und über echte
  Verbindungen: die Anmeldung, den Hin- und Rückweg eines Dokuments und den
  Changes-Socket. Weder die App noch ein Proxy gehören dazu; was durch nginx
  gelaufen ist, steht in [Schritt 7 von „Von Hand
  einrichten“](setup.de.md#7-einen-proxy-davorsetzen-und-den-socket-beweisen).
- Die Übernahme von Ende zu Ende (ein gesperrtes, spielendes Gerät stoppt
  innerhalb des Rhythmus des Anspruchs, wenn das andere startet) braucht zwei
  Geräte und ist hier nicht gemessen.
- Der Ersatz-Rhythmus, wenn der Changes-Socket unten ist (die App fragt alle
  dreißig Sekunden, bis er wieder offen ist), ist ein gewählter Wert, kein
  gemessener.

---

Weitere Seiten: [Von Hand einrichten](setup.de.md) · [Im Container betreiben](container.de.md) · [Der Katalog-Index (optional)](catalog.de.md) · [Einen laufenden Wirt betreiben](operation.de.md) · [Konten und Anmeldung](accounts.de.md) · [Wie es gebaut ist](design.de.md) · [Tests und Messungen](testing.de.md)

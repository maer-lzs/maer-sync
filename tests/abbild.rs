// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! The image and the build tool name the same ground.
//!
//! A Dockerfile cannot include another one, so the digest of the base image and
//! the version of `musl-dev` stand twice: in `Dockerfile` for the container and
//! in `werkzeug/Dockerfile` for `bau.sh`, which names the digest a third time.
//! Copies drift apart as soon as one of them is changed, and the container would
//! then be built with other tools than the suite that passed it.

fn lesen(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// The digest behind `rust@sha256:` in a text, which stands there exactly once.
fn digest(text: &str, woher: &str) -> String {
    let treffer: Vec<&str> = text.match_indices("rust@sha256:")
        .map(|(i, m)| &text[i + m.len()..])
        .map(|rest| rest.split(|c: char| !c.is_ascii_hexdigit()).next().unwrap_or(""))
        .collect();
    assert_eq!(treffer.len(), 1, "{woher}: der Digest steht {} mal da", treffer.len());
    assert_eq!(treffer[0].len(), 64, "{woher}: kein ganzer Digest");
    treffer[0].to_string()
}

fn musl_pin(text: &str, woher: &str) -> String {
    // Only the RUN line: a comment that quotes the version is no pin. The version
    // is pinned with `~` and not the revision with `=`: Alpine keeps only the
    // newest revision of a version, so a pin on a revision breaks every build
    // that comes after the next one.
    let zeile = text.lines().find(|z| z.trim_start().starts_with("RUN ") && z.contains("musl-dev"))
        .unwrap_or_else(|| panic!("{woher}: keine musl-dev-Zeile"));
    assert!(!zeile.contains("musl-dev="), "{woher}: musl-dev ist auf eine Revision gepinnt, die Alpine nicht vorhaelt");
    let fassung = zeile.split("musl-dev~").nth(1)
        .unwrap_or_else(|| panic!("{woher}: musl-dev ohne Fassung"))
        .split_whitespace().next().unwrap().to_string();
    assert!(!fassung.contains("-r"), "{woher}: die Fassung traegt eine Revision: {fassung}");
    fassung
}

#[test]
fn the_container_and_the_build_tool_stand_on_the_same_image() {
    let betrieb = lesen("Dockerfile");
    let bau = lesen("werkzeug/Dockerfile");
    let skript = lesen("werkzeug/bau.sh");
    let d = digest(&betrieb, "Dockerfile");
    assert_eq!(d, digest(&bau, "werkzeug/Dockerfile"), "Container und Bau-Vorrichtung laufen auseinander");
    assert_eq!(d, digest(&skript, "werkzeug/bau.sh"), "bau.sh nennt einen anderen Digest");
    assert_eq!(musl_pin(&betrieb, "Dockerfile"), musl_pin(&bau, "werkzeug/Dockerfile"),
               "musl-dev ist in den zwei Dockerfiles verschieden gepinnt");
}

#[test]
fn the_image_holds_only_the_binary_and_does_not_run_as_root() {
    let betrieb = lesen("Dockerfile");
    let stufen: Vec<&str> = betrieb.lines().filter(|z| z.starts_with("FROM ")).collect();
    assert_eq!(stufen.len(), 2, "zwei Stufen, gefunden {stufen:?}");
    assert_eq!(stufen[1].trim(), "FROM scratch", "die letzte Stufe traegt nur das Binary");
    assert!(betrieb.lines().any(|z| z.trim() == "USER 10001:10001"),
            "das Volume gehoert der UID 10001; ohne sie steht der Dienst vor seinem eigenen Laden");
    assert!(betrieb.contains("--chown=10001:10001"), "das Datenverzeichnis gehoert derselben UID");
}

#[test]
fn the_empty_image_has_the_folder_and_the_init_the_service_needs() {
    // Both are quiet when they are missing: without /tmp every backup says
    // `not measured`, and without an init every stop ends after ten seconds
    // with SIGKILL. The text here is only the fence; docs/container.md holds
    // the run that proves it.
    let befehle = lesen("src/befehle.rs");
    let betrieb = lesen("Dockerfile");
    if befehle.contains("temp_dir()") {
        assert!(betrieb.lines().any(|z| z.starts_with("COPY --from=bau --chown=10001:10001")
                                        && z.trim_end().ends_with(" /tmp")),
                "backup probt die Rueckkehr in temp_dir(): das leere Abbild braucht ein /tmp, \
                 in das die UID des Dienstes schreiben darf");
    }
    let compose = lesen("compose.yaml");
    assert!(compose.lines().any(|z| z.trim() == "init: true"),
            "ohne Init ist der Dienst PID 1, und SIGTERM verpufft");
}

#[test]
fn the_container_sets_the_variable_the_service_reads() {
    // The trap from docs/setup.md (Environment): the Rust build reads neither HOST
    // nor PORT, and whoever sets them gets no error but a service on 8081.
    let quelltext: String = std::fs::read_dir("src").expect("src/")
        .filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "rs").unwrap_or(false))
        .map(|p| lesen(p.to_str().unwrap())).collect();
    assert!(quelltext.contains("\"MAER_SYNC_BIND\""), "der Dienst liest MAER_SYNC_BIND nicht mehr");
    for datei in ["Dockerfile", "compose.yaml"] {
        let t = lesen(datei);
        assert!(t.contains("MAER_SYNC_BIND"), "{datei} setzt MAER_SYNC_BIND nicht");
        for tot in ["MAER_SYNC_HOST", "MAER_SYNC_PORT"] {
            let gesetzt = t.lines().any(|z| {
                let z = z.trim();
                !z.starts_with('#') && (z.starts_with(&format!("{tot}:")) || z.starts_with(&format!("{tot}=")))
            });
            assert!(!gesetzt || quelltext.contains(&format!("\"{tot}\"")),
                    "{datei} setzt {tot}, und der Dienst liest es nicht");
        }
    }
    let compose = lesen("compose.yaml");
    assert!(compose.contains("[\"CMD\", \"/maer-sync\", \"health\"]"),
            "die Pruefung des Containers fragt das Binary selbst");
}

// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! One run of one source.
//!
//! **Full pass:** first the number of records over the advanced search
//! (`rows=0`, echo of the query checked), then the scrape pages with
//! `count=10000` over the cursor. Written only when the pages carry exactly
//! that number of records, each once; a short, doubled or foreign pass
//! writes nothing. Measured 25.11.2026: with `count=100` the scrape API can
//! answer with the cached answer of another query, with `count=10000` it did
//! not, and LibriVox came complete in three pages.
//!
//! **Delta:** the advanced search for records added since the last run of
//! either kind minus a day (the day of overlap is deliberate), paged by
//! `rows` and `page`, the echo of the query checked on every page, written
//! through `write_delta`, which never deletes. The delta sees only added
//! records; changed rights and deletions come with the weekly full pass.
//!
//! **Shellac** is read from the nine theme shelves of the app only, each
//! over the advanced search, never the whole collection; a record on two
//! shelves becomes one row with both.
//!
//! A failed run writes nothing and does not set its run time, so the next
//! start begins it again. Every run leaves one line (`Laufbericht::zeile`)
//! without any answer text.

use std::collections::{BTreeMap, BTreeSet};

use maer_sync::katalog::{Katalog, KatalogError, Row, MAX_PAGE};
use serde_json::Value;

use crate::archive::{downloads_from_answer, merge_shelves, rows_from_answer, ReadError, Shelf};
use crate::musopen::{self, MusopenFehler};
use crate::gutenberg::{self, Rechte};
use crate::radio;
use crate::stufe::stufen;
use crate::netz::{encode, gewichtigster, Antwort, HolFehler, Holer, Netz, Uhr, TIMEOUT_S};
use crate::plan::{Art, DELTA_S};

/// The most records one query of the advanced search is read for. A delta
/// and a shelf stay far below it (the largest shelf, jazz, has some 6 800); a
/// query above it is refused rather than read short.
pub const ADV_GRENZE: usize = 10_000;

/// The longest a run may take, whatever the source: it holds the catalog
/// file, and no other source runs beside it. The longest pass is the one of
/// Gutenberg, a dump of up to half an hour and at most 2000 records; four
/// hours leave more than six seconds for each of them.
pub const LAUF_GRENZE_S: i64 = 4 * 3_600;

/// Sources without a delta: a due delta runs as a full pass.
pub const OHNE_DELTA: [&str; 2] = ["musopen", "radio"];

const ADV: &str = "https://archive.org/advancedsearch.php";
const SCRAPE: &str = "https://archive.org/services/search/v1/scrape";
const FIELDS: [&str; 12] = [
    "identifier", "title", "creator", "date", "year", "licenseurl", "addeddate", "publicdate", "collection",
    "language", "subject", "downloads",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Einstellungen {
    pub scrape_count: usize,
    pub adv_rows: usize,
    pub kalenderjahr: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaufFehler {
    Holen(HolFehler),
    Lesen(ReadError),
    /// `toleranz` is how far the distinct records may stand off `erwartet`
    /// (0 but for Radio Browser).
    Zaehlung { erwartet: usize, gelesen: usize, eindeutig: usize, toleranz: usize },
    Echo { gestellt: String, zurueck: Option<String> },
    /// advancedsearch `numFound` stands further off the scrape `total` than
    /// `grenze` (10 records or a thousandth of the total, whichever is more).
    Gegenprobe { numfound: usize, total: usize, grenze: usize },
    Katalog(String),
    Quelle(String),
    /// The catalog refused the run as too large a loss (no rows, or too many
    /// live rows gone); `lebend` is the number of live rows it holds.
    Gesperrt { grund: String, lebend: usize },
    /// Another run holds the catalog: nothing was fetched or written.
    Belegt,
    /// The pages of a pass did not end: a cursor came back, or there were
    /// more pages than the count allows. Nothing is written.
    Seiten(String),
    /// More works than a run may ask the records of; asked before the first.
    Deckel(String),
    /// More than a tenth of the records failed: nothing is written.
    Ausfall { ausgefallen: usize, gesamt: usize },
}

impl LaufFehler {
    /// The reason as the line of a run and a message name it: on one line,
    /// bounded, and without text of an answer. Of a foreign echo it names the
    /// length and how far it is the query, of a `Location` where it leads,
    /// without access, query and fragment.
    pub fn grund(&self) -> String {
        let text = match self {
            LaufFehler::Echo { gestellt, zurueck: Some(z) } => {
                let klar = ohne_entitaeten(z);
                let gleich = klar.chars().zip(gestellt.chars()).take_while(|(a, b)| a == b).count();
                format!("Echo {{ gestellt: {gestellt:?}, zurueck: {} characters, as asked for the first {gleich} }}", klar.chars().count())
            }
            LaufFehler::Holen(HolFehler::UnsichereWeiterleitung(l)) => format!("Holen(UnsichereWeiterleitung({:?}))", ziel(l)),
            e => format!("{e:?}"),
        };
        crate::programm::ohne_zugang(&text.replace(['\n', '\r'], " ")).chars().take(GRUND_ZEICHEN).collect()
    }

    /// The kind of the reason alone, to count by.
    fn art(&self) -> String {
        match self {
            LaufFehler::Holen(HolFehler::Status(s)) => format!("Status({s})"),
            LaufFehler::Holen(HolFehler::SpaeterWieder(s)) => format!("SpaeterWieder({s})"),
            LaufFehler::Holen(e) => name(e),
            LaufFehler::Lesen(e) => name(e),
            e => name(e),
        }
    }
}

/// The name of a variant, without what it carries.
fn name(e: &impl std::fmt::Debug) -> String {
    format!("{e:?}").chars().take_while(|c| c.is_ascii_alphanumeric()).collect()
}

/// The most characters of a reason.
const GRUND_ZEICHEN: usize = 400;

/// Where a `Location` leads, for a reason: scheme, host and path. A foreign
/// server writes it and nothing holds it to the rules of an address, so an
/// `@` behind the first `/`, `?` or `#` may end an access with such a sign in
/// it, or stand in the path or the query of an address without one. Only
/// where what comes before can be no host, a colon without a port, is it
/// read as access; else neither host nor path is named.
fn ziel(location: &str) -> String {
    let schema_gilt = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let (schema, rest) = location.split_once("://").filter(|(s, _)| schema_gilt(s))
        .map_or((String::new(), location), |(s, r)| (format!("{s}://"), r));
    let vorn = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let hinten = &rest[vorn.len()..];
    let kein_port = |p: &str| !p.is_empty() && !p.bytes().all(|b| b.is_ascii_digit());
    let ort = match (vorn.rsplit_once('@'), hinten.rsplit_once('@')) {
        (None, None) => Some((rest, "")),
        (Some((_, wirt)), None) => Some((&rest[vorn.len() - wirt.len()..], "***@")),
        (None, Some((_, ab))) if vorn.split_once(':').is_some_and(|(_, p)| kein_port(p)) => Some((ab, "***@")),
        _ => None,
    };
    let Some((ort, zugang)) = ort else { return format!("{schema}***") };
    format!("{schema}{zugang}{}", ort.split(['?', '#', '&']).next().unwrap_or(""))
}

impl From<HolFehler> for LaufFehler {
    fn from(e: HolFehler) -> Self { LaufFehler::Holen(e) }
}

impl From<ReadError> for LaufFehler {
    fn from(e: ReadError) -> Self { LaufFehler::Lesen(e) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laufbericht {
    pub quelle: String,
    pub art: Art,
    pub gelesen: usize,
    pub version_vorher: i64,
    pub version_nachher: i64,
    pub dauer_ms: i64,
    pub ausgang: Result<(), LaufFehler>,
    /// The operator confirmed this run (`--bestaetigt`).
    pub bestaetigt: bool,
    /// Rows the catalog held live before a full pass whose popularity
    /// step it changed; new rows do not count. Two regular runs side by
    /// side measure how often the tenths move.
    pub stufen_gewechselt: usize,
    /// Gutenberg: the requests this code addressed to `www` and to the mirror.
    pub wege: Option<(usize, usize)>,
    /// A full pass read by scrape: advancedsearch `numFound` and the scrape
    /// `total` it counted against, when they differ. A cross check only.
    pub gegenprobe: Option<(usize, usize)>,
    /// Gutenberg: the records that failed, once the run knew its works.
    pub ausfaelle: Option<Ausfaelle>,
    /// Radio Browser: the servers that failed before one answered, with the
    /// kind of their error.
    pub uebergangen: Vec<(String, String)>,
}

/// The records a run asked for one by one and did not get.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ausfaelle {
    pub ausgefallen: usize,
    /// The records the run wants, asked or not.
    pub gesamt: usize,
    /// How many failed by which kind of error.
    pub gruende: BTreeMap<String, usize>,
}

/// What a pass leaves for the report beside its rows, also when it fails.
#[derive(Default)]
struct Notizen {
    wege: Option<(usize, usize)>,
    gegenprobe: Option<(usize, usize)>,
    ausfaelle: Option<Ausfaelle>,
    uebergangen: Vec<(String, String)>,
}

impl Laufbericht {
    /// The report of a run that ended before it could ask or write anything.
    pub fn ohne_lauf(quelle: &str, art: Art, bestaetigt: bool, grund: LaufFehler) -> Self {
        Laufbericht {
            quelle: quelle.into(), art, gelesen: 0, version_vorher: -1, version_nachher: -1, dauer_ms: 0,
            ausgang: Err(grund), bestaetigt, stufen_gewechselt: 0, wege: None, gegenprobe: None,
            ausfaelle: None, uebergangen: vec![],
        }
    }

    /// One line for the log: source, kind, records read, versions, time and
    /// outcome with its reason, and what the run left out or went past.
    /// Never any text of an answer (`LaufFehler::grund`).
    pub fn zeile(&self) -> String {
        let ausgang = match &self.ausgang {
            Ok(()) => "ok".to_string(),
            // A refusal of the bound on losses names the live rows and the
            // command that confirms the run.
            Err(LaufFehler::Gesperrt { grund, lebend }) => format!(
                "abgewiesen grund=Gesperrt({}) lebend={lebend} bestaetigen=\"maer-sync-abruf --bestaetigt {}\"",
                format!("{grund:?}").replace(['\n', '\r'], " "), self.quelle),
            Err(LaufFehler::Belegt) =>
                "abgewiesen grund=Belegt (another run holds the catalog; nothing fetched or written, later again)".into(),
            Err(e) => format!("abgewiesen grund={}", e.grund()),
        };
        let mut zeile = format!(
            "lauf quelle={} art={} gelesen={} version={}->{} dauer_ms={} ausgang={ausgang}",
            self.quelle, self.art.name(), self.gelesen, self.version_vorher, self.version_nachher, self.dauer_ms);
        zeile.push_str(&format!(" stufen_gewechselt={}", self.stufen_gewechselt));
        if let Some((numfound, total)) = self.gegenprobe {
            zeile.push_str(&format!(" gegenprobe numfound={numfound} total={total}"));
        }
        let liste = |v: Vec<String>| v.join(",");
        if !self.uebergangen.is_empty() {
            zeile.push_str(&format!(" uebergangen={}", liste(self.uebergangen.iter().map(|(s, g)| format!("{s}:{g}")).collect())));
        }
        if let Some(a) = &self.ausfaelle {
            zeile.push_str(&format!(" ausgefallen={}/{}", a.ausgefallen, a.gesamt));
            if !a.gruende.is_empty() {
                zeile.push_str(&format!(" ausfallgrund={}", liste(a.gruende.iter().map(|(g, n)| format!("{g}:{n}")).collect())));
            }
        }
        if let Some((www, spiegel)) = self.wege {
            zeile.push_str(&format!(" www={www} spiegel={spiegel}"));
        }
        if self.bestaetigt {
            zeile.push_str(" bestaetigt=ja");
        }
        zeile
    }
}

/// The catalog dump of Project Gutenberg on its mirror. A run asks the
/// mirror alone: the website `www.gutenberg.org` is for people, and its
/// terms block automated access (mirrors and catalog data excepted).
pub const GUTENBERG_KATALOG: &str = "https://gutenberg.pglaf.org/cache/epub/feeds/pg_catalog.csv";

/// The time limit of the dump alone. Measured 28.11.2026: the mirror sends
/// 23 to 31 KB/s, so the dump of about 21 MB takes some fifteen minutes.
/// Every other request keeps `netz::TIMEOUT_S`.
pub const GUTENBERG_KATALOG_GRENZE_S: u64 = 1800;

/// At most this many records of works in one run.
pub const GUTENBERG_RDF_DECKEL: usize = 2000;

/// The record of work `nummer` on the mirror.
pub fn gutenberg_rdf_url(nummer: &str) -> String {
    format!("https://gutenberg.pglaf.org/cache/epub/{nummer}/pg{nummer}.rdf")
}

/// The requests of one Gutenberg run, counted by the host of the address
/// this code asks; a redirect the net follows is not counted. The line of
/// the run names both counts.
struct GutenbergWeg {
    www: usize,
    spiegel: usize,
}

impl GutenbergWeg {
    fn hole<H: Holer, U: Uhr>(&mut self, netz: &mut Netz<H, U>, url: &str, grenze_s: u64)
        -> Result<Antwort, HolFehler> {
        if url.starts_with("https://www.gutenberg.org/") { self.www += 1 } else { self.spiegel += 1 }
        netz.get_mit_grenze(url, grenze_s)
    }
}

/// So many records in a row without any answer, and the mirror is taken as
/// gone: with every request at its own limit that is twenty minutes.
const OHNE_ANTWORT_GRENZE: usize = 10;

/// The full pass of Gutenberg: the dump, then the record of every work of
/// type `Sound`, one by one (the net keeps them a second apart). A
/// copyrighted work stays out. A failed record leaves a living work as the
/// last run had it and keeps a new one out, and is counted with its reason.
///
/// The run ends at the first record that shows it cannot succeed: the mirror
/// asks to come back later (429, or 503 with `Retry-After`), ten records in a
/// row got no answer, more than a tenth failed, or its time is over.
fn gutenberg_pass<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, katalog: &Katalog, notizen: &mut Notizen)
    -> Result<Vec<Row>, LaufFehler> {
    let mut weg = GutenbergWeg { www: 0, spiegel: 0 };
    let r = gutenberg_mit(netz, katalog, &mut weg, &mut notizen.ausfaelle);
    notizen.wege = Some((weg.www, weg.spiegel));
    r
}

fn gutenberg_mit<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, katalog: &Katalog, weg: &mut GutenbergWeg,
                                   ausfaelle: &mut Option<Ausfaelle>) -> Result<Vec<Row>, LaufFehler> {
    let dump = weg.hole(netz, GUTENBERG_KATALOG, GUTENBERG_KATALOG_GRENZE_S)?;
    let rows = gutenberg::rows_from_catalog(&dump.koerper)?;
    if rows.len() > GUTENBERG_RDF_DECKEL {
        return Err(LaufFehler::Deckel(format!("{} works of type Sound, at most {GUTENBERG_RDF_DECKEL} records a run", rows.len())));
    }
    let gesamt = rows.len();
    let aus = ausfaelle.insert(Ausfaelle { gesamt, ..Default::default() });
    let mut out = Vec::with_capacity(gesamt);
    let mut zahlen = BTreeMap::new();
    let mut behalten = BTreeMap::new();
    let mut ohne_antwort = 0;
    for mut r in rows {
        let nummer = r.id.trim_start_matches("gut:").to_string();
        let geholt = weg.hole(netz, &gutenberg_rdf_url(&nummer), TIMEOUT_S);
        // No failure of this record: the mirror or the clock ends the run.
        if let Err(e @ (HolFehler::SpaeterWieder(_) | HolFehler::Status(429) | HolFehler::Frist)) = geholt {
            return Err(e.into());
        }
        let stumm = matches!(geholt, Err(HolFehler::Zeit | HolFehler::Verbindung(_) | HolFehler::WirtUnbekannt));
        ohne_antwort = if stumm { ohne_antwort + 1 } else { 0 };
        let gelesen = geholt.map_err(LaufFehler::from)
            .and_then(|a| gutenberg::rdf_lesen(&a.koerper, &nummer).map_err(LaufFehler::from));
        match gelesen {
            Ok(rdf) => {
                match rdf.rechte {
                    Rechte::Copyrighted => continue,
                    Rechte::Pd => { r.rechte_kennung = "pd".into(); r.laden = true; }
                    Rechte::Andere => {}
                }
                if let Some(d) = rdf.downloads {
                    zahlen.insert(r.id.clone(), d);
                }
                out.push(r);
            }
            Err(e) => {
                aus.ausgefallen += 1;
                *aus.gruende.entry(e.art()).or_default() += 1;
                if aus.ausgefallen * 10 > gesamt {
                    return Err(LaufFehler::Ausfall { ausgefallen: aus.ausgefallen, gesamt });
                }
                if ohne_antwort >= OHNE_ANTWORT_GRENZE {
                    return Err(e);
                }
                let alt = katalog.stored("gutenberg", &r.id).map_err(|e| LaufFehler::Katalog(e.to_string()))?;
                if let Some(s) = alt.filter(|s| !s.geloescht) {
                    r.rechte_kennung = s.row.rechte_kennung;
                    r.rechte_url = s.row.rechte_url;
                    r.laden = s.row.laden;
                    behalten.insert(r.id.clone(), s.row.beliebt_stufe);
                    out.push(r);
                }
            }
        }
    }
    stufen(&mut out, &zahlen);
    for r in out.iter_mut() {
        if let Some(s) = behalten.get(&r.id) {
            r.beliebt_stufe = *s;
        }
    }
    Ok(out)
}

/// The query of a source of the index; shellac has none (shelves only).
pub fn base_query(quelle: &str) -> Option<&'static str> {
    match quelle {
        "librivox" => Some("collection:librivoxaudio"),
        // `mediatype:audio` without parentheses: archive.org states the
        // query back without them, and the count is the same (measured on
        // all twelve queries, 28.11.2026).
        "archive-buch" => Some("collection:audio_bookspoetry AND mediatype:audio"),
        "netlabel" => Some("collection:netlabels AND mediatype:audio"),
        "otr" => Some("collection:oldtimeradio AND mediatype:audio"),
        _ => None,
    }
}

/// The list of the theme shelves the program reads, as the app names them.
/// It belongs to the program; the vectors keep a copy for the device sides.
pub const REGALE_JSON: &str = include_str!("../regale.json");

/// The theme shelves of the app.
pub fn regale_der_app() -> Vec<Shelf> {
    let v: Value = serde_json::from_str(REGALE_JSON)
        .expect("regale.json is JSON");
    v["regale"].as_array().expect("regale.json lists shelves").iter()
        .map(|r| Shelf {
            schluessel: r["schluessel"].as_str().expect("a key").into(),
            schlagwort: r["schlagwort"].as_str().expect("a word").into(),
        })
        .collect()
}

fn shelf_query(s: &Shelf) -> String {
    format!("collection:georgeblood AND subject:\"{}\" AND mediatype:audio", s.schlagwort)
}

/// A UTC day as `YYYY-MM-DD` (civil from days, without a calendar crate).
pub fn datum(unix_s: i64) -> String {
    let z = unix_s.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn adv_url(q: &str, rows: usize, page: usize) -> String {
    let mut u = format!("{ADV}?q={}&rows={rows}&page={page}&output=json", encode(q));
    let fields: &[&str] = if rows == 0 { &["identifier"] } else { &FIELDS };
    for f in fields {
        u.push_str(&format!("&{}={}", encode("fl[]"), encode(f)));
    }
    u
}

fn scrape_url(q: &str, count: usize, cursor: Option<&str>) -> String {
    let mut u = format!("{SCRAPE}?q={}&fields={}&count={count}", encode(q), encode(&FIELDS.join(",")));
    if let Some(c) = cursor {
        u.push_str(&format!("&cursor={}", encode(c)));
    }
    u
}

fn parse(body: &[u8]) -> Result<Value, LaufFehler> {
    serde_json::from_slice(body).map_err(|e| LaufFehler::Lesen(ReadError::Unreadable(e.to_string())))
}

/// Whether the echo of a query is the query. archive.org masks the
/// characters of a query in its echo (the quote as `&quot;`, measured
/// 28.11.2026); the echo is unmasked in ONE pass over five entities, so
/// `&amp;quot;` stays `&quot;` and unequal, and anything else is compared
/// as it stands.
pub fn echo_gleich(gestellt: &str, zurueck: &str) -> bool {
    ohne_entitaeten(zurueck) == gestellt
}

/// The five entities of an echo unmasked, once.
fn ohne_entitaeten(zurueck: &str) -> String {
    const ENTITAETEN: [(&str, char); 5] = [("&quot;", '"'), ("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&#39;", '\'')];
    let mut klar = String::with_capacity(zurueck.len());
    let mut rest = zurueck;
    'aussen: while let Some(c) = rest.chars().next() {
        if c == '&' {
            for (e, z) in ENTITAETEN {
                if let Some(r) = rest.strip_prefix(e) {
                    klar.push(z);
                    rest = r;
                    continue 'aussen;
                }
            }
        }
        klar.push(c);
        rest = &rest[c.len_utf8()..];
    }
    klar
}

/// An advanced search page, its echo checked: (numFound, the answer bytes).
fn adv_page<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, q: &str, rows: usize, page: usize)
    -> Result<(usize, Vec<u8>), LaufFehler> {
    let a = netz.get(&adv_url(q, rows, page))?;
    let v = parse(&a.koerper)?;
    let echo = v.pointer("/responseHeader/params/query").and_then(Value::as_str).map(str::to_string);
    if !echo.as_deref().is_some_and(|z| echo_gleich(q, z)) {
        return Err(LaufFehler::Echo { gestellt: q.into(), zurueck: echo });
    }
    let n = v.pointer("/response/numFound").and_then(Value::as_u64)
        .ok_or_else(|| LaufFehler::Lesen(ReadError::Unreadable("no numFound".into())))?;
    Ok((n as usize, a.koerper))
}

/// Every record of an advanced search query, page by page, with the count.
fn adv_all<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, quelle: &str, q: &str, e: &Einstellungen, shelf: Option<&Shelf>,
                             zahlen: &mut BTreeMap<String, i64>) -> Result<Vec<Row>, LaufFehler> {
    let mut rows = vec![];
    let mut page = 1;
    loop {
        let (n, body) = adv_page(netz, q, e.adv_rows, page)?;
        if n > ADV_GRENZE {
            return Err(LaufFehler::Quelle(format!("advancedsearch answers {n} records, more than {ADV_GRENZE} are not read")));
        }
        let got = rows_from_answer(quelle, &body, e.kalenderjahr, shelf)?;
        zahlen.extend(downloads_from_answer(&body));
        let empty = got.is_empty();
        rows.extend(got);
        if rows.len() >= n || empty {
            check_count(&rows, n)?;
            return Ok(rows);
        }
        page += 1;
    }
}

fn check_count(rows: &[Row], erwartet: usize) -> Result<(), LaufFehler> {
    let eindeutig = rows.iter().map(|r| r.id.as_str()).collect::<BTreeSet<_>>().len();
    if rows.len() != erwartet || eindeutig != erwartet {
        return Err(LaufFehler::Zaehlung { erwartet, gelesen: rows.len(), eindeutig, toleranz: 0 });
    }
    Ok(())
}

impl From<MusopenFehler> for LaufFehler {
    fn from(e: MusopenFehler) -> Self {
        match e {
            MusopenFehler::Unreadable(s) => LaufFehler::Lesen(ReadError::Unreadable(s)),
            MusopenFehler::Maxlag(s) => LaufFehler::Holen(HolFehler::SpaeterWieder(s)),
        }
    }
}

/// The most pages a pass reads, whatever count the source states.
const SEITEN_GRENZE: usize = 1_000;

/// The pages `anzahl` entries may take at `je_seite` a page, and two more
/// for a count that moved.
fn seiten_deckel(anzahl: usize, je_seite: usize) -> usize {
    (anzahl.div_ceil(je_seite.max(1)).saturating_add(2)).min(SEITEN_GRENZE)
}

const COMMONS: &str = "https://commons.wikimedia.org/w/api.php";
/// Files per Commons page: `extmetadata` is heavy, Commons answers 50 well.
const COMMONS_SEITE: usize = 50;

fn commons_url(params: &[(&str, &str)]) -> String {
    let mut u = format!("{COMMONS}?action=query&format=json&formatversion=2&maxlag=5");
    for (k, v) in params {
        u.push_str(&format!("&{k}={}", encode(v)));
    }
    u
}

/// Both categories of Musopen in full; each counted against `categoryinfo`
/// (pages seen, media or not); a file in both is one row.
fn musopen_pass<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, e: &Einstellungen) -> Result<Vec<Row>, LaufFehler> {
    let mut rows: Vec<Row> = vec![];
    let mut ids = BTreeSet::new();
    let seite = e.adv_rows.min(COMMONS_SEITE).max(1);
    let limit = seite.to_string();
    for cat in musopen::KATEGORIEN {
        let a = netz.get(&commons_url(&[("prop", "categoryinfo"), ("titles", cat)]))?;
        let v = parse(&a.koerper)?;
        if v.pointer("/error/code").and_then(Value::as_str) == Some("maxlag") {
            musopen::rows_from_answer(&a.koerper)?;
        }
        let files = v.pointer("/query/pages/0/categoryinfo/files").and_then(Value::as_u64)
            .ok_or_else(|| LaufFehler::Lesen(ReadError::Unreadable(format!("no count for {cat}"))))? as usize;
        let mut seen = 0;
        let mut weiter: Option<String> = None;
        // A cursor that came back, or a page above the cap, ends the pass.
        let deckel = seiten_deckel(files, seite);
        let mut seiten = 0;
        let mut cursors = BTreeSet::new();
        loop {
            seiten += 1;
            let mut p = vec![("generator", "categorymembers"), ("gcmtitle", cat), ("gcmtype", "file"),
                             ("gcmlimit", limit.as_str()), ("prop", "videoinfo"), ("viprop", "url|size|mime|derivatives|extmetadata")];
            if let Some(w) = weiter.as_deref() { p.push(("gcmcontinue", w)); }
            let a = netz.get(&commons_url(&p))?;
            let s = musopen::rows_from_answer(&a.koerper)?;
            seen += s.gesehen;
            if seen > files {
                return Err(LaufFehler::Zaehlung { erwartet: files, gelesen: seen, eindeutig: rows.len(), toleranz: 0 });
            }
            for r in s.zeilen {
                if ids.insert(r.id.clone()) { rows.push(r); }
            }
            let Some(w) = s.weiter else { break };
            if !cursors.insert(w.clone()) {
                return Err(LaufFehler::Seiten(format!("{cat}: a cursor came back after {seiten} pages")));
            }
            if seiten > deckel {
                return Err(LaufFehler::Seiten(format!("{cat}: more than {deckel} pages for {files} files")));
            }
            weiter = Some(w);
        }
        if seen != files {
            return Err(LaufFehler::Zaehlung { erwartet: files, gelesen: seen, eindeutig: rows.len(), toleranz: 0 });
        }
    }
    Ok(rows)
}

/// The server a pass of Radio Browser stays with, and those it went past.
struct RadioWeg<'a> {
    server: Option<&'static str>,
    uebergangen: &'a mut Vec<(String, String)>,
}

/// GET a path on the first server of the list that answers, and stay there.
/// A server that asks to come back later ends the search: the next name of
/// the list is the same machine.
fn radio_get<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, weg: &mut RadioWeg, path: &str) -> Result<Vec<u8>, LaufFehler> {
    if let Some(s) = weg.server {
        return Ok(netz.get(&format!("{s}{path}"))?.koerper);
    }
    let mut fehler = vec![];
    for s in radio::SERVER {
        match netz.get(&format!("{s}{path}")) {
            Ok(a) => { weg.server = Some(s); return Ok(a.koerper); }
            Err(e @ (HolFehler::SpaeterWieder(_) | HolFehler::Status(429) | HolFehler::Frist)) => return Err(e.into()),
            Err(e) => {
                weg.uebergangen.push((s.trim_start_matches("https://").into(), LaufFehler::Holen(e.clone()).art()));
                fehler.push(e);
            }
        }
    }
    Err(LaufFehler::Holen(gewichtigster(fehler)))
}

fn radio_count<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, weg: &mut RadioWeg) -> Result<usize, LaufFehler> {
    let v = parse(&radio_get(netz, weg, "/json/stats")?)?;
    let n = |k: &str| v.get(k).and_then(Value::as_u64).ok_or_else(|| LaufFehler::Lesen(ReadError::Unreadable(format!("no {k} in the statistics"))));
    // `stations` counts only the stations that are not broken: exactly what
    // the pages with `hidebroken=true` list.
    Ok(n("stations")? as usize)
}

/// How far the distinct stations may stand off the statistics: a
/// thousandth of the count, rounded down (0 below a thousand).
pub fn radio_toleranz(erwartet: usize) -> usize {
    erwartet / 1000
}

/// All stations in pages of `adv_rows`, ordered by uuid; counted against the
/// statistics (`stations`, which leaves the broken out). A uuid on two pages (a station moved
/// while paging) repeats the pass once, then refuses.
fn radio_pass<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, e: &Einstellungen, zahlen: &mut BTreeMap<String, i64>,
                                uebergangen: &mut Vec<(String, String)>) -> Result<Vec<Row>, LaufFehler> {
    let mut weg = RadioWeg { server: None, uebergangen };
    let limit = e.adv_rows;
    for versuch in 0..2 {
        let erwartet = radio_count(netz, &mut weg)?;
        let mut rows = vec![];
        let mut uuids = BTreeSet::new();
        let mut doppelt = false;
        let mut offset = 0;
        // A page above the cap ends the pass (a server that ignores the
        // offset would page on without end).
        let deckel = seiten_deckel(erwartet, limit);
        let mut seiten = 0;
        loop {
            seiten += 1;
            let body = radio_get(netz, &mut weg,
                &format!("/json/stations?offset={offset}&limit={limit}&hidebroken=true&order=stationuuid"))?;
            let s = radio::rows_from_page(&body)?;
            zahlen.extend(radio::votes_from_page(&body));
            for u in &s.uuids {
                if !uuids.insert(u.clone()) { doppelt = true; }
            }
            rows.extend(s.zeilen);
            if s.roh < limit { break; }
            if seiten > deckel {
                return Err(LaufFehler::Seiten(format!("more than {deckel} pages for {erwartet} stations")));
            }
            offset += limit;
        }
        if doppelt {
            if versuch == 0 { continue; }
            return Err(LaufFehler::Zaehlung { erwartet, gelesen: rows.len(), eindeutig: uuids.len(), toleranz: 0 });
        }
        // The distinct uuids, not the rows kept, against the statistics: the
        // reader drops entries it cannot play. Measured 28.11.2026, twice in
        // a row: the statistics count one station fewer than the pages list,
        // so a list may stand a thousandth off its count, either way.
        let passt = |n: usize| uuids.len().abs_diff(n) <= radio_toleranz(n);
        if !passt(erwartet) {
            let again = radio_count(netz, &mut weg)?;
            if !passt(again) {
                return Err(LaufFehler::Zaehlung { erwartet: again, gelesen: rows.len(), eindeutig: uuids.len(),
                                                  toleranz: radio_toleranz(again) });
            }
        }
        return Ok(rows);
    }
    unreachable!("the loop returns in its second pass")
}

/// A full pass sees every row of the source, so it alone sets the steps.
fn full_pass<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, quelle: &str, e: &Einstellungen,
                               notizen: &mut Notizen) -> Result<Vec<Row>, LaufFehler> {
    let mut zahlen = BTreeMap::new();
    let mut rows = full_rows(netz, quelle, e, &mut zahlen, notizen)?;
    stufen(&mut rows, &zahlen);
    Ok(rows)
}

fn full_rows<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, quelle: &str, e: &Einstellungen,
                               zahlen: &mut BTreeMap<String, i64>, notizen: &mut Notizen)
                               -> Result<Vec<Row>, LaufFehler> {
    match quelle {
        "musopen" => return musopen_pass(netz, e),
        "radio" => return radio_pass(netz, e, zahlen, &mut notizen.uebergangen),
        _ => {}
    }
    if quelle == "schellack" {
        let mut parts = vec![];
        for s in regale_der_app() {
            parts.push(adv_all(netz, quelle, &shelf_query(&s), e, Some(&s), zahlen)?);
        }
        return Ok(merge_shelves(parts));
    }
    let q = base_query(quelle).ok_or_else(|| LaufFehler::Quelle(quelle.into()))?;
    // advancedsearch is asked for its echo and its count, a cross check only:
    // its index and the scrape index of archive.org may disagree (21989 and
    // 21988 on librivox, measured 02.12.2026). The pass counts against the
    // scrape answer it reads.
    let (numfound, _) = adv_page(netz, q, 0, 1)?;
    let mut rows = vec![];
    let mut cursor: Option<String> = None;
    let mut n = None;
    // An empty page may carry a cursor, so the rows alone do not end the
    // pass: a cursor that came back does, or a page above the cap.
    let mut cursors = BTreeSet::new();
    let mut seiten = 0;
    loop {
        seiten += 1;
        let a = netz.get(&scrape_url(q, e.scrape_count, cursor.as_deref()))?;
        let v = parse(&a.koerper)?;
        // The total of a page is the rest from its cursor on: only the
        // first page names the count of the pass.
        if n.is_none() {
            n = Some(scrape_total(&v)?);
        }
        rows.extend(rows_from_answer(quelle, &a.koerper, e.kalenderjahr, None)?);
        zahlen.extend(downloads_from_answer(&a.koerper));
        cursor = v.get("cursor").and_then(Value::as_str).map(str::to_string);
        if cursor.is_none() {
            break;
        }
        if rows.len() > n.unwrap_or(0) {
            break; // more than counted: the check below refuses it
        }
        if !cursors.insert(cursor.clone()) {
            return Err(LaufFehler::Seiten(format!("a cursor came back after {seiten} pages")));
        }
        let deckel = scrape_deckel(n.unwrap_or(0), e.scrape_count);
        if seiten > deckel {
            return Err(LaufFehler::Seiten(format!("more than {deckel} pages for {} records", n.unwrap_or(0))));
        }
    }
    let mut n = n.expect("the first page was read");
    // A record added while the pages were read: count again, and the pass
    // stands if it matches the second count.
    if rows.len() != n {
        let a = netz.get(&scrape_url(q, SCRAPE_ZAEHLEN, None))?;
        n = scrape_total(&parse(&a.koerper)?)?;
    }
    if numfound != n {
        notizen.gegenprobe = Some((numfound, n));
    }
    check_count(&rows, n)?;
    let grenze = gegenprobe_grenze(n);
    if numfound.abs_diff(n) > grenze {
        return Err(LaufFehler::Gegenprobe { numfound, total: n, grenze });
    }
    Ok(rows)
}

/// The scrape pages a pass may take: ten times those its count fills, and
/// ten more. Measured are full pages only (LibriVox, three pages); whether
/// a page may come shorter than asked is not, so the cap leaves room for it.
fn scrape_deckel(total: usize, je_seite: usize) -> usize {
    total.div_ceil(je_seite.max(1)).saturating_mul(10).saturating_add(10).min(SEITEN_GRENZE)
}

/// How far numFound may stand off the scrape total before a full pass is
/// refused: 10 records or a thousandth of the total, whichever is more.
/// Measured 02.12.2026 on the four scrape sources at 02:47, 11:35 and
/// 11:45: never more than one, either way.
pub fn gegenprobe_grenze(total: usize) -> usize {
    (total / 1000).max(10)
}

/// The page asked for a count alone. Not 100: measured 02.12.2026 11:35 on
/// librivox, twice, scrape answers count=100 with one foreign record,
/// total=1 and no cursor; 101, 200, 500, 999, 1000 and 10000 hold, and
/// 1000 gave the right total on all four scrape sources at 11:35 and 11:45.
const SCRAPE_ZAEHLEN: usize = 1000;

/// The `total` of a scrape answer.
fn scrape_total(v: &Value) -> Result<usize, LaufFehler> {
    v.get("total").and_then(Value::as_u64).map(|t| t as usize)
        .ok_or_else(|| LaufFehler::Lesen(ReadError::Unreadable("no total in the scrape answer".into())))
}

/// A shellac delta sees a record only on the shelves it was added to again;
/// the shelves the catalog already knows for it stay (a full pass resets
/// them). `stored` answers the shelves the catalog holds for a live id; a
/// record that was gone keeps none. A read
/// that fails refuses the delta: taken as a row that was never there, the
/// record would lose its known shelves.
pub fn keep_known_shelves<F>(rows: &mut [Row], mut stored: F) -> Result<(), LaufFehler>
where
    F: FnMut(&str) -> Result<Option<Vec<String>>, KatalogError>,
{
    for r in rows.iter_mut() {
        if let Some(old) = stored(&r.id).map_err(|e| LaufFehler::Katalog(e.to_string()))? {
            for k in old {
                if !r.reihen.contains(&k) {
                    r.reihen.push(k);
                }
            }
            r.reihen.sort();
        }
    }
    Ok(())
}

fn delta<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, katalog: &Katalog, quelle: &str, e: &Einstellungen)
    -> Result<Vec<Row>, LaufFehler> {
    let k = |e: maer_sync::katalog::KatalogError| LaufFehler::Katalog(e.to_string());
    let last = [katalog.last_run(quelle, "voll").map_err(k)?, katalog.last_run(quelle, "delta").map_err(k)?]
        .into_iter().flatten().max()
        .ok_or_else(|| LaufFehler::Quelle(format!("{quelle}: a delta without a full pass")))?;
    // The bound in the form archive.org states back: a time with masked
    // colons and an open upper end (measured 02.12.2026 on four forms; only
    // this one came back as asked, the count was the same for all).
    let since = format!(" AND addeddate:[{}T00\\:00\\:00Z TO *]", datum(last - DELTA_S));
    if quelle == "schellack" {
        let mut parts = vec![];
        for s in regale_der_app() {
            parts.push(adv_all(netz, quelle, &format!("{}{since}", shelf_query(&s)), e, Some(&s), &mut BTreeMap::new())?);
        }
        let mut rows = merge_shelves(parts);
        keep_known_shelves(&mut rows, |id| {
            Ok(katalog.stored(quelle, id)?.filter(|s| !s.geloescht).map(|s| s.row.reihen))
        })?;
        return Ok(rows);
    }
    let q = base_query(quelle).ok_or_else(|| LaufFehler::Quelle(quelle.into()))?;
    adv_all(netz, quelle, &format!("{q}{since}"), e, None, &mut BTreeMap::new())
}

/// Run one source once and report it. Nothing is written unless the whole
/// run succeeded.
pub fn lauf<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, katalog: &mut Katalog, quelle: &str, art: Art,
                              e: &Einstellungen) -> Laufbericht {
    lauf_mit(netz, katalog, quelle, art, e, false)
}

/// A full pass of one source that the operator confirmed: it may empty the
/// source or delete more live rows than the catalog allows a run on its own.
/// The sign holds for this run only.
pub fn lauf_bestaetigt<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, katalog: &mut Katalog, quelle: &str,
                                         e: &Einstellungen) -> Laufbericht {
    lauf_mit(netz, katalog, quelle, Art::Voll, e, true)
}

fn lauf_mit<H: Holer, U: Uhr>(netz: &mut Netz<H, U>, katalog: &mut Katalog, quelle: &str, art: Art,
                              e: &Einstellungen, bestaetigt: bool) -> Laufbericht {
    let start = netz.uhr.jetzt_ms();
    let vorher = katalog.version(quelle).unwrap_or(-1);
    let mut gelesen = 0;
    let mut stufen_gewechselt = 0;
    let mut notizen = Notizen::default();
    netz.frist_ms = Some(start + LAUF_GRENZE_S * 1000);
    let ausgang = (|| -> Result<(), LaufFehler> {
        // Musopen and Radio Browser have no delta: their day is a full pass.
        let voll = art == Art::Voll || OHNE_DELTA.contains(&quelle);
        // Gutenberg has no delta: a due one asks nothing and keeps its time.
        if quelle == "gutenberg" && !voll {
            let k = |e: maer_sync::katalog::KatalogError| LaufFehler::Katalog(e.to_string());
            katalog.set_last_run(quelle, art.name(), netz.uhr.jetzt_ms().div_euclid(1000)).map_err(k)?;
            return Ok(());
        }
        let rows = if quelle == "gutenberg" { gutenberg_pass(netz, katalog, &mut notizen)? }
            else if voll { full_pass(netz, quelle, e, &mut notizen)? } else { delta(netz, katalog, quelle, e)? };
        gelesen = rows.len();
        let k = |e: maer_sync::katalog::KatalogError| LaufFehler::Katalog(e.to_string());
        if voll {
            let vorher = katalog.stufen(quelle).map_err(k)?;
            if let Err(err) = katalog.write_run(quelle, &rows, bestaetigt) {
                return Err(sperre(katalog, quelle, err));
            }
            stufen_gewechselt = rows.iter()
                .filter(|r| vorher.get(&r.id).is_some_and(|s| *s != r.beliebt_stufe))
                .count();
        } else {
            katalog.write_delta(quelle, &rows).map_err(k)?;
        }
        katalog.set_last_run(quelle, art.name(), netz.uhr.jetzt_ms().div_euclid(1000)).map_err(k)?;
        Ok(())
    })();
    netz.frist_ms = None;
    let Notizen { wege, gegenprobe, ausfaelle, uebergangen } = notizen;
    Laufbericht {
        quelle: quelle.into(),
        art,
        gelesen,
        version_vorher: vorher,
        version_nachher: katalog.version(quelle).unwrap_or(-1),
        dauer_ms: netz.uhr.jetzt_ms() - start,
        ausgang,
        bestaetigt,
        stufen_gewechselt,
        wege,
        gegenprobe,
        ausfaelle,
        uebergangen,
    }
}

/// A refusal of the bound on losses becomes `Gesperrt` with the live rows
/// the catalog holds; any other error stays a catalog error.
fn sperre(katalog: &Katalog, quelle: &str, err: KatalogError) -> LaufFehler {
    let lebend = match &err {
        KatalogError::MassDelete { live, .. } => Ok(*live),
        KatalogError::EmptyRun => live_rows(katalog, quelle),
        _ => return LaufFehler::Katalog(err.to_string()),
    };
    match lebend {
        Ok(lebend) => LaufFehler::Gesperrt { grund: err.to_string(), lebend },
        Err(e) => LaufFehler::Katalog(format!("{err}; the live rows cannot be counted: {e}")),
    }
}

fn live_rows(katalog: &Katalog, quelle: &str) -> Result<usize, KatalogError> {
    let mut n = 0;
    let mut nach: Option<String> = None;
    loop {
        let p = katalog.full(quelle, nach.as_deref(), MAX_PAGE)?;
        n += p.zeilen.len();
        match p.weiter {
            Some(w) => nach = Some(w),
            None => return Ok(n),
        }
    }
}

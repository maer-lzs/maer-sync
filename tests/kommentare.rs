// Mär — an audio player for self-hosted open ecosystems
// Copyright (C) 2026 Laurenz Schröder
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms apply — see LICENSE-ADDITIONAL-TERMS

//! A comment says what the code does and, where it is not obvious, why it has
//! to. This fence refuses a short reference code (a capital K with a number)
//! and a reference to a choice by its date, its code or who made it; the date of
//! a measurement may stay. tests/test_comments.py refuses further forms, in more
//! kinds of files.

fn code_tokens(line: &str) -> Vec<String> {
    // A capital K, one or more digits, an optional small letter, an optional
    // dash and digits, standing as a word of its own.
    let b = line.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let start_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if start_ok && b[i] == b'K' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() { j += 1; }
            if j < b.len() && b[j].is_ascii_lowercase() { j += 1; }
            if j + 1 < b.len() && b[j] == b'-' && b[j + 1].is_ascii_digit() {
                j += 1;
                while j < b.len() && b[j].is_ascii_digit() { j += 1; }
            }
            let end_ok = j == b.len() || !(b[j].is_ascii_alphanumeric() || b[j] == b'_');
            // The short name of Kubernetes has the form of a code and is none.
            if end_ok && &line[i..j] != "K8s" { out.push(line[i..j].to_string()); }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// A date as "25.11.2026" or "2026-11-25".
fn has_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |i: usize, n: usize| i + n <= b.len() && b[i..i + n].iter().all(u8::is_ascii_digit);
    (0..b.len()).any(|i| {
        (digits(i, 4) && i + 10 <= b.len() && b[i + 4] == b'-' && digits(i + 5, 2) && b[i + 7] == b'-' && digits(i + 8, 2))
            || ((digits(i, 1) || digits(i, 2)) && {
                let d = if digits(i, 2) { 2 } else { 1 };
                i + d + 1 < b.len() && b[i + d] == b'.' && {
                    let j = i + d + 1;
                    let m = if digits(j, 2) { 2 } else if digits(j, 1) { 1 } else { 0 };
                    m > 0 && j + m < b.len() && b[j + m] == b'.' && digits(j + m + 1, 4)
                }
            })
    })
}

/// How a file writes its comments.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Rust, Hash, Python, Source }

/// The kind of a file by its name, or none for a file without comments.
fn kind_of(name: &str) -> Option<Kind> {
    match name.rsplit_once('.').map(|(_, ending)| ending) {
        Some("rs") => Some(Kind::Rust),
        Some("py") => Some(Kind::Python),
        Some("sh" | "toml" | "yml" | "yaml" | "service" | "timer" | "gitignore") => Some(Kind::Hash),
        // JSON has no comment; the key `_quelle` says where the data is from.
        Some("json") => Some(Kind::Source),
        None if ["Dockerfile", "commit-msg", "pre-commit", "pre-push"].contains(&name) => Some(Kind::Hash),
        _ => None,
    }
}

/// The end of a string that starts at `i`, behind its last quote.
fn end_of_string(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() && b[j] != b'"' { j += if b[j] == b'\\' { 2 } else { 1 }; }
    (j + 1).min(b.len())
}

/// The comments of Rust source, each line of one with its number. Slashes in
/// a string are no comment, and block comments may lie inside each other.
fn rust_comments(text: &str) -> Vec<(usize, String)> {
    let b = text.as_bytes();
    let mut spans = vec![];
    let mut i = 0;
    while i < b.len() {
        let rest = &b[i..];
        let start = i;
        if rest.starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' { i += 1; }
            spans.push((start, i));
        } else if rest.starts_with(b"/*") {
            let mut depth = 0;
            while i < b.len() {
                if b[i..].starts_with(b"/*") { depth += 1; i += 2; }
                else if b[i..].starts_with(b"*/") { depth -= 1; i += 2; if depth == 0 { break; } }
                else { i += 1; }
            }
            spans.push((start, i.min(b.len())));
        } else if b[i] == b'r' && rest[1..].iter().find(|c| **c != b'#') == Some(&b'"') {
            let hashes = rest[1..].iter().take_while(|c| **c == b'#').count();
            let close = format!("\"{}", "#".repeat(hashes));
            i += hashes + 2;
            while i < b.len() && !b[i..].starts_with(close.as_bytes()) { i += 1; }
            i += close.len();
        } else if b[i] == b'"' {
            i = end_of_string(b, i);
        } else if rest.starts_with(b"'\"'") || rest.starts_with(b"'\\\"'") {
            i += if rest[1] == b'\\' { 4 } else { 3 };
        } else {
            i += 1;
        }
    }
    spans.iter().flat_map(|&(from, to)| {
        let first = text[..from].matches('\n').count() + 1;
        text[from..to].split('\n').enumerate().map(move |(n, l)| (first + n, l.trim().to_string())).collect::<Vec<_>>()
    }).collect()
}

/// Everything a file says in comments, as (line, text). For the hash kinds
/// this reads a hash behind white space even in a string, and in Python every
/// text in three quotes: one line too many is looked at rather than one too few.
fn comments(kind: Kind, text: &str) -> Vec<(usize, String)> {
    if kind == Kind::Rust { return rust_comments(text); }
    let mut out = vec![];
    let mut inside = false;
    for (n, line) in text.lines().enumerate() {
        let hash = line.char_indices().find(|&(i, c)| c == '#' && (i == 0 || line[..i].ends_with(char::is_whitespace)));
        let quotes = line.matches("\"\"\"").count() + line.matches("\'\'\'").count();
        let found = match kind {
            Kind::Source => line.trim_start().starts_with("\"_quelle\"").then_some(line),
            Kind::Python if inside || quotes > 0 => Some(line),
            _ => hash.map(|(i, _)| &line[i..]),
        };
        if quotes % 2 == 1 { inside = !inside; }
        if let Some(c) = found { out.push((n + 1, c.trim().to_string())); }
    }
    out
}

/// What the comments of a text may not carry, as (line, what).
fn faults(kind: Kind, text: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    for (n, c) in comments(kind, text) {
        let low = c.to_lowercase();
        out.extend(code_tokens(&c).into_iter().map(|code| (n, code)));
        // A reference to a decision: the word with a date, or who decided.
        let word = low.contains("decision") || low.contains("decided") || low.contains("entscheid");
        let who = low.contains("operator's decision") || low.contains("decision of the operator") || low.contains("operator decided");
        // ... or a decision named by its code, a letter and a number.
        let coded = low.split("decision d").skip(1).any(|r| r.starts_with(|c: char| c.is_ascii_digit()));
        // The German noun "Entscheid" names a decision taken somewhere
        // else; "Entscheidung" and "entscheidet" say what code decides.
        let german = low.match_indices("entscheid").any(|(i, m)| !low[i + m.len()..].starts_with(|c: char| c.is_alphabetic()));
        if who || coded || german || (word && has_date(&low)) { out.push((n, "decision".to_string())); }
    }
    out
}

/// Every file of the tree that can carry a comment, at any depth. Build
/// output and the licence texts of others are not of this repository.
fn files(root: &std::path::Path) -> Vec<(String, Kind)> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                if ![".git", ".venv", "ziel", "target", "__pycache__", "lizenzen"].contains(&name.as_str()) { stack.push(p); }
            } else if let Some(kind) = kind_of(&name) {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), kind));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn comments_carry_no_order_codes_and_no_decisions() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = files(root);
    // One file of every place and kind, so a walk that stops short is red.
    for (name, kind) in [("src/main.rs", Kind::Rust), ("abruf/tests/archiv/mod.rs", Kind::Rust), ("Dockerfile", Kind::Hash),
                         ("abruf/Cargo.toml", Kind::Hash), (".forgejo/workflows/ci.yml", Kind::Hash), ("compose.yaml", Kind::Hash),
                         ("werkzeug/haken/pre-push", Kind::Hash), ("werkzeug/haken/rules.py", Kind::Python),
                         ("werkzeug/meldung/maer-sync-meldung.timer", Kind::Hash), ("abruf/regale.json", Kind::Source),
                         ("vektoren/katalog/schellack/regale.json", Kind::Source)] {
        assert!(read.contains(&(name.to_string(), kind)), "{name} was not read as {kind:?}");
    }
    let mut found = vec![];
    for (name, kind) in read.iter().filter(|(name, _)| name != "tests/kommentare.rs") {
        let text = std::fs::read_to_string(root.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        found.extend(faults(*kind, &text).into_iter().map(|(n, what)| format!("{name}:{n} {what}")));
    }
    assert!(found.is_empty(), "{} comment lines:\n{}", found.len(), found.join("\n"));
}

#[test]
fn a_decision_is_found_wherever_a_file_can_carry_a_comment() {
    let mark = "decision of 25.11.2026";
    for (kind, text, line) in [
        (Kind::Rust, "// decision of 25.11.2026", 1),
        (Kind::Rust, "let a = 1; // decision of 25.11.2026", 1),
        (Kind::Rust, "let a = '\"'; // decision of 25.11.2026", 1),
        (Kind::Rust, "let a = \"https://a.b\"; // decision of 25.11.2026", 1),
        (Kind::Rust, "/* one\n   /* two */\n   decision of 25.11.2026 */", 3),
        (Kind::Hash, "a = 1\n# decision of 25.11.2026", 2),
        (Kind::Hash, "x = 1  # decision of 25.11.2026", 1),
        (Kind::Python, "x = 1  # decision of 25.11.2026", 1),
        (Kind::Python, "def a():\n    \"\"\"One.\n\n    The decision of 25.11.2026.\n    \"\"\"", 4),
        (Kind::Source, "{\n \"_quelle\": \"the app; decision of 25.11.2026\"\n}", 2),
    ] {
        assert_eq!(faults(kind, text), [(line, "decision".to_string())], "{kind:?}: {text}");
        assert!(text.contains(mark));
    }
    assert_eq!(faults(Kind::Hash, "# as K3a-4 says"), [(1, "K3a-4".to_string())]);
}

#[test]
fn text_that_is_no_comment_is_left_alone() {
    for (kind, text) in [
        (Kind::Rust, "let a = \"// decision of 25.11.2026\";"),
        (Kind::Rust, "let a = r#\"one \" two // decision of 25.11.2026\"#; let b = \"*/*\";\nlet decision = \"25.11.2026\";"),
        (Kind::Rust, "// The reader decides by the date 25.11.2026."),
        (Kind::Hash, "decision: 25.11.2026"),
        (Kind::Python, "\"\"\"One line.\"\"\"\ndecision = \"25.11.2026\""),
        (Kind::Source, "{\n \"title\": \"The decision of 25.11.2026\"\n}"),
    ] {
        assert_eq!(faults(kind, text), [], "{kind:?}: {text}");
    }
}

#[test]
fn codes_and_dates_are_told_from_other_words() {
    assert_eq!(code_tokens("// K3a-4 and K3c, not K3add or XK3"), vec!["K3a-4", "K3c"]);
    assert_eq!(code_tokens("// see K10"), vec!["K10"]);
    assert!(code_tokens("// Kotlin 3, K-pop and K8s").is_empty());
    assert!(has_date("decision of 25.11.2026") && has_date("2026-11-25") && !has_date("version 6.2"));
}

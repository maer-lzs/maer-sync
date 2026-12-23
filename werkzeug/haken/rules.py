#!/usr/bin/env python3
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""The rules every commit of this repository keeps, in one place.

`rules.py msg <file>` reads a commit message, `rules.py staged` the staged
change, never the working tree, `rules.py commit <hash>` a made commit: its
content, its stored message and its headers. `rules.py checkout <tree>` says
where the files of this checkout differ from a tree. Each prints what breaks a
rule, one line each, and exits 1; a clean change exits 0. A rule that cannot be checked
refuses with its reason: an unchecked commit is not a clean one.

English is an approximation: umlauts and a list of German function words,
two hits make a German line.

A refusal names the place, a path and a line number, and never repeats the
line: it may hold the value it is refused for.
"""
import hashlib
import io
import os
import re
import subprocess
import sys
import tokenize
import tomllib

AUTHORS = {"lzs <352619651+maer-lzs@users.noreply.github.com>"}
TEMP_ROOTS = ("/private/tmp/", "/tmp/", "/private/var/folders/", "/var/folders/", "/var/tmp/")


# git shows an object as it is stored and as a push sends it: no replacement,
# no graft, no history cut short by the caller, and no environment that moves a
# difference or reads a path as a pattern. The hooks and the gate on the server
# set the same for themselves.
NOT_HANDED_ON = {"GIT_SHALLOW_FILE", "GIT_REPLACE_REF_BASE", "GIT_DIFF_OPTS", "GIT_EXTERNAL_DIFF", "GIT_ATTR_SOURCE",
                 "GIT_LITERAL_PATHSPECS", "GIT_GLOB_PATHSPECS", "GIT_NOGLOB_PATHSPECS", "GIT_ICASE_PATHSPECS"}
ENVIRONMENT = {**{name: value for name, value in os.environ.items() if name not in NOT_HANDED_ON},
               "GIT_NO_REPLACE_OBJECTS": "1", "GIT_GRAFT_FILE": "/dev/null/none"}


def git_bytes(*args, at=None):
    """The answer as git gives it, asked at the top of the repository. Paths
    are read as they are written, never as patterns."""
    out = subprocess.run(["git", "--literal-pathspecs", *args], capture_output=True, env=ENVIRONMENT, cwd=at or ROOT)
    return out.returncode, out.stdout


def git(*args, at=None):
    rc, out = git_bytes(*args, at=at)
    return rc, out.decode("utf-8", "surrogateescape")


def top():
    rc, out = git("rev-parse", "--show-toplevel", at=".")
    if rc != 0:
        raise SystemExit("rules.py: not inside a repository")
    return out.strip()


def read_list(path, what):
    try:
        with open(path, encoding="utf-8") as handle:
            lines = handle.read().splitlines()
    except OSError:
        raise SystemExit(f"rules.py: the {what} is missing: {path}")
    entries = [line.split(" # ", 1)[0].strip() for line in lines
               if line.strip() and not line.startswith("#")]
    if not entries:
        raise SystemExit(f"rules.py: the {what} is empty: {path}")
    return entries


ROOT = top()
NAMES = read_list(os.path.join(ROOT, "tests", "role-names.txt"), "list of names")
ALLOWED_PHRASES = read_list(os.path.join(ROOT, "tests", "role-names-allowed.txt"), "list of allowed phrases")


# Where a word begins and ends inside an identifier, as identifiers are
# usually split: between a small and a capital letter (appName, nameFixtures),
# and between two capitals when a small letter follows the second (XMLName,
# NAMEFixtures). The case of each letter is read by the string methods, so the
# boundaries hold in any script, not only in ASCII.
def starts_word(text, start):
    if start == 0 or not text[start - 1].isalpha():
        return True
    before, first = text[start - 1], text[start]
    if before.islower() and first.isupper():
        return True
    return before.isupper() and first.isupper() and start + 1 < len(text) and text[start + 1].islower()


def ends_word(text, end):
    if end == len(text) or not text[end].isalpha():
        return True
    last, after = text[end - 1], text[end]
    if last.islower() and after.isupper():
        return True
    return last.isupper() and after.isupper() and end + 1 < len(text) and text[end + 1].islower()


class NameFinder:
    """A name of the list counts where it stands as a word of its own: no
    letter right before or after it, or a word boundary inside an identifier.
    Inside a longer word it does not count. Only the name itself ignores
    case. The fence tests/test_role_names.py uses this finder too."""

    def __init__(self, names):
        # A lookahead finds every start, so a match that fails its boundaries
        # does not hide a later one that overlaps it.
        self.each = [re.compile("(?=(" + re.escape(name) + "))", re.I) for name in names]

    def search(self, text):
        for pattern in self.each:
            for match in pattern.finditer(text):
                start, end = match.span(1)
                if starts_word(text, start) and ends_word(text, end):
                    return True
        return False


ROLES = NameFinder(NAMES)
# A trailer names a tool or a session, a sentence that begins alike does not.
TRAILER = re.compile(r"^(co-authored-by|signed-off-by: claude|claude-session:"
                     r"|[^A-Za-z\n]*generated with (\[|https?:|claude))", re.I | re.M)
# A channel code: a single capital, digits or not, and short parts behind
# dashes, with a digit somewhere or all in capitals; or two capitals and a
# number of up to three digits, with parts in capitals between them or not.
# Standards have longer names or longer numbers; the few of the same form are
# in TECHNICAL.
CHANNEL_CODE = re.compile(r"(^|[^A-Za-z0-9-])((?=[A-Za-z0-9-]*[0-9])[A-Z][0-9]{0,3}(-[A-Za-z0-9]{1,6})+"
                          r"|[A-Z](-[A-Z]{2,6})+|[A-Z]{2}(-[A-Z]{2,6})*-[0-9]{1,3})(?![A-Za-z0-9-])")
HASH = re.compile(r"\b(?=[0-9a-f]*[0-9])(?=[0-9a-f]*[a-f])[0-9a-f]{7,40}\b")
# A work-order code: a capital K, digits, an optional small letter and an
# optional dash with digits; a lone D with digits names a past choice; a
# single capital with one or two digits in brackets is a code. The cases stand
# in test-haken.sh, not here.
ORDER_CODE = re.compile(r"\b[KD][0-9]+[a-z]?(-[0-9]+)?\b|\(\s*[A-Z][0-9]{1,2}[a-z]?\s*\)")
# Names of standards that have the form of a code.
TECHNICAL = re.compile(r"\b(ML-(KEM|DSA)-[0-9]+|E-AC-3|H-?26[1-6]|P-(256|384|521)|X-509|G-7[0-9]{2}|(CP|BT|EN|EC|PC|HE)-[0-9]+|S-1(-[0-9]+)+|K8s|H[23]|L(8|16|20|24)|V[0-9]{1,2})\b")
DECISION = re.compile(r"\bentscheid|\bdecided\b|\bdecisions?\b", re.I)
DASH = re.compile(r"[—–]")
GERMAN_WORDS = {
    "und", "nicht", "ist", "ein", "eine", "einen", "einem", "einer", "mit", "für", "fuer", "auf", "von",
    "zu", "dem", "des", "wird", "werden", "sind", "noch", "nur", "schon", "auch", "oder", "aber", "wenn",
    "weil", "dass", "zum", "zur", "bei", "nach", "aus", "wie", "sich", "mehr", "kein", "keine", "jetzt",
    "hier", "dort", "immer", "der", "das", "zeile", "sitzung", "steht", "geht", "bleibt",
}
WORD = re.compile(r"[A-Za-zÄÖÜäöüß]+")
UMLAUT = re.compile(r"[ÄÖÜäöüß]")
QUOTED = re.compile(r"\"[^\"]*\"|„[^“]*“|“[^”]*”")
HEADER = [
    re.compile(r"^(//!?|#) Mär — an audio player for self-hosted open ecosystems$"),
    re.compile(r"^(//!?|#) Copyright \(C\) \d{4} .+$"),
    re.compile(r"^(//!?|#) SPDX-License-Identifier: .+$"),
    re.compile(r"^(//!?|#) Additional terms apply — see LICENSE-ADDITIONAL-TERMS$"),
]


def pattern_of(text, path, flags=0):
    try:
        return re.compile(text, flags)
    except re.error as error:
        raise SystemExit(f"rules.py: a pattern in {path} cannot be read: {error}")


def read_patterns(path):
    """The patterns of access values, the lines that are none, and the files
    whose added lines are not read, from the one file the gate on the server
    reads too (its format is stated at its head)."""
    try:
        with open(path, encoding="utf-8") as handle:
            lines = handle.read().splitlines()
    except OSError:
        raise SystemExit(f"rules.py: the list of patterns is missing: {path}")
    access, exceptions, exempt, never = [], [], {}, []
    for line in lines:
        if not line.strip() or line.startswith("#"):
            continue
        kind, _, rest = line.partition(" ")
        if kind == "access":
            access.append(pattern_of(rest, path, re.I | re.A))
        elif kind == "except":
            paths, _, pattern = rest.partition(" ")
            exceptions.append((set(paths.split(",")), pattern_of(pattern, path)))
        elif kind == "exempt":
            name, _, reason = rest.partition(" ")
            exempt[name] = reason
        elif kind == "never":
            never.append(pattern_of(rest, path, re.I | re.A))
        else:
            raise SystemExit(f"rules.py: a line of unknown kind in {path}: {line[:60]}")
    if not access:
        raise SystemExit(f"rules.py: the list of patterns holds no access pattern: {path}")
    if not never:
        raise SystemExit(f"rules.py: the list of patterns names no file that is never committed: {path}")
    return access, exceptions, exempt, never


# Access values, the whole lines that are none (the digest of the contract,
# the checksums of the lock files), the files whose added lines are not read
# for values, names, dashes and language, and the paths no commit may carry.
ACCESS, EXCEPTIONS, CONTENT_EXEMPT, NEVER = read_patterns(os.path.join(ROOT, "werkzeug", "haken", "muster.txt"))


def without_allowed(text):
    for phrase in ALLOWED_PHRASES:
        text = text.replace(phrase, " ")
    return text


def is_german(text):
    hits = 0
    for word in WORD.findall(QUOTED.sub(" ", text)):
        lower = word.lower()
        # A word in capitals inside a line that is not is an abbreviation.
        if lower == "mär" or len(word) > 1 and word.isupper() and not text.isupper():
            continue
        if lower in GERMAN_WORDS or UMLAUT.search(word):
            hits += 1
    return hits >= 2


SCISSORS = "# ------------------------ >8 ------------------------"


def stored_message(text, editor):
    """The message as git will store it. Without an editor git hands its
    hooks GIT_EDITOR=: and only trims white space, so comment lines stay; in
    the editor it drops them, and with commit -v everything from the scissors
    line on. A message read from a made commit is stored already. A message
    edited with commit.cleanup set to keep comment lines is read here without
    them; push.sh and the server read what was stored."""
    if not editor:
        return text
    lines = text.split("\n")
    if SCISSORS in lines:
        lines = lines[:lines.index(SCISSORS)]
    return "\n".join(line for line in lines if not line.startswith("#"))


def check_message(text, editor=False):
    body = stored_message(text, editor)
    found = []
    if ROLES.search(without_allowed(body)):
        found.append("the message names a role or a person")
    if TRAILER.search(body):
        found.append("the message carries an attribution trailer")
    plain = TECHNICAL.sub(" ", body)
    if CHANNEL_CODE.search(plain) or ORDER_CODE.search(plain) or HASH.search(plain):
        found.append("the message carries a channel code or a hash")
    if DECISION.search(body):
        found.append("the message cites a decision")
    if DASH.search(body):
        found.append("the message carries a dash")
    if any(is_german(line) for line in body.split("\n")):
        found.append("the message is not English")
    if any(pattern.search(body) for pattern in ACCESS):
        found.append("the message carries an access value")
    return found


HEADER_NAME = re.compile(r"[a-z][a-z0-9-]*")


def headers_of(raw):
    """The headers of a raw object up to its first empty line, each with its
    continuation lines (a mergetag carries a whole tag that way), as pairs of
    name and the whole header, its name included: every pattern begins with
    its key word, which may be the name."""
    headers = []
    for line in raw.split("\n\n", 1)[0].split("\n"):
        if line.startswith(" ") and headers:
            headers[-1][1].append(line[1:])
        else:
            headers.append((line.partition(" ")[0], [line]))
    return [(name, "\n".join(parts)) for name, parts in headers]


def header_label(name, number):
    """The label of a header in a refusal: its name when the name has the
    form of one and meets no pattern itself, else its number in the object,
    so a value inside a name never shows."""
    if HEADER_NAME.fullmatch(name) and not any(pattern.search(name) for pattern in ACCESS):
        return name
    return str(number)


def check_headers(headers):
    """Access values in the headers of a made commit, which a commit of its
    own making can carry past every rule of the message."""
    return [f"a header carries an access value: header {header_label(name, number)}"
            for number, (name, text) in enumerate(headers, 1) if any(pattern.search(text) for pattern in ACCESS)]


def commit_of(rev):
    """(headers, message) of a made commit, read from the object itself: what
    git log prints of it depends on settings and on a header of its own."""
    rc, raw = git_bytes("cat-file", "commit", rev)
    if rc != 0:
        raise SystemExit(f"refused: the commit {rev} cannot be read")
    if b"\0" in raw:
        raise SystemExit("refused: the commit cannot be read as text: git shows its message only up to a NUL byte")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        raise SystemExit("refused: the commit cannot be read as text: it is no UTF-8") from None
    headers = headers_of(text)
    if any(name == "encoding" for name, _ in headers):
        raise SystemExit("refused: the commit cannot be read as text: it names an encoding of its own")
    return headers, text.partition("\n\n")[2]


def never_committed(paths):
    """The paths among these that no commit may carry."""
    return [path for path in paths if any(pattern.search(path) for pattern in NEVER)]


def kind_of(path):
    """The kind of a file as the rules read it: its ending, or its name for a
    file that has none of its own, such as a Dockerfile."""
    name = os.path.basename(path)
    return name if name in ("Dockerfile",) else os.path.splitext(name)[1]


EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"


def difference(headers=None, rev=None):
    """The start of the command that asks for a change: the index against
    HEAD, or a commit against the first parent its object names. These are the
    commands for scripts, which no setting of the user reaches."""
    if rev is None:
        born = git("rev-parse", "--verify", "-q", "HEAD")[0] == 0
        return ["diff-index", "--cached", "-M", "--ignore-submodules=none", "HEAD" if born else EMPTY_TREE]
    parents = [text.split(" ")[1] for name, text in headers if name == "parent"]
    return ["diff-tree", "-r", "-M", "--ignore-submodules=none", parents[0] if parents else EMPTY_TREE, rev]


def read_apart(path):
    """Whether other rules hold for the lines of this file than for most."""
    return path in CONTENT_EXEMPT or any(path in paths for paths, _ in EXCEPTIONS)


def staged_paths(change):
    """The staged paths as git stores them, NUL separated, so a space or a
    non ASCII character arrives unquoted and whole. A renamed or copied file
    comes with its source, so only what changed against it counts as added,
    unless other rules held for the source or its kind changed: then all its
    lines meet the rules for the first time and it counts as new. A change of
    type, a file that becomes a symbolic link, is read like any other change."""
    rc, out = git(*change, "--name-status", "--diff-filter=ACMRT", "-z")
    if rc != 0:
        raise SystemExit("rules.py: the staged paths cannot be read")
    fields = [f for f in out.split("\0") if f]
    paths = []
    i = 0
    while i < len(fields):
        status = fields[i]
        if status[:1] in ("R", "C"):
            source, path = fields[i + 1], fields[i + 2]
            paths.append((path, source if kind_of(source) == kind_of(path) and not read_apart(source) else None))
            i += 3
        else:
            paths.append((fields[i + 1], None))
            i += 2
    return paths


def staged_bytes(path, rev=None):
    rc, out = git_bytes("cat-file", "blob", f":{path}" if rev is None else f"{rev}:{path}")
    return out if rc == 0 else None


def text_of(path, rev=None):
    """The staged file as text, or None when it is none: a NUL byte, another
    encoding, or no file at all, such as the commit of another repository."""
    data = staged_bytes(path, rev)
    if data is None or b"\0" in data:
        return None
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


HUNK = re.compile(r"@@ -\S+ \+(\d+)")


def added_lines(path, source, change):
    """The added lines of a path, each with its number in the new file. Only
    a line feed ends a line, and no attribute of a file hides its difference."""
    both = [source, path] if source else [path]
    rc, diff = git_bytes(*change, "-p", "-U0", "--text", "--no-color", "--no-ext-diff", "--no-textconv", "--", *both)
    # Whatever changed has a head there, so nothing at all is no answer.
    if rc != 0 or not diff:
        raise SystemExit(f"rules.py: the staged change of {path} cannot be read")
    number, lines = 0, []
    for line in diff.decode("utf-8", "replace").split("\n"):
        hunk = HUNK.match(line)
        if hunk:
            number = int(hunk.group(1))
        elif number and line.startswith("+"):
            lines.append((number, line[1:]))
            number += 1
    return lines


# Files whose comments start with a hash: those that may carry one behind a
# value, and those where it stands on a line of its own.
HASH_BEHIND = {".sh", ".toml", ".yml", ".yaml", "Dockerfile", "pre-commit", "commit-msg", "pre-push"}
HASH_ALONE = {".service", ".timer", ".gitignore"}


def hash_comment(line, behind):
    stripped = line.strip()
    if stripped.startswith("#"):
        return None if stripped.startswith("#!") else stripped
    if not behind:
        return None
    # Outside quotes first; when a quote stays open on this line it was an
    # apostrophe, and any hash behind white space counts.
    quote, i = "", 0
    while i < len(line):
        c = line[i]
        if c == "\\" and quote != "'":
            i += 1
        elif quote:
            quote = "" if c == quote else quote
        elif c in "\"'":
            quote = c
        elif c == "#" and line[i - 1:i].isspace():
            return line[i:].strip()
        i += 1
    found = re.search(r"\s(#.*)", line) if quote else None
    return found.group(1).strip() if found else None


RUST = re.compile(r"""//[^\n]*|/\*|\*/|b?r(#*)"|b?"|b?'(?:\\.[^'\n]*|[^'\\\n])'""")


def rust_comments(text):
    """Line number to comment, over strings, raw strings, characters and
    nested block comments."""
    found, pos, depth, start = {}, 0, 0, 0
    def keep(begin, end):
        first = text.count("\n", 0, begin) + 1
        for number, line in enumerate(text[begin:end].split("\n"), first):
            found[number] = (found.get(number, "") + " " + line.strip()).strip()
    while match := RUST.search(text, pos):
        token, pos = match.group(0), match.end()
        if token == "/*":
            start = start if depth else match.start()
            depth += 1
        elif token == "*/":
            depth = max(depth - 1, 0)
            if depth == 0:
                keep(start, pos)
        elif depth:
            pos = match.start() + (2 if token.startswith("//") and text[match.start() + 1:match.start() + 3] != "/*" else 1)
        elif token.startswith("//"):
            keep(match.start(), pos)
        elif token.endswith('"') and "r" in token:
            end = text.find('"' + match.group(1), pos)
            pos = len(text) if end < 0 else end + 1 + len(match.group(1))
        elif token.endswith('"'):
            end = re.compile(r'(?:[^"\\]|\\.)*"', re.S).match(text, pos)
            pos = end.end() if end else len(text)
    if depth:
        keep(start, len(text))
    return found


def python_comments(path, text):
    """Line number to comment or line of a docstring: a string that stands
    where a statement begins."""
    found, before = {}, None
    try:
        for token in tokenize.generate_tokens(io.StringIO(text, newline="\n").readline):
            if token.type == tokenize.COMMENT:
                if not token.string.startswith("#!"):
                    found[token.start[0]] = token.string
                continue
            if token.type == tokenize.STRING and before in (None, tokenize.NEWLINE, tokenize.INDENT, tokenize.DEDENT):
                for number, line in enumerate(token.string.split("\n"), token.start[0]):
                    found[number] = line.strip()
            if token.type not in (tokenize.NL, tokenize.ENCODING):
                before = token.type
    except (tokenize.TokenError, SyntaxError):
        raise ValueError(f"cannot be read as Python: {path}") from None
    return found


def comments_of(path, text):
    """Every comment of a file, line number to text, read from the whole file:
    what a line is can depend on the lines above it."""
    name, kind = os.path.basename(path), kind_of(path)
    if kind == ".rs":
        return rust_comments(text)
    if kind == ".py":
        return python_comments(path, text)
    if not {name, kind} & (HASH_BEHIND | HASH_ALONE):
        return {}
    behind = bool({name, kind} & HASH_BEHIND)
    return {number: comment for number, line in enumerate(text.split("\n"), 1)
            if (comment := hash_comment(line, behind)) is not None}


REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
ELSEWHERE = {"git", "registry", "registry-index"}


def crates_of_lock(text):
    names = set(re.findall(r'^name = "([^"]+)"', text, re.M))
    return names | {f"one from {source}" for source in re.findall(r'^source = "([^"]*)"', text, re.M) if source != REGISTRY}


def crates_of_table(data):
    """Every crate a Cargo.toml names, in whatever table: for one target, for
    the workspace, for the build or the tests, or as a replacement. A crate
    that goes by another name here counts under its own, and one that does not
    come from the registry is not the listed one."""
    names = set()
    for key, value in data.items():
        if not isinstance(value, dict):
            if key.endswith("dependencies"):
                raise ValueError(f"{key} is no table")
            continue
        tables = [value] if key.endswith("dependencies") or key == "replace" else value.values() if key == "patch" else []
        for table in tables:
            for name, crate in table.items():
                crate = crate if isinstance(crate, dict) else {}
                names.add(crate.get("package", name) + (" from elsewhere" if ELSEWHERE & set(crate) else ""))
        if not tables:
            names |= crates_of_table(value)
    return names


OWN_CRATES = {"maer-sync", "maer-sync-abruf"}


def check_crates(files, rev):
    """Every package of the tree, wherever it lies, names listed crates only."""
    found = []
    for base in sorted({path[:-len(name)] for path in files for name in ("Cargo.lock", "Cargo.toml")
                        if path == name or path.endswith("/" + name)}):
        approved = set(read_list(os.path.join(ROOT, "werkzeug", "haken", "crates.txt"), "list of crates")) | OWN_CRATES
        lock, table = text_of(f"{base}Cargo.lock", rev), text_of(f"{base}Cargo.toml", rev)
        names = crates_of_lock(lock or "")
        try:
            data = tomllib.loads(table or "")
            names |= crates_of_table(data)
            names.discard(data.get("package", {}).get("name"))
        except (ValueError, AttributeError, TypeError):
            found.append(f"cannot be read as TOML: {shown(base + 'Cargo.toml')}")
        found += [f"a crate without approval in {shown(base) or 'the root '}: {name}" for name in sorted(names - approved)]
    return found


CONTROL = re.compile(r"[\0-\x1f\x7f]")


def shown(path):
    """A path as a refusal names it, on one line."""
    return ascii(path) if CONTROL.search(path) else path


def check_file(path, source, change, rev=None):
    """What the added lines of one file break. A file that cannot be read is
    not clean."""
    text = text_of(path, rev)
    if text is None:
        return [f"cannot be read as text: {shown(path)}"]
    lines = added_lines(path, source, change)
    try:
        comments = comments_of(path, text) if lines else {}
    except ValueError as error:
        return [str(error)]
    found = []
    for number, line in lines:
        where = f"{shown(path)}:{number}"
        excepted = any(path in paths and pattern.fullmatch(line) for paths, pattern in EXCEPTIONS)
        if not excepted and any(pattern.search(line) for pattern in ACCESS):
            found.append(f"an access value: {where}")
        if path.endswith(".md") and DASH.search(line):
            found.append(f"a dash in a new markdown line: {where}")
        comment = comments.get(number)
        if comment is None or any(h.match(comment) for h in HEADER):
            continue
        if ROLES.search(without_allowed(comment)):
            found.append(f"a comment names a role or a person: {where}")
        if DASH.search(comment):
            found.append(f"a comment carries a dash: {where}")
        if is_german(comment):
            found.append(f"a comment is not English: {where}")
    return found


def author_of(headers):
    """The author a made commit names, or of the one to come."""
    if headers is None:
        ident = git("var", "GIT_AUTHOR_IDENT")[1].strip()
    else:
        ident = " and ".join(text.partition(" ")[2] for name, text in headers if name == "author")
    return re.sub(r"\s+\d+\s+[+-]\d{4}$", "", ident)


def check_staged(rev=None, headers=None):
    """The rules of the content: of the index before a commit, or of a commit
    that is already made (push.sh and the push hook read every commit they
    push, so a commit made in a clone without the hooks is held back)."""
    found = []
    author = author_of(headers)
    if author not in AUTHORS:
        found.append(f"the author is not the agreed one: {author}")
    real = os.path.realpath(ROOT) + "/"
    if rev is None and (real.startswith(TEMP_ROOTS) or "/scratchpad/" in real):
        if git("cat-file", "-e", ":.wegwerf")[0] != 0:
            found.append(f"the working tree lies in a temporary path without .wegwerf: {ROOT}")
    change = difference(headers, rev)
    changed = staged_paths(change)
    files = {path for path, _ in changed}
    found += [f"a path with a control character: {shown(path)}" for path in sorted(files) if CONTROL.search(path)]
    found += [f"a file that is never committed: {shown(path)}" for path in never_committed(sorted(files))]
    for path, source in changed:
        if path not in CONTENT_EXEMPT:
            found += check_file(path, source, change, rev)
    return found + check_crates(files, rev)


def check_checkout(tree):
    """What this checkout holds in place of the tree, compared byte for byte:
    git can be told to look away from a file, and to leave one out that only
    this clone does not track. What the .gitignore of the tree names is no
    difference; a list that lies in the checkout alone counts for nothing."""
    rc, listed = git("ls-tree", "-r", "-z", tree)
    names = [line for line in (git("cat-file", "blob", f"{tree}:.gitignore")[1]).split("\n") if line.strip() and not line.startswith("#")]
    others_rc, others = git("ls-files", "-z", "--cached", "--others", *(f"--exclude={name}" for name in names))
    if rc != 0 or others_rc != 0 or not listed:
        raise SystemExit("rules.py: the checkout cannot be compared with the tree")
    found, held = [], set()
    for entry in listed.split("\0")[:-1]:
        (mode, _, name), path = entry.split("\t", 1)[0].split(" "), entry.split("\t", 1)[1]
        held.add(path)
        if stored(os.path.join(ROOT, path)) != (mode, name):
            found.append(path)
    found += [path for path in set(others.split("\0")) - held - {""}]
    return [f"differs from the commit: {shown(path)}" for path in sorted(found)]


def stored(path):
    """(mode, object name) git would store a file under, as it lies there, or
    None."""
    try:
        if os.path.islink(path):
            mode, data = "120000", os.fsencode(os.readlink(path))
        else:
            with open(path, "rb") as handle:
                data = handle.read()
            mode = "100755" if os.stat(path).st_mode & 0o100 else "100644"
    except OSError:
        return None
    return mode, hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def message_in(path):
    try:
        with open(path, encoding="utf-8") as handle:
            return handle.read()
    except OSError:
        raise SystemExit(f"refused: the message cannot be read: {path}") from None
    except UnicodeDecodeError:
        raise SystemExit("refused: the message cannot be read as text: it is no UTF-8") from None


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "msg":
        found = check_message(message_in(sys.argv[2]), editor=os.environ.get("GIT_EDITOR") != ":")
    elif len(sys.argv) == 2 and sys.argv[1] == "staged":
        found = check_staged()
    elif len(sys.argv) == 3 and sys.argv[1] == "commit":
        headers, message = commit_of(sys.argv[2])
        found = check_staged(sys.argv[2], headers) + check_message(message) + check_headers(headers)
    elif len(sys.argv) == 3 and sys.argv[1] == "checkout":
        found = check_checkout(sys.argv[2])
    else:
        print("usage: rules.py msg <file> | rules.py staged | rules.py commit <hash> | rules.py checkout <tree>", file=sys.stderr)
        return 2
    for item in found:
        print(f"refused: {item}", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())

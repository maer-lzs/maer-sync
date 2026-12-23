#!/usr/bin/env python3
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""The rules every commit of this repository keeps, in one place.

`rules.py msg <file>` reads a commit message, `rules.py staged` the staged
change, never the working tree, `rules.py commit <hash>` a made commit: its
content, its stored message and its headers. Each prints what breaks a rule, one line
each, and exits 1; a clean change exits 0. A rule that cannot be checked
refuses with its reason: an unchecked commit is not a clean one.

English is an approximation: umlauts and a list of German function words,
two hits make a German line.

A refusal names the place, a path and a line number, and never repeats the
line: it may hold the value it is refused for.
"""
import io
import os
import re
import subprocess
import sys
import tokenize
import tomllib

AUTHORS = {"lzs <352619651+maer-lzs@users.noreply.github.com>"}
TEMP_ROOTS = ("/private/tmp/", "/tmp/", "/private/var/folders/", "/var/folders/", "/var/tmp/")


def git_bytes(*args):
    """The answer as git gives it. Paths are read as they are written, never
    as patterns."""
    out = subprocess.run(["git", "--literal-pathspecs", *args], capture_output=True)
    return out.returncode, out.stdout


def git(*args):
    rc, out = git_bytes(*args)
    return rc, out.decode("utf-8", "surrogateescape")


def top():
    rc, out = git("rev-parse", "--show-toplevel")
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
TRAILER = re.compile(r"^(co-authored-by|generated with|signed-off-by: claude)", re.I | re.M)
# A channel code: one to four capitals, a dash and short parts, with a digit
# somewhere in it; or a single capital with parts all in capitals. The name of
# a header and a compound of an acronym have neither.
CHANNEL_CODE = re.compile(r"(^|[^A-Za-z])((?=[A-Za-z0-9-]*[0-9])[A-Z]{1,4}[0-9]{0,3}(-[A-Za-z0-9]{1,6})+"
                          r"|[A-Z](-[A-Z]{2,6})+)([^A-Za-z0-9]|$)")
HASH = re.compile(r"\b(?=[0-9a-f]*[0-9])(?=[0-9a-f]*[a-f])[0-9a-f]{7,40}\b")
# A work-order code: a capital K, digits, an optional small letter and an
# optional dash with digits; a lone D with digits names a past choice; any
# capital letters with digits in brackets are a code, unless they name an
# algorithm or a codec (TECHNICAL). The cases stand in test-haken.sh, not
# here.
ORDER_CODE = re.compile(r"\b[KD][0-9]+[a-z]?(-[0-9]+)?\b|\(\s*[A-Z]{1,3}[0-9]+[a-z]?\s*\)")
# Names of encodings, algorithms, codecs, licences and advisories carry digits
# but are no code, with a dash or without one.
TECHNICAL = re.compile(r"\b(UTF|UCS|ISO|SHA|AES|ECMA|RFC|HTTP|TLS|A?GPL|ML-KEM|CVE-[0-9]{4})-[0-9]+(\.[0-9]+)*\b"
                       r"|\b(X25519|X448|Ed25519|SHA(1|224|256|384|512)|UTF(8|16|32)|MP[34]|H26[45]|P(256|384|521)|ID3)\b")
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
    access, exceptions, exempt = [], [], {}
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
        else:
            raise SystemExit(f"rules.py: a line of unknown kind in {path}: {line[:60]}")
    if not access:
        raise SystemExit(f"rules.py: the list of patterns holds no access pattern: {path}")
    return access, exceptions, exempt


# Access values, the whole lines that are none (the digest of the contract,
# the checksums of the lock files), and the files whose added lines are not
# read for values, names, dashes and language.
ACCESS, EXCEPTIONS, CONTENT_EXEMPT = read_patterns(os.path.join(ROOT, "werkzeug", "haken", "muster.txt"))


def without_allowed(text):
    for phrase in ALLOWED_PHRASES:
        text = text.replace(phrase, " ")
    return text


def is_german(text):
    hits = 0
    for word in WORD.findall(QUOTED.sub(" ", text)):
        lower = word.lower()
        if lower == "mär":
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


def check_headers(rev):
    """Access values in the headers of a made commit, which a commit of its
    own making can carry past every rule of the message."""
    rc, raw = git("cat-file", "commit", rev)
    if rc != 0:
        return [f"the headers of {rev} cannot be read"]
    if "\0" in raw:
        return ["the commit cannot be read as text: git shows its message only up to a NUL byte"]
    return [f"a header carries an access value: header {header_label(name, number)}"
            for number, (name, text) in enumerate(headers_of(raw), 1)
            if any(pattern.search(text) for pattern in ACCESS)]


# What a run of the service or of its tools leaves in a clone: a store and its
# side files, a private key and its copies, an environment file, compiled bytecode.
NEVER = re.compile(r"(^|/)([^/]*\.(sqlite(-[a-z]+)?|key|pem|pyc)|identity\.key[^/]*|\.env|__pycache__/.*)$")


def never_committed(paths):
    """The paths among these that no commit may carry."""
    return [path for path in paths if NEVER.search(path)]


def kind_of(path):
    """The kind of a file as the rules read it: its ending, or its name for a
    file that has none of its own, such as a Dockerfile."""
    name = os.path.basename(path)
    return name if name in ("Dockerfile",) else os.path.splitext(name)[1]


def base_of(rev):
    """The first parent of a commit, or the empty tree for the first one."""
    rc, out = git("rev-parse", "--verify", "-q", f"{rev}^")
    return out.strip() if rc == 0 else "4b825dc642cb6eb9a060e54bf8d69288fbee4904"


def diff_args(rev):
    """What `git diff` compares: the index with HEAD, or a commit with its
    first parent."""
    return ["--cached"] if rev is None else [base_of(rev), rev]


def staged_paths(rev=None):
    """The staged paths as git stores them, NUL separated, so a space or a
    non ASCII character arrives unquoted and whole. A renamed or copied file
    comes with its source, so only what changed against it counts as added,
    unless its kind changed: then all its lines meet the rules of the new kind
    for the first time and it counts as new. A change of type, a file that
    becomes a symbolic link, is read like any other change."""
    rc, out = git("diff", *diff_args(rev), "--name-status", "-M", "--diff-filter=ACMRT", "-z")
    if rc != 0:
        raise SystemExit("rules.py: the staged paths cannot be read")
    fields = [f for f in out.split("\0") if f]
    paths = []
    i = 0
    while i < len(fields):
        status = fields[i]
        if status[:1] in ("R", "C"):
            source, path = fields[i + 1], fields[i + 2]
            paths.append((path, source if kind_of(source) == kind_of(path) else None))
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


def added_lines(path, source, rev=None):
    """The added lines of a path, each with its number in the new file. Only
    a line feed ends a line, and no attribute of a file hides its difference."""
    both = [source, path] if source else [path]
    rc, diff = git_bytes("diff", *diff_args(rev), "-M", "-U0", "--text", "--no-color", "--no-ext-diff", "--no-textconv",
                         "--", *both)
    if rc != 0:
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


def crate_names(lock_text, toml_text):
    names = set()
    if lock_text:
        names |= set(re.findall(r'^name = "([^"]+)"', lock_text, re.M))
    if toml_text:
        data = tomllib.loads(toml_text)
        for table in ("dependencies", "dev-dependencies", "build-dependencies"):
            names |= set(data.get(table, {}).keys())
        own = data.get("package", {}).get("name")
        names.discard(own)
    return names


def check_file(path, source, rev=None):
    """What the added lines of one file break. A file that cannot be read is
    not clean."""
    text = text_of(path, rev)
    if text is None:
        return [f"cannot be read as text: {path}"]
    lines = added_lines(path, source, rev)
    try:
        comments = comments_of(path, text) if lines else {}
    except ValueError as error:
        return [str(error)]
    found = []
    for number, line in lines:
        where = f"{path}:{number}"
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


def check_staged(rev=None):
    """The rules of the content: of the index before a commit, or of a commit
    that is already made (push.sh and the push hook read every commit they
    push, so a commit made in a clone without the hooks is held back)."""
    found = []
    if rev is None:
        rc, ident = git("var", "GIT_AUTHOR_IDENT")
        author = re.sub(r"\s+\d+\s+[+-]\d{4}\s*$", "", ident.strip())
    else:
        rc, ident = git("log", "-1", "--format=%an <%ae>", rev)
        author = ident.strip()
    if author not in AUTHORS:
        found.append(f"the author is not the agreed one: {author}")
    real = os.path.realpath(ROOT) + "/"
    if rev is None and (real.startswith(TEMP_ROOTS) or "/scratchpad/" in real):
        if git("cat-file", "-e", ":.wegwerf")[0] != 0:
            found.append(f"the working tree lies in a temporary path without .wegwerf: {ROOT}")
    changed = staged_paths(rev)
    files = {path for path, _ in changed}
    found += [f"a file that is never committed: {path}" for path in never_committed(sorted(files))]
    for path, source in changed:
        if path not in CONTENT_EXEMPT:
            found += check_file(path, source, rev)
    # Each package with its own lock file: the service at the root, the
    # fetch program under abruf/.
    for base in ("", "abruf/"):
        if files & {f"{base}Cargo.lock", f"{base}Cargo.toml"}:
            approved = set(read_list(os.path.join(ROOT, "werkzeug", "haken", "crates.txt"), "list of crates"))
            unknown = crate_names(text_of(f"{base}Cargo.lock", rev), text_of(f"{base}Cargo.toml", rev)) - approved
            unknown -= {"maer-sync", "maer-sync-abruf"}
            for name in sorted(unknown):
                found.append(f"a crate without approval in {base or 'the root '}: {name}")
    return found


def main():
    if len(sys.argv) >= 3 and sys.argv[1] == "msg":
        found = check_message(open(sys.argv[2], encoding="utf-8").read(),
                              editor=os.environ.get("GIT_EDITOR") != ":")
    elif len(sys.argv) >= 2 and sys.argv[1] == "staged":
        found = check_staged()
    elif len(sys.argv) >= 3 and sys.argv[1] == "commit":
        rc, text = git("log", "-1", "--format=%B", sys.argv[2])
        if rc != 0:
            print(f"refused: no commit {sys.argv[2]}", file=sys.stderr)
            return 1
        found = check_staged(sys.argv[2]) + check_message(text) + check_headers(sys.argv[2])
    else:
        print("usage: rules.py msg <file> | rules.py staged | rules.py commit <hash>", file=sys.stderr)
        return 2
    for item in found:
        print(f"refused: {item}", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())

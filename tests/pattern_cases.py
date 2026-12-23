# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The table of what the patterns of werkzeug/haken/muster.txt refuse and what
they let through: lines, lines of one file, and paths.

tests/test_patterns.py holds every alternative of every pattern to it, and
werkzeug/haken/test-server.sh sends it through both gates. Each value is put
together when the table is read, so this file carries none.

`python3 tests/pattern_cases.py <folder>` writes each case as a file under
<folder>/<round>/ and prints its round, what is wanted, and its path.
"""
import pathlib
import sys


def run(length, *digits):
    """An unbroken run of letters, with a digit at each of these places."""
    return "".join("7" if place in digits else "q" for place in range(length))


VALUES = {
    "v": run(16),               # a run of letters
    "s": run(15),               # one short of it
    "w": "qq-qq-qq-qq-qq-q",    # as long, of parts that are words
    "x": "q-q-q-q-q-q-q-q",     # one short of that
    "e": run(8), "f": run(7),   # the shortest value where one is certain, and one short of it
    "a": run(16, 0), "b": run(16, 4), "c": run(16, 8), "d": run(16, 12), "g": run(16, 15),
    "t": run(15, 7),            # one short, with a digit
    "u": run(16, 1),            # with a digit where only a run of any kind takes it
    # Two digits, of which one stands at an edge of the run and one beside it.
    "a1": run(16, 0, 2), "b1": run(16, 1, 4), "b2": run(16, 4, 6), "c1": run(16, 6, 8), "c2": run(16, 8, 10),
    "d1": run(16, 10, 12), "d2": run(16, 12, 14), "g1": run(16, 13, 15),
    "h": "c0de" * 8, "i": "c0de" * 7 + "c0d", "k": "c0de" * 16, "K": "C0DE" * 16, "l": "c0de" * 15 + "c0d",
    "m": "c0de" * 4, "n": "c0de" * 7 + "c0d", "o": "c0de" * 3 + "c0d",
    "N": "token", "W": "password", "Y": "key", "p": "playback" + "-position-v1", "D": "-" * 5, "T": "\t", "S": "/" * 2, "B": "\\", "A": "Bear" + "er",
}
NAMES = ("token", "secret", "password", "passwd", "passphrase", "apikey", "api_key", "api-key",
         *(first + between + "key" for first in ("private", "signing", "session", "access", "auth", "master")
           for between in ("", "_", "-")))
PASS = ("password", "passwd", "passphrase")
CODES = ("a", "b", "c", "d", "g", "a1", "b1", "b2", "c1", "c2", "d1", "d2", "g1")
KEY_VALUES = ("{v}", "q-{v}", "{v}-q", "7q-qq-qq-qq-qq-q", "qq-q7q-qq-qq-qq-", "qq-qq-qq7q-qq-qq", "qq-qq-qq-qq-7q-q",
              "qq-qq-qq-qq-qq7q", "qq-qq-q-+", "qq-qq-q-=", "qq-qq-q-+q", "7777777777777777")
QUOTED = ('{n} = "{o}"', "{n} = '{o}'", '{n}="{o}"', '{n}{T}={T}"{o}"', '{n}: "{o}"', '"{n}": "{o}"', "'{n}': '{o}'", '"{n}":"{o}"',
          '{B}"{n}{B}": {B}"{o}{B}"', '{n}_of-it2 = "{o}"', '{n}: &str = "{o}"', '{n}:{T}&{T}= "{o}"', '{n}: Str_2{T}= "{o}"',
          "{n}: &'static str = \"{o}\"", "{n}: &'static{T}str = \"{o}\"", "{n}: &'a  str = \"{o}\"")

REFUSED = [
    *(f'{name} = "{{w}}"' for name in NAMES),
    *(form.replace("{n}", "token").replace("{o}", "{w}") for form in QUOTED),
    *(form.replace("{n}", "key").replace("{o}", "{v}") for form in QUOTED),
    *(f'key = "{value}"' for value in KEY_VALUES),
    # A reference to a variable alone is no value; one with a default is.
    '{N} = "$q-qq-qq-qq-qq-q"', '{N} = "${{QQ_7:-q}}"', '{N} = "${{QQ_7}}q"',
    *(f"{name}={{v}}" for name in NAMES if name not in PASS), "secret_of_7=q7._~-{v}", "secret={u}", "password = {u}",
    *(f"{name} = {{v}}" for name in PASS), "password_7-q: {v}", "password{T}={T}q7_.~+/-{v}",
    *(f"{name}: {{a}}" for name in NAMES if name not in PASS), *(f"token: {{{code}}}" for code in CODES),
    "token = {a}", "token_7-q: {a}", "token{T}={T}q7_.~+/-{a}",
    *(f"--{name} {{e}}" for name in ("token", "secret", *PASS, "apikey", "api-key")),
    "--auth-token={e}", "--token{T}{e}", '--token "{e}"', "--token '{e}'", "--token = {e}",
    "https:{S}somebody:{e}@example.org", "https:{S}:{e}@example.org",
    "cookie: q={e}", "cookie: 'q={e}", "cookie: q=q; q={e}", "'cookie': q={e}", '"cookie":q={e}', 'Set-Cookie: q="{e}', "cookie: q='{e}",
    "x-api-key: {e}", "x-api-key:{T}{e}", '"x-api-key":"{e}"', "'x-api-key': '{e}'",
    *(f"authorization: {scheme} {{e}}" for scheme in ("token", "{A}", "basic")), "authorization:{T}{A}{T}{e}", "authorization: basic  {e}",
    *(f'"authorization": "{{A}} {{{code}}}"' for code in CODES), "'authorization', '{A} {a}'", '"authorization":basic  {a}',
    '"authorization": "token {a}"', '"authorization": "basic {a}"', '"authorization"------- basic{T}q7_.~+/-{a}', '"authorization"="{A} {a}"',
    "{D}BEGIN PRIVATE KEY{D}", "{D}BEGIN RSA PRIVATE KEY{D}", "{D}BEGIN Q7 QQ PRIVATE KEY{D}", "{D}BEGIN PGP PRIVATE KEY BLOCK{D}",
    '"{h}"', "'{h}'", "x = [\"{h}\", 1]",
]
ACCEPTED = [
    'token = "{x}"', '{N} = "$q-qq-qq-qq-qq-"', '{N} = "${{QQ_7_QQ_QQ_QQ_QQ}}"', '{W}: "${{MAER_SYNC_PASSWORD}}"', "token = \"a word {v}\"",
    'key = "{s}"', 'key = "{w}"', 'key = "{p}"', '{Y} = "$HOME/keys/one-of-them"', 'key = "240p.vp9.webm"',
    'key = "7q-qq-qq-qq-qq-"', 'key = "qq-7q-qq-qq-qq-"', 'key = "qq-qq-qq7q-qq-q"', 'key = "qq-qq-qq-qq-7q-"', 'key = "qq-qq-qq-qq-q7q"', 'key = "qq-qq-q+"',
    "secret={s}", "SERVICE_TOKEN=${{SERVICE_TOKEN:-unset_by_default}}", "password = {s}", "password = the one of the service",
    "token: {v}", "token: ServiceTokenConfiguration", "let token = make_a_token_for(name)", "token: the one of the service", "token: {t}",
    "--token {f}", "--token <the token>", "--token $TOKEN_OF_THE_SERVICE", "--token {{token}}", "--token (one of them)", "--token --verbose",
    "--password-file /srv/maer-sync/password",
    "https:{S}somebody:{f}@example.org", "https:{S}<user>:<password>@example.org", "https:{S}{{user}}:{{password}}@example.org",
    "https:{S}example.org:8099/@somebody", "https:{S}example.org/a:{e}@b", "https:{S}[::1]:8099/q@q", "https:{S}example.org:8099?q={e}@q", "https:{S}example.org:8099#{e}@q",
    "https:{S}$USER:$PASSWORD_OF_IT@example.org", "https:{S}(q):{e}(q)@example.org", "https:{S}q@q:{e}@example.org",
    "cookie: q={f}", "cookie: q=<value>", "cookie: q=$VALUE_OF_IT", "cookie: q=(a value)", "cookie: q={{value_of_it}}", "cookie: {e}", "cookie: q;={e}", "cookie: <q>={e}", "set-cookie: q=q; Path=/v1/changes",
    "x-api-key: {f}", "x-api-key: <value>", "x-api-key: $KEY_OF_IT", "x-api-key: {{key_of_it}}",
    "authorization: {A} {f}", "authorization: digest {e}", '"authorization": "{A} notgivenout"', '"authorization": "{A} {t}"', '"authorization"-------- basic {a}',
    "{D}BEGIN PUBLIC KEY{D}", "{D}BEGIN CERTIFICATE{D}", '"{i}"', "Rotate the token of the service",
]

DIGEST = 'pub const DIGEST: &str = "%s";'
VECTORS = ("ciphertext", "handshake_hash", "init_ephemeral", "init_kem_public", "init_kem_seed", "kem_ciphertext", "kem_shared_secret",
           "payload", "resp_ephemeral", "resp_kem_randomness", "resp_static", "resp_static_public")
HYBRID, SIGN_IN = "vektoren/noise-nkhfs.json", "vektoren/sign-in-v6.json"
#: What an exception lets through in its file, and what it does not.
EXCEPTED = [("src/contract.rs", DIGEST % "{k}"),
            ("Cargo.lock", 'checksum = "{k}"'), ("abruf/Cargo.lock", 'checksum = "{k}"'),
            *((HYBRID, f'   "{field}": "{{k}}",') for field in VECTORS), (HYBRID, '"payload": "{k}"'),
            (SIGN_IN, '      "password_utf8_hex": "{m}",'), (SIGN_IN, '"password_utf8_hex": "{n}"')]
NOT_EXCEPTED = [(path, line) for right in (DIGEST % "{k}", 'checksum = "{k}"', '"payload": "{k}"', '"password_utf8_hex": "{m}"')
                for path in ("src/other.rs", "docs/Cargo.lock", "vektoren/other.json", "Cargo.lock,abruf/Cargo.lock") for line in (right,)] + [
    *(("src/contract.rs", line) for line in (DIGEST % "{K}", DIGEST % "{l}", DIGEST % "{k}c", " " + DIGEST % "{k}", DIGEST % "{k}" + " ",
                                             'pub const OTHER: &str = "{k}";', 'checksum = "{k}"')),
    *((path, line) for path in ("Cargo.lock", "abruf/Cargo.lock")
      for line in ('checksum = "{K}"', 'checksum = "{l}"', 'checksum = "{k}c"', 'checksum = "{k}" # "{k}"', ' checksum = "{k}"', 'secret = "{k}"')),
    *((HYBRID, line) for line in ('"payload": "{K}"', '"other": "{k}"', '"payload": "{k}", "key": "{k}"', 'x "payload": "{k}"', '"payload": "{k}",,')),
    *((SIGN_IN, line) for line in ('"password_utf8_hex": "{h}"', '"password_utf8": "{m}"', '"password_utf8_hex": "{m}", "token": "{m}"', 'x "password_utf8_hex": "{m}"')),
]

COPIES = ("~", ".bak", "_bak", "-bak", ".backup", ".old", ".orig", ".save", ".copy", ".tmp", ".swp", ".gz", ".7", "-7", ".77", ".bak.gz", ".old~")
KEY_FILES = ("id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "id_ecdsa_sk")
STAGES = ("local", "dev", "development", "test", "staging", "prod", "production")
NEVER = [
    "maer-sync.sqlite", "a.sqlite3", "a.db", "a.db3", "maer-sync.sqlite-wal", "maer-sync.sqlite-shm", "maer-sync.sqlite-journal", "a.db-wal",
    "a.key", "a.pem", "a.p12", "a.pfx", "service.env", "a.pyc", "identity.keys", "identity.key.of-today", "backup/identity.key-2", "backup/identity.keys", "deploy/.env.local",
    *KEY_FILES, "keys/id_rsa", ".env", "deploy/.env", *(".env." + stage for stage in STAGES), ".env.production.local",
    ".netrc", "_netrc", "home/.netrc", "__pycache__/a.tmp", "tests/__pycache__/a.tmp",
    *(name + copy for name in ("maer-sync.sqlite", "a.key", "id_rsa", ".env.local", ".netrc") for copy in COPIES),
]
KEPT = [
    "src/kennung.rs", "src/identity.rs", "vektoren/kopf-und-schluessel.json", "docs/setup.md", "src/environment.rs", "docs/about-sqlite",
    "docs/key", "docs/id_ed25519.pub", ".env.example", ".gitignore", "src/db.rs", "src/key.rs", "docs/sqlite.bak.md", "docs/grid_rsa",
    "docs/a.sqlite.md", "docs/a.keys", "docs/a.pycache", "docs/my_identity.txt", "docs/my.identity-key", "docs/x__pycache__/a", "docs/a_netrc", "docs/a.netrcs",
    ".env.example.md", "docs/a.env.md", "docs/bak", "docs/a.old", "src/pem.rs",
]


def text(line):
    return line.format_map(VALUES)


def lines():
    """(refused, path, line) for every line of the table; most stand in a file of their own."""
    found = [(True, None, text(line)) for line in REFUSED] + [(False, None, text(line)) for line in ACCEPTED]
    found += [(False, path, text(line)) for path, line in EXCEPTED]
    return found + [(True, path, text(line)) for path, line in NOT_EXCEPTED]


def write(folder):
    """Each case as a file. Cases of one path lie in rounds of their own."""
    held, rows = {}, []
    placed = [(refused, path or f"lines/{number}.txt", line) for number, (refused, path, line) in enumerate(lines())]
    placed += [(True, "paths/" + path, "a clean line") for path in NEVER] + [(False, "paths/" + path, "a clean line") for path in KEPT]
    for refused, path, line in placed:
        number = held[path] = held.get(path, -1) + 1
        target = pathlib.Path(folder) / str(number) / path
        target.parent.mkdir(parents=True, exist_ok=True)
        # The number of the round makes each a change of its own.
        target.write_text(f"round {number}\n{line}\n", encoding="utf-8")
        rows.append((number, "refused" if refused else "accepted", path))
    return rows


if __name__ == "__main__":
    for row in write(sys.argv[1]):
        print(*row, sep="\t")

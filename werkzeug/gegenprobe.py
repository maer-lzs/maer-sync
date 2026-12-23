# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""Plays `vektoren/wege.json` against a RUNNING service.

    python3 werkzeug/gegenprobe.py --gegen http://127.0.0.1:8081 --zeichen <token>

The table carries every request and every expected answer, so it can be played
against any implementation. It is the recording of version 5 and stays as it
was measured; what version 6 answers otherwise stands in
`vektoren/wege-v6.json`, and that answer is expected instead.

The witnesses of the service call its decisions directly. Here everything goes
over a real line: the reading of the body, the headers, the line of the answer.

The table expects a store of its own: the account `anna` with the secret of the
table, and its document `playback` in the scope `geraet-1` holding {"a": 1} in
version 1. Each run needs a fresh one, since a case writes.

What this program cannot ask is named and never counted as passed: the cases of
a service without a static key (a built service always has one), and those with
the switch `innen`, which only the session sets; the cases of the tunnel cover
them. Exit 0: everything as expected. 1: at least one deviation. 2: not measured.
"""

import argparse, base64, json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from klient.http import ask, place

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def table(name):
    with open(os.path.join(ROOT, "vektoren", name), encoding="utf-8") as f:
        return json.load(f)


def expected(case, moved, tunnel=False):
    """The answers version 6 gives to a case: {"erwartet"} for a plain one,
    {"aussen", "innen"} for one of the tunnel."""
    entry = moved.get(("tunnel" if tunnel else "faelle", case["name"]))
    if entry is None:
        return case
    now = {"status": entry.get("inner_status", entry["status"]), "grund": entry["reason"]}
    if not tunnel:
        return {"erwartet": now}
    if "inner_status" in entry:
        return {"aussen": {"status": entry["status"]}, "innen": now}
    return {"aussen": now}


def moved_cases():
    return {(entry["table"], entry["name"]): entry for entry in table("wege-v6.json")["moved"]}


def compare(want, status, headers, body):
    """What is NOT as expected, as a list."""
    found = []
    try:
        read = json.loads(body)
    except ValueError:
        read = None
    fields = read if isinstance(read, dict) else {}
    for what, got, wanted in (
            ("status", status, want["status"]),
            *((f"header {k}", headers.get(k), v) for k, v in (want.get("kopfzeilen") or {}).items()),
            *([("sentence", fields.get("reason"), want["grund"])] if "grund" in want else []),
            *([("fields", sorted(fields), want["felder"])] if "felder" in want else []),
            *([("body", read, want["koerper"])] if "koerper" in want else [])):
        if got != wanted:
            found.append(f"{what} {got!r} instead of {wanted!r}")
    return found


def with_token(headers, token):
    return {k: f"Bearer {token}" if v == "<zeichen>" else v for k, v in (headers or {}).items()}


def plain_ways(base, token, which, cases, moved):
    """[(name, deviations)] and [(name, why it was not asked)]"""
    asked, left = [], []
    for case in cases:
        request = case["anfrage"]
        if case["anwendung"] == "ohne_kennung":
            left.append((case["name"], "a built service always has a static key"))
        elif case["anwendung"] != which:
            continue
        elif request.get("innen"):
            left.append((case["name"], "only the session sets this switch; the tunnel covers it"))
        else:
            url = base + request["path"] + ("?" + request["query"] if request.get("query") else "")
            body = base64.b64decode(request["koerper_b64"]) if request.get("koerper_b64") else None
            answer = ask(url, request["method"], with_token(request.get("headers"), token), body)
            asked.append((case["name"], compare(expected(case, moved)["erwartet"], *answer)))
    return asked, left


def tunnel_ways(base, token, cases, moved):
    """One real session, in the order of the file: the counters move with every
    seal, and a case left out would shift all that follow."""
    from klient.frames import unpack
    from klient.session import Session
    session, asked = Session(base), []
    for case in cases:
        shape = case["gestalt"]
        if shape == "rahmen":
            head = dict(case["rahmen"])
            if "headers" in head:
                head["headers"] = with_token(head["headers"], token)
            sent = session.seal(head, base64.b64decode(case.get("rahmen_koerper_b64", "")))
        elif shape == "versiegelter_unsinn":
            sent = session.out.encrypt_with_ad(b"", b"no frame")
        elif shape in ("kein_siegel", "fremde_sitzung"):
            sent = b"no seal"
        else:
            raise ValueError(f"a shape this probe does not know: {shape}")
        status, answer = session.send(sent, case.get("fremder_name"))
        want = expected(case, moved, tunnel=True)
        found = compare(want["aussen"], status, {}, answer)
        if not found and "innen" in want:
            inner, body = unpack(session.open(answer))
            found = compare(want["innen"], inner["status"], inner.get("headers", {}), body)
        asked.append((case["name"], found))
    return asked


def main(argv=None):
    p = argparse.ArgumentParser()
    p.add_argument("--gegen", required=True, help="the address of the running service")
    p.add_argument("--zeichen", required=True, help="a valid token")
    p.add_argument("--welche", default="mit_kennung", choices=["mit_kennung", "geschlossen"],
                   help="whether this service has its plain ways open or closed")
    a = p.parse_args(argv)
    base = a.gegen.rstrip("/")
    try:
        place(base)
        # First what is measured at all: another service may sit on the port.
        status, _, body = ask(base + "/v2/key")
        if status != 200:
            print(f"NOT MEASURED: /v2/key answers {status}")
            return 2
        print(f"  the service calls itself {json.loads(body)['fingerprint']}")
        cases, moved = table("wege.json"), moved_cases()
        asked, left = plain_ways(base, a.zeichen, a.welche, cases["faelle"], moved)
        if a.welche == "geschlossen":
            asked += tunnel_ways(base, a.zeichen, cases["tunnel"], moved)
        else:
            left.append(("the tunnel", "its cases belong to a service with the plain ways closed"))
    except (OSError, ValueError, KeyError, RuntimeError, ImportError) as error:
        print(f"NOT MEASURED: {type(error).__name__}: {error}")
        return 2
    bad = [(name, found) for name, found in asked if found]
    print(f"\n  same: {len(asked) - len(bad)}   deviations: {len(bad)}   not asked: {len(left)}")
    for name, found in bad:
        print(f"    DEVIATION  {name}: " + "; ".join(found))
    for name, why in left:
        print(f"    not asked  {name}: {why}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())

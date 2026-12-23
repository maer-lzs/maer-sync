# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The probes in werkzeug/ see what they are there to see.

Nobody runs them in the gate, since they want a running service. Here they meet
a small one that answers as the recorded tables say, and then with one fault
each: a probe that stays green over a fault, or that cannot get through on a
sound service, is the fault these cases are for.
"""
import base64
import concurrent.futures
import hashlib
import importlib.util
import json
import pathlib
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
TOOLS = ROOT / "werkzeug"
TOKEN = "-".join(("the", "witness", "signs", "in"))
GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def vectors(name):
    return json.loads((ROOT / "vektoren" / name).read_text(encoding="utf-8"))


def load(name):
    """A probe or a part of its client, as a module."""
    sys.path.insert(0, str(TOOLS))
    try:
        return importlib.import_module(name)
    finally:
        sys.path.remove(str(TOOLS))


def need_cryptography():
    if importlib.util.find_spec("cryptography") is None:
        raise unittest.SkipTest("no package cryptography here, so no session can be opened")


class Answers(socketserver.BaseRequestHandler):
    """One connection to the small service."""

    def handle(self):
        service, data = self.server, b""
        while b"\r\n\r\n" not in data:
            part = self.request.recv(65536)
            if not part:
                return
            data += part
            service.raw += part
        head, body = data.split(b"\r\n\r\n", 1)
        first, *lines = head.decode("latin-1").split("\r\n")
        headers = {k.lower(): v for k, v in (line.split(": ", 1) for line in lines)}
        while len(body) < int(headers.get("content-length", 0)):
            body += self.request.recv(65536)
        method, target, _ = first.split(" ")
        if "upgrade" in headers:
            return self.upgrade(target, headers)
        status, answer, *more = service.answer(method, target, headers, body)
        more = "".join(f"{k}: {v}\r\n" for k, v in (more[0] if more else {}).items())
        self.request.sendall(f"HTTP/1.1 {status} X\r\nContent-Length: {len(answer)}\r\nConnection: close\r\n{more}\r\n".encode() + answer)

    def upgrade(self, target, headers):
        service = self.server
        allowed = target == "/v1/changes" and headers.get("authorization") == f"Bearer {TOKEN}"
        service.upgrades += allowed
        if not allowed or service.fault == {1: "refuses the first", 2: "refuses the second"}.get(service.upgrades):
            if service.fault == "body in a later piece":
                self.request.sendall(b"HTTP/1.1 403 X\r\nTransfer-Encoding: chunked\r\n\r\n")
                service.pause.wait(0.1)
                self.request.sendall(b"0\r\n\r\n")
            else:
                status = 400 if service.fault == "refuses otherwise" else 403
                self.request.sendall(b"HTTP/1.1 %d X\r\nContent-Length: 0\r\n\r\n" % status)
            return
        if service.fault == "proves another key":
            headers["sec-websocket-key"] = "another"
        proof = base64.b64encode(hashlib.sha1((headers["sec-websocket-key"] + GUID).encode()).digest()).decode()
        # On the list before the answer goes out: whoever reads it may write at
        # once, and that has to reach this line.
        if service.fault != "forgets the second" or service.upgrades != 2:
            service.listeners.append(self.request)
        self.request.sendall(f"HTTP/1.1 101 X\r\nSec-WebSocket-Accept: {proof}\r\n\r\n".encode())
        if service.fault == "closes the second" and service.upgrades == 2:
            return
        if service.fault == "sends half a frame" and service.upgrades == 2:
            self.request.sendall(b"\x81")
        if service.fault == "hands on what was before" and service.said:
            self.request.sendall(service.said[-1])
        try:
            while self.request.recv(65536):
                pass
        finally:
            if self.request in service.listeners:
                service.listeners.remove(self.request)


class Service(socketserver.ThreadingTCPServer):
    daemon_threads = allow_reuse_address = True

    def __init__(self, fault="", cases=()):
        super().__init__(("127.0.0.1", 0), Answers)
        self.fault, self.cases = fault, cases
        self.writes = 0
        self.raw, self.upgrades, self.listeners, self.said, self.written = b"", 0, [], [], set()
        self.pause = threading.Event()
        self.base = "http://127.0.0.1:%d" % self.server_address[1]
        threading.Thread(target=self.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True).start()

    def __exit__(self, *_):
        self.shutdown()
        self.server_close()

    def handle_error(self, *_):
        pass  # a client that hangs up is part of the cases

    def answer(self, method, target, headers, body):
        if target == "/v2/key" and self.fault != "no key":
            if hasattr(self, "elsewhere"):
                return 302, b"", {"Location": self.elsewhere + "/v2/key"}
            return 200, json.dumps({"key": base64.b64encode(bytes(32)).decode(), "fingerprint": "SMALL"}).encode()
        for case, want in self.cases:
            asked = case["anfrage"]
            wanted = target == asked["path"] + ("?" + asked["query"] if asked.get("query") else "") and method == asked["method"]
            token = {k.lower(): v for k, v in (asked.get("headers") or {}).items()}.get("authorization", "").replace("<zeichen>", f"Bearer {TOKEN}")
            if wanted and headers.get("authorization", "") == token and body == base64.b64decode(asked.get("koerper_b64", "")):
                status = 500 if self.fault == case["name"] else want["status"]
                fields = want.get("koerper", {**dict.fromkeys(want.get("felder", []), 1),
                                              **({"reason": want["grund"]} if "grund" in want else {})})
                return status, json.dumps(fields).encode(), want.get("kopfzeilen") or {}
        if method == "PUT" and headers.get("authorization") == f"Bearer {TOKEN}":
            self.writes += 1
            if target in self.written or self.fault == f"takes no write {self.writes}":
                return 412, b"{}"
            self.written.add(target)
            scope = "another" if self.fault == "names another scope" else target.split("scope=")[1]
            word = json.dumps({"kind": "playback", "scope": scope, "version": "1"}).encode()
            self.said.append((b"\x82" if self.fault == "tells in bytes" else b"\x81") + bytes([len(word)]) + word)
            for listener in [] if self.fault == "tells nobody" else list(self.listeners):
                try:
                    listener.sendall(self.said[-1])
                except OSError:
                    pass  # it left, and that is no reason to leave the writer without an answer
            return 200, b"{}"
        return 404, b"{}"


def probe(name, service, *more):
    done = subprocess.run([sys.executable, str(TOOLS / f"{name}.py"), "--gegen", service.base, "--zeichen", TOKEN, *more],
                          capture_output=True, text=True, timeout=60)
    return done.returncode, done.stdout + done.stderr


class TheSocketProbe(unittest.TestCase):
    def test_a_sound_service_passes_again_and_again(self):
        with Service() as service:
            for run in (1, 2):
                code, out = probe("horchprobe", service, "--frist", "2")
                self.assertEqual(code, 0, f"run {run}: {out}")

    def test_a_listener_that_left_does_not_cost_another_its_answer(self):
        # The probe closes a line and writes right after it, so the small
        # service can meet a socket whose other end is gone.
        ask = load("klient.http").ask
        left = socket.socket()
        left.close()
        with Service() as service:
            service.listeners.append(left)
            status, _, _ = ask(service.base + "/v1/doc/playback?scope=a", "PUT", {"Authorization": f"Bearer {TOKEN}"}, b"{}")
        self.assertEqual(status, 200)

    def test_each_fault_is_a_deviation(self):
        faults = (("refuses the second", "the new upgrade is accepted"),
                  ("closes the second", "nothing is handed on later: 'gone'"),
                  ("sends half a frame", "nothing is handed on later: 'torn'"),
                  ("hands on what was before", "nothing is handed on later"),
                  ("tells nobody", "the announcement comes as text"),
                  ("forgets the second", "the same line hears it"),
                  ("proves another key", "it proves the key of this upgrade"),
                  ("names another scope", "it names kind, scope and version"),
                  ("tells in bytes", "the announcement comes as text"),
                  ("takes no write 1", "the write is taken"),
                  ("takes no write 2", "the write without a listener is taken"),
                  ("takes no write 3", "the next write is taken"),
                  ("refuses the first", "the upgrade is accepted"),
                  ("refuses otherwise", "status"),
                  ("body in a later piece", "bytes of the body"))
        # Side by side, since a probe waits its time out for what must not come;
        # and long enough that a busy host does not pass for a silent service.
        def ask(fault):
            with Service(fault) as service:
                return probe("horchprobe", service, "--frist", "2")
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            answers = dict(zip((fault for fault, _ in faults), pool.map(ask, [fault for fault, _ in faults])))
        for fault, says in faults:
            with self.subTest(fault=fault):
                code, out = answers[fault]
                self.assertEqual(code, 1, out)
                self.assertRegex(out, f"DEVIATION .*{says}")

    def test_a_service_without_a_key_is_not_measured(self):
        with Service("no key") as service:
            for name in ("horchprobe", "gegenprobe"):
                self.assertEqual(probe(name, service)[0], 2, name)

    def test_an_address_over_tls_gets_no_token_in_the_clear(self):
        line = load("horchprobe").Line
        with Service() as service:
            with self.assertRaises(OSError):
                line(service.base.replace("http:", "https:"), "/v1/changes", {"Authorization": f"Bearer {TOKEN}"})
            self.assertNotIn(TOKEN.encode(), service.raw)


class ThePlainProbe(unittest.TestCase):
    def cases(self):
        module = load("gegenprobe")
        moved = module.moved_cases()
        return [(c, module.expected(c, moved)["erwartet"]) for c in vectors("wege.json")["faelle"]
                if c["anwendung"] == "mit_kennung" and not c["anfrage"].get("innen")]

    def test_one_other_answer_is_named_and_the_others_are_not(self):
        cases = self.cases()
        self.assertGreater(len(cases), 15)
        with Service("Liste", cases) as service:
            code, out = probe("gegenprobe", service)
        self.assertEqual(code, 1, out)
        named = [line.split("DEVIATION  ")[1].split(": ")[0] for line in out.splitlines() if "DEVIATION" in line]
        self.assertEqual(named, ["Liste"], out)

    def test_every_moved_case_is_in_the_table_and_really_moved(self):
        module, recorded = load("gegenprobe"), vectors("wege.json")
        entries = vectors("wege-v6.json")["moved"]
        self.assertGreater(len(entries), 0)
        for entry in entries:
            with self.subTest(case=entry["name"]):
                found = [c for c in recorded[entry["table"]] if c["name"] == entry["name"]]
                self.assertEqual(len(found), 1)
                now = module.expected(found[0], {(entry["table"], entry["name"]): entry}, entry["table"] == "tunnel")
                for part, want in now.items():
                    self.assertNotEqual({k: found[0].get(part, {}).get(k) for k in want}, want)
                self.assertIn("CONTRACT.md", entry["why"])


class TheClient(unittest.TestCase):
    def test_a_redirect_is_not_followed(self):
        ask = load("klient.http").ask
        with Service() as other, Service() as service:
            service.elsewhere = other.base
            status, _, _ = ask(service.base + "/v2/key", headers={"Authorization": f"Bearer {TOKEN}"})
            self.assertEqual((status, other.raw), (302, b""))

    def test_the_handshake_makes_the_published_numbers(self):
        need_cryptography()
        from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey
        handshake = load("klient.handshake")
        b = bytes.fromhex
        published = vectors("noise-nk.json")["vectors"]
        self.assertGreater(len(published), 1)
        for v in published:
            key = lambda name: X25519PrivateKey.from_private_bytes(b(v[name]))
            caller = handshake.HandshakeState(initiator=True, prologue=b(v["init_prologue"]),
                                              remote_static=b(v["init_remote_static"]), ephemeral_private=key("init_ephemeral"))
            holder = handshake.HandshakeState(initiator=False, prologue=b(v["resp_prologue"]),
                                              static_private=key("resp_static"), ephemeral_private=key("resp_ephemeral"))
            first, second, *later = v["messages"]
            for sender, receiver, m in ((caller, holder, first), (holder, caller, second)):
                self.assertEqual(sender.write_message(b(m["payload"])).hex(), m["ciphertext"])
                self.assertEqual(receiver.read_message(b(m["ciphertext"])).hex(), m["payload"])
            self.assertEqual(caller.handshake_hash.hex(), v.get("handshake_hash", caller.handshake_hash.hex()))
            ways = (caller.split()[0], holder.split()[0])
            for n, m in enumerate(later):
                self.assertEqual(ways[n % 2].encrypt_with_ad(b"", b(m["payload"])).hex(), m["ciphertext"])


class TheProbeOfTheSecrets(unittest.TestCase):
    BUILD = """#!/usr/bin/env python3
import http.server, os, sys
if sys.argv[1] != "serve":
    sys.exit(0)
class Small(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200 if self.path == "/v1/health" else 404)
        self.end_headers()
host, port = os.environ["MAER_SYNC_BIND"].split(":")
http.server.HTTPServer((host, int(port)), Small).serve_forever()
"""

    def test_a_handshake_that_fails_is_not_measured(self):
        need_cryptography()
        with tempfile.TemporaryDirectory() as work:
            build = pathlib.Path(work) / "build"
            build.write_text(self.BUILD, encoding="utf-8")
            build.chmod(0o755)
            done = subprocess.run([sys.executable, str(TOOLS / "geheimnisprobe.py"), str(build)],
                                  capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        self.assertIn("/v2/key answers 404", done.stdout)

    def test_a_credential_in_the_log_is_a_deviation(self):
        module, found = load("geheimnisprobe"), {}
        module.ways = lambda base, service, command, check: service.wait() or {"the-hidden-one"}
        for says, count in (("the-hidden-one", 1), ("nothing", 0)):
            with self.subTest(says=says), tempfile.TemporaryDirectory() as work:
                build = pathlib.Path(work) / "build"
                build.write_text(f'#!/bin/sh\n[ "$1" = serve ] || exit 0\nfor i in 1 2 3 4 5 6 7 8 9 10 11; do echo maer.sync; done\n'
                                 f'echo {says}\n', encoding="utf-8")
                build.chmod(0o755)
                module.run(str(build), work, lambda what, got, want: found.update({what: (got, want)}))
                self.assertEqual(found, {"the log has lines": (True, True), "the log holds no credential": (count, 0)})

    def test_every_credential_that_travels_is_looked_for_in_the_log(self):
        class Session:
            def ask(self, *_):
                return 200, {}, b'{"token": "t1"}'
        inside = load("geheimnisprobe").Inside(Session())
        inside.ask("POST", "/v1/token", {"owner": "o", "proof": "p1"})
        inside.ask("POST", "/v1/password", {"owner": "o", "current": {"secret": "s1"}, "new": {"proof": "p2", "salt": "x"}})
        self.assertEqual(inside.seen, {"t1", "p1", "s1", "p2"})


if __name__ == "__main__":
    unittest.main()

# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""Runs the table of the changes socket against a RUNNING service.

    python3 werkzeug/horchprobe.py --gegen http://127.0.0.1:8081 --zeichen <token>

The standard library has no WebSocket client, so one stands here: the upgrade
of RFC 6455 and as much of its frames as this probe needs. A client of somebody
else would bring the comfort of forgiving faults, and those are what this probe
is there to see.

**What cannot be measured here.** A close code is visible only after the
upgrade was accepted. A refusal before that is an HTTP status, and which one is
held in `vektoren/abweisung.json`.

Each run writes to scopes of its own, so it can be repeated against one store.
Exit 0: everything as expected. 1: at least one deviation. 2: not measured.
"""

import argparse, base64, hashlib, json, os, socket, ssl, struct, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from klient.http import ask, place

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


class Line:
    """A WebSocket, as far as this probe needs one. Over TLS when the address
    says so: the first request already carries the token."""

    def __init__(self, base, path, headers, wait=5.0):
        secure, host, port = place(base)
        self.wait = wait
        self.s = socket.create_connection((host, port), timeout=10)
        if secure:
            tls = ssl.create_default_context()
            tls.minimum_version = ssl.TLSVersion.TLSv1_2
            self.s = tls.wrap_socket(self.s, server_hostname=host)
        key = base64.b64encode(os.urandom(16)).decode()
        self.expected = base64.b64encode(hashlib.sha1((key + GUID).encode()).digest()).decode()
        lines = [f"GET {path} HTTP/1.1", f"Host: {host}:{port}", "Upgrade: websocket", "Connection: Upgrade",
                 f"Sec-WebSocket-Key: {key}", "Sec-WebSocket-Version: 13", *(f"{k}: {v}" for k, v in headers.items())]
        self.s.sendall(("\r\n".join(lines) + "\r\n\r\n").encode())
        self.buffer = b""
        while b"\r\n\r\n" not in self.buffer:
            self._more("before the head was whole")
        head, self.buffer = self.buffer.split(b"\r\n\r\n", 1)
        first, *rest = head.decode("utf-8", "replace").split("\r\n")
        self.status = int(first.split(" ")[1])
        self.headers = {k.lower(): v for k, v in (line.split(": ", 1) for line in rest if ": " in line)}

    def _more(self, when="inside a frame"):
        part = self.s.recv(65536)
        if not part:
            raise EOFError(f"the line closed {when}")
        self.buffer += part

    def _read(self, n):
        while len(self.buffer) < n:
            self._more()
        out, self.buffer = self.buffer[:n], self.buffer[n:]
        return out

    def body(self):
        """All that follows the head of a refusal, until the service closes
        the line or says nothing more."""
        self.s.settimeout(self.wait)
        try:
            while True:
                self._more()
        except (TimeoutError, EOFError, ConnectionResetError):
            return self.buffer

    def send(self, data):
        """A frame of a client is ALWAYS masked, as RFC 6455 wants it."""
        n = len(data)
        head = b"\x82" + (bytes([0x80 | n]) if n < 126 else b"\xfe" + struct.pack("!H", n) if n < 65536
                          else b"\xff" + struct.pack("!Q", n))
        mask = os.urandom(4)
        self.s.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def receive(self):
        """(kind, content) of the next frame. A line on which nothing comes is
        "quiet", and one that is gone is "gone": the two are not the same."""
        self.s.settimeout(self.wait)
        try:
            self._read(0) if self.buffer else self._more()
        except TimeoutError:
            return "quiet", None
        except (EOFError, ConnectionResetError):
            return "gone", None
        try:
            first = self._read(2)
            length = first[1] & 0x7F
            if length > 125:
                length = int.from_bytes(self._read(2 if length == 126 else 8), "big")
            content = self._read(length)
        except (TimeoutError, EOFError, ConnectionResetError):
            return "torn", None
        kind = {0x1: "text", 0x2: "bytes", 0x8: "closed"}.get(first[0] & 0x0F, "other")
        if kind == "closed":
            return kind, struct.unpack("!H", content[:2])[0] if len(content) >= 2 else None
        return kind, content

    def close(self):
        self.s.close()


class Report:
    def __init__(self):
        self.good, self.bad = 0, 0

    def check(self, name, got, want):
        same = got == want
        self.good, self.bad = self.good + same, self.bad + (not same)
        print(f"    same       {name}" if same else f"    DEVIATION  {name}: {got!r} instead of {want!r}")


def refusals(report, base, wait):
    with open(os.path.join(ROOT, "vektoren", "abweisung.json"), encoding="utf-8") as f:
        cases = json.load(f)["faelle"]
    print(f"\n  refused before the upgrade ({len(cases)} recorded cases)")
    for case in cases:
        line = Line(base, case["anfrage"]["path"], case["anfrage"].get("headers") or {}, wait)
        report.check(f"{case['name']}: status", line.status, case["erwartet"]["status"])
        # A body sent in pieces has bytes even when it holds nothing.
        report.check(f"{case['name']}: bytes of the body", len(line.body()), case["erwartet"]["koerper_bytes"])
        line.close()


def write(base, token, scope):
    return ask(f"{base}/v1/doc/playback?scope={scope}", "PUT",
               {"Authorization": f"Bearer {token}", "X-Maer-Format": "1"}, b'{"a": 1}')[0]


def announcement(content):
    try:
        return json.loads(content)
    except (TypeError, ValueError):
        return content


def plain_ways(report, base, token, wait):
    scopes = [f"horchprobe-{os.urandom(6).hex()}" for _ in range(3)]
    say = lambda scope: {"kind": "playback", "scope": scope, "version": "1"}
    access = {"Authorization": f"Bearer {token}"}

    print("\n  an open socket hears its announcement")
    line = Line(base, "/v1/changes", access, wait)
    report.check("the upgrade is accepted", line.status, 101)
    report.check("it proves the key of this upgrade", line.headers.get("sec-websocket-accept"), line.expected)
    report.check("the write is taken", write(base, token, scopes[0]), 200)
    kind, content = line.receive()
    report.check("the announcement comes as text", kind, "text")
    report.check("it names kind, scope and version", announcement(content), say(scopes[0]))
    line.close()

    print("\n  a new socket hears nothing from before")
    report.check("the write without a listener is taken", write(base, token, scopes[1]), 200)
    late = Line(base, "/v1/changes", access, wait)
    report.check("the new upgrade is accepted", late.status, 101)
    report.check("nothing is handed on later", late.receive()[0], "quiet")
    # Quiet says something only about a line that can hear.
    report.check("the next write is taken", write(base, token, scopes[2]), 200)
    report.check("the same line hears it", announcement(late.receive()[1]), say(scopes[2]))
    late.close()


def sealed_ways(report, base, token, wait):
    from klient.session import Session
    scope = f"horchprobe-{os.urandom(6).hex()}"
    access = {"authorization": f"Bearer {token}"}
    word = {"method": "GET", "target": "/v1/changes"}

    print("\n  a sealed socket")
    mine = Session(base)
    line = Line(base, "/v1/changes", {"X-Maer-Session": mine.name}, wait)
    report.check("the upgrade is accepted", line.status, 101)
    # Only the sealed frame with the token puts the socket on the list.
    line.send(mine.seal({**word, "headers": access}))
    # The write needs a session of its own: with the plain ways closed an
    # ordinary one is refused, and nothing would be announced.
    status, _, _ = Session(base).ask("PUT", f"/v1/doc/playback?scope={scope}", b'{"a": 1}', {**access, "x-maer-format": "1"})
    report.check("the write through another session is taken", status, 200)
    kind, content = line.receive()
    report.check("the announcement comes as bytes", kind, "bytes")
    report.check("it opens in this session and names the scope",
                 announcement(mine.open(content)) if kind == "bytes" else None,
                 {"kind": "playback", "scope": scope, "version": "1"})
    line.close()

    print("\n  a first word the service does not take")
    for name, word_of, code in (("a word that is not sealed", lambda s: b"no seal", 4400),
                                ("a sealed word without a token", lambda s: s.seal(word), 4401)):
        mine = Session(base)
        line = Line(base, "/v1/changes", {"X-Maer-Session": mine.name}, wait)
        report.check(f"{name}: the upgrade is accepted first", line.status, 101)
        line.send(word_of(mine))
        report.check(f"{name}: closed", line.receive(), ("closed", code))
        line.close()


def main(argv=None):
    p = argparse.ArgumentParser()
    p.add_argument("--gegen", required=True, help="the address of the running service")
    p.add_argument("--zeichen", required=True, help="a valid token")
    p.add_argument("--geschlossen", action="store_true", help="this service has its plain ways closed")
    p.add_argument("--frist", type=float, default=3.0, help="seconds to wait for a frame")
    a = p.parse_args(argv)
    base = a.gegen.rstrip("/")
    try:
        place(base)
        # First what is measured at all: another service may sit on the port.
        status, _, body = ask(base + "/v2/key")
        if status != 200:
            print(f"  NOT MEASURED: /v2/key answers {status}")
            return 2
        print(f"  the service calls itself {json.loads(body)['fingerprint']}")
        report = Report()
        refusals(report, base, a.frist)
        (sealed_ways if a.geschlossen else plain_ways)(report, base, a.zeichen, a.frist)
    except (OSError, EOFError, ValueError, KeyError, RuntimeError, ImportError) as error:
        print(f"  NOT MEASURED: {type(error).__name__}: {error}")
        return 2
    print(f"\n  same: {report.good}   deviations: {report.bad}")
    return 1 if report.bad else 0


if __name__ == "__main__":
    sys.exit(main())

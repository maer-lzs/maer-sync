# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""One sealed session with a running service, from the side of a device."""
import base64
import json

from .frames import pack, unpack
from .handshake import HandshakeState
from .http import ask

OCTETS = {"Content-Type": "application/octet-stream"}


class NoSession(RuntimeError):
    """The service gave no session, so nothing inside one was measured."""


def static_key(base):
    """(the static key, its fingerprint) as contract version 6 gives them."""
    status, _, body = ask(base + "/v2/key")
    if status != 200:
        raise NoSession(f"/v2/key answers {status}")
    try:
        found = json.loads(body)
        return base64.b64decode(found["key"]), found["fingerprint"]
    except (ValueError, KeyError, TypeError) as error:
        raise NoSession("/v2/key names no key") from error


class Session:
    def __init__(self, base):
        self.base = base
        caller = HandshakeState(initiator=True, remote_static=static_key(base)[0])
        status, headers, answer = ask(base + "/v1/session", "POST", OCTETS, caller.write_message(b""))
        if status != 200 or "x-maer-session" not in headers:
            raise NoSession(f"the handshake answers {status}")
        self.name = headers["x-maer-session"]
        try:
            caller.read_message(answer)
        except Exception as error:
            raise NoSession("the handshake does not come from the holder of the key") from error
        self.out, self.back = caller.split()

    def seal(self, head, body=b""):
        return self.out.encrypt_with_ad(b"", pack(head, body))

    def open(self, sealed):
        return self.back.decrypt_with_ad(b"", sealed)

    def send(self, sealed, name=None):
        """The outer (status, body) of bytes sent under this session."""
        status, _, answer = ask(self.base + "/v1/session", "POST", {"X-Maer-Session": name or self.name, **OCTETS}, sealed)
        return status, answer

    def ask(self, method, target, body=b"", headers=None):
        """The inner (status, headers, body), or the outer status when the
        service answers outside the session."""
        status, answer = self.send(self.seal({"method": method, "target": target, "headers": headers or {}}, body))
        if status != 200:
            return status, {}, b""
        head, inner = unpack(self.open(answer))
        return head["status"], {k.lower(): v for k, v in head.get("headers", {}).items()}, inner

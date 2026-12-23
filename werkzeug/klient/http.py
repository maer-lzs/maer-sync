# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""Plain requests of the probes, and where they go.

A probe carries a token that opens an account. It goes to the service named on
the command line and nowhere else: no redirect is followed, and no proxy of the
environment is used.
"""
import urllib.error
import urllib.parse
import urllib.request


class _Stay(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None


_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}), _Stay)


def place(base):
    """(whether TLS, host, port) of an address, or ValueError."""
    parts = urllib.parse.urlsplit(base)
    if parts.scheme not in ("http", "https") or not parts.hostname or parts.path not in ("", "/"):
        raise ValueError(f"not an address of a service: {base}")
    secure = parts.scheme == "https"
    return secure, parts.hostname, parts.port or (443 if secure else 80)


def ask(url, method="GET", headers=None, body=None, timeout=30):
    """(status, headers with lower case names, body)"""
    request = urllib.request.Request(url, method=method, data=body, headers=headers or {})
    try:
        with _OPENER.open(request, timeout=timeout) as answer:
            return answer.status, {k.lower(): v for k, v in answer.headers.items()}, answer.read()
    except urllib.error.HTTPError as answer:
        with answer:
            return answer.code, {k.lower(): v for k, v in answer.headers.items()}, answer.read()

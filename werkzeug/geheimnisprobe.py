# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""Contract version 6 against a RUNNING build: every way of a secret, from the
side of a device, as the app goes it.

    python3 werkzeug/geheimnisprobe.py <build>

The build runs in a THROWAWAY setup: a free port on 127.0.0.1, a store and a
key of its own in a folder that is gone after the run. Never against a service
somebody uses.

The witnesses of the service check its decisions without a network. This probe
checks what only a real run shows: that the build answers these ways on the
line, inside the session, with the commands of the operator beside it.

It derives as a device does: PBKDF2 from `hashlib`, HKDF by hand after RFC
5869. Before it measures anything it holds both against
`vektoren/sign-in-v6.json`; when that fails it stops, since it would measure
its own fault.

Exit 0: every line as expected. 1: at least one deviation. 2: not measured
(the derivation, the start, the handshake).
"""

import base64, hashlib, hmac, json, os, socket, subprocess, sys, tempfile, time, unicodedata

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from klient.http import ask

OWNER, OLD, ROUNDS = "probe", "ein altes passwort der fassung fuenf", 600000
#: The fields of a body, sent or received, whose value opens an account.
CREDENTIALS = ("secret", "proof", "token")


def hkdf(key_material, info, length=32):
    prk = hmac.new(b"\x00" * 32, key_material, hashlib.sha256).digest()
    out, block, i = b"", b"", 1
    while len(out) < length:
        block = hmac.new(prk, block + info + bytes([i]), hashlib.sha256).digest()
        out += block
        i += 1
    return out[:length]


def derive(password, salt, rounds=ROUNDS):
    p = unicodedata.normalize("NFC", password).encode("utf-8")
    m = hashlib.pbkdf2_hmac("sha256", p, salt, rounds, 32)
    return hkdf(m, b"maer sign in v1"), hkdf(m, b"maer feed auth v2")


def calibrate():
    """The name of the first vector this derivation misses, or None."""
    with open(os.path.join(ROOT, "vektoren", "sign-in-v6.json"), encoding="utf-8") as f:
        vectors = json.load(f)["vectors"]
    if not vectors:
        return "the file, which holds none"
    for v in vectors:
        sign_in, feed = derive(bytes.fromhex(v["password_utf8_hex"]).decode("utf-8"), bytes.fromhex(v["salt_hex"]), v["rounds"])
        if sign_in.hex() != v["sign_in_hex"] or feed.hex() != v["feed_hex"]:
            return v["name"]
    return None


def credentials_in(body):
    """Every value under a field of CREDENTIALS, at any depth."""
    if isinstance(body, list):
        return [v for item in body for v in credentials_in(item)]
    if not isinstance(body, dict):
        return []
    own = [v for k, v in body.items() if k in CREDENTIALS and isinstance(v, str) and v]
    return own + [v for value in body.values() for v in credentials_in(value)]


class Inside:
    """A session that keeps every credential that went through it, so that the
    log is searched for all of them and not for a list somebody keeps."""

    def __init__(self, session):
        self.session, self.seen = session, set()

    def ask(self, method, target, body=None, headers=None):
        raw = json.dumps(body).encode() if body is not None else b""
        status, got, answer = self.session.ask(method, target, raw, headers)
        try:
            answer = json.loads(answer)
        except ValueError:
            answer = {}
        self.seen.update(credentials_in(body), credentials_in(answer))
        return status, got, answer if isinstance(answer, dict) else {}


def b64(data):
    return base64.b64encode(data).decode()


def change(current, proof, salt, device):
    return {"owner": OWNER, "device": device, "current": {"secret": current},
            "new": {"proof": b64(proof), "salt": b64(salt), "kdf": "pbkdf2-hmac-sha256", "rounds": ROUNDS}}


class NotMeasured(RuntimeError):
    pass


def run(build, place, check):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    log = os.path.join(place, "log.txt")
    env = dict(os.environ, MAER_SYNC_DB=os.path.join(place, "sync.sqlite"), MAER_SYNC_KEY=os.path.join(place, "identity.key"),
               MAER_SYNC_BIND=f"127.0.0.1:{port}", MAER_SYNC_PLAIN_WAYS="on")

    def command(*args, given=None):
        return subprocess.run([build, *args], env=env, input=given, capture_output=True, text=True, timeout=60)

    for args, given in ((("key", "--new"), None), (("account", OWNER), OLD + "\n")):
        done = command(*args, given=given)
        if done.returncode != 0:
            raise NotMeasured(f"{args[0]} ends with {done.returncode}: {done.stderr.strip()}")
    with open(log, "w", encoding="utf-8") as out:
        service = subprocess.Popen([build, "serve"], env=env, stdout=out, stderr=subprocess.STDOUT)
    try:
        seen = ways(f"http://127.0.0.1:{port}", service, command, check)
    finally:
        service.terminate()
        try:
            service.wait(timeout=10)
        except subprocess.TimeoutExpired:
            service.kill()
            service.wait()
    with open(log, encoding="utf-8") as f:
        text = f.read()
    check("the log has lines", text.count("maer.sync") > 10, True)
    check("the log holds no credential", sum(text.count(value) for value in seen), 0)


def ways(base, service, command, check):
    from klient.session import Session
    for _ in range(100):
        if service.poll() is not None:
            raise NotMeasured(f"the service ended with {service.returncode}")
        try:
            if ask(base + "/v1/health")[0] == 200:
                break
        except OSError:
            pass
        time.sleep(0.1)
    else:
        raise NotMeasured("the service did not come up")

    check("GET /v1/key is no path any more", ask(base + "/v1/key")[0], 404)
    status, headers, _ = ask(base + "/v2/key")
    check("GET /v2/key", (status, headers.get("x-maer-contract")), (200, "6"))
    plain = json.dumps({"owner": OWNER, "secret": OLD}).encode()
    for method, path in (("POST", "/v1/token"), ("GET", "/v1/salt?owner=" + OWNER), ("POST", "/v1/password")):
        status, _, _ = ask(base + path, method, {"Content-Type": "application/json"}, plain if method == "POST" else None)
        check(f"{method} {path.split('?')[0]} from outside a session", status, 426)

    t = Inside(Session(base))
    salt_of = lambda owner: t.ask("GET", "/v1/salt?owner=" + owner)
    sign_in = lambda **body: t.ask("POST", "/v1/token", body)

    status, _, body = salt_of(OWNER)
    check("the salt of an account of version 5", (status, body.get("form")), (200, "secret"))
    (status, _, one), (_, _, two) = salt_of("nobody"), salt_of("nobody")
    check("the salt of no account is steady and of the form proof",
          (status, one == two, one.get("form"), one.get("rounds")), (200, True, "proof", ROUNDS))

    # A token of the old form, which the move has to withdraw.
    status, _, body = sign_in(owner=OWNER, secret=OLD, device="old")
    check("sign in as version 5 before the move", status, 200)
    old_token = body.get("token", "")

    password, salt = "korrekt pferd batterie heftklammer", os.urandom(16)
    status, _, _ = t.ask("POST", "/v1/password", change(OLD, derive(password, salt)[0], salt, "probe"))
    check("the move through /v1/password", status, 200)
    status, headers, _ = t.ask("GET", "/v1/doc/playback?scope=x", headers={"Authorization": f"Bearer {old_token}"})
    check("the old token after the move", (status, headers.get("x-maer-refusal")), (401, "password-changed"))

    # Sign in as a second device does: fetch the salt, derive, send the proof.
    _, _, body = salt_of(OWNER)
    check("the salt after the move is the chosen one", (body.get("form"), body.get("salt")), ("proof", b64(salt)))
    proof = derive(password, base64.b64decode(body.get("salt", "")), body.get("rounds", 1))[0]
    check("sign in with the proof", sign_in(owner=OWNER, proof=b64(proof), device="second")[0], 200)
    check("the old password after the move", sign_in(owner=OWNER, secret=OLD, device="x")[0], 401)

    # The password for one use, from the operator.
    done = command("reset", OWNER)
    once = done.stdout.split(": ", 1)[1].split()[0] if done.returncode == 0 and ": " in done.stdout else ""
    check("reset gives a password for one use", (done.returncode, len(once)), (0, 24))
    check("sign in with it", sign_in(owner=OWNER, secret=once, device="x")[0], 428)
    check("the salt after reset", salt_of(OWNER)[2].get("form"), "secret")
    third, salt = "ein drittes passwort mit laenge", os.urandom(16)
    status, _, _ = t.ask("POST", "/v1/password", change(once, derive(third, salt)[0], salt, "after-reset"))
    check("the change with the password for one use", status, 200)

    done = command("devices", OWNER)
    forms = sorted(line.split()[1] for line in done.stdout.splitlines() if line.startswith("device="))
    check("devices names every form", (done.returncode, forms), (0, ["form=move", "form=proof", "form=reset", "form=secret"]))

    # The limit of attempts, straight from the loop (no X-Real-IP).
    tries = [sign_in(owner="guess", secret=f"wrong{i}") for i in range(12)]
    check("ten failed attempts, then 429", ([s for s, _, _ in tries], "retry-after" in tries[-1][1]),
          ([401] * 10 + [429] * 2, True))
    # The passwords themselves never travel; the log must not know them either.
    return t.seen | {password, third}


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if len(argv) != 1:
        print("usage: geheimnisprobe.py <build>", file=sys.stderr)
        return 2
    missed = calibrate()
    if missed:
        print(f"NOT MEASURED: the derivation of this probe misses the vector '{missed}'")
        return 2

    lines, bad = 0, 0

    def check(what, got, want):
        nonlocal lines, bad
        lines, bad = lines + 1, bad + (got != want)
        print(f"same      | {what} | {got!r}" if got == want else f"DEVIATION | {what} | {got!r} instead of {want!r}")

    with tempfile.TemporaryDirectory(prefix="geheimnisprobe-") as place:
        try:
            run(os.path.abspath(argv[0]), place, check)
        except (OSError, ValueError, RuntimeError, ImportError, subprocess.SubprocessError) as error:
            print(f"NOT MEASURED: {type(error).__name__}: {error}")
            return 2
    print(f"{lines} lines, {bad} deviations")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())

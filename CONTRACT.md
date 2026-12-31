# The contract between Mär and the Mär sync service

**Version: 6**, with the additions `katalog-1`, `session-pq-1` and `sign-out-1`

The app and the service live in two repositories now. This file is what keeps
them meaning the same thing, and it exists in BOTH of them, byte for byte.

## What this file is, and what it is not

It is the wire: the paths, the headers, the kinds and the answers. It is not a
description of what the service does with them, and it is not a description of
what the app puts inside a document. **The service understands nothing about
the content**, on purpose: it carries bytes, holds versions, and refuses what
it cannot read as a document.

**Each side has a fence that reads this file and holds the local code against
it.** Neither fence can see the other repository, and it would be dishonest to
pretend otherwise. What the two fences buy is this: a change to the wire that
touches only one side goes red at the first run on that side, instead of going
quiet until a device stops syncing. Whoever changes the wire changes this file
in both repositories and bumps the version in both.

**An addition does not bump the version.** An addition only adds paths a
device of this version never calls; it changes no existing answer, header or
status. It stands in the lines `additions` (its name), `additions-paths`,
`additions-headers` and `additions-status`, never in the lines of the version
itself, and the service keeps speaking the version (`X-Maer-Contract` stays).
A device learns about an addition from its path: 404 means this service does
not carry it. Where a request names neither a token nor a session, 401 and 426
say the same (below, the fallback of `session-pq-1`); inside a session a 401 is
about the token and says nothing about an addition. A change to an existing
answer is a new version, as before.

<!-- maer-sync-contract
version: 6
paths: /v1/health /v1/token /v1/doc /v1/docs /v1/changes /v2/key /v1/session /v1/salt /v1/password
headers: Authorization X-Maer-Format If-Match X-Maer-Declared-Shrink ETag X-Maer-Session X-Maer-Contract X-Maer-Refusal Retry-After
kinds: stands claim stats playlists choices feedauth
status: 200 400 401 404 405 409 410 412 413 426 428 429 503
additions: katalog-1 session-pq-1 sign-out-1
additions-paths: /v1/katalog /v2/session /v1/sign-out /v1/own-token
additions-headers: If-None-Match
additions-status: 304
-->

## Always backwards compatible

A later build of either side never breaks an earlier one. Four rules hold for
the wire, for what the service stores and for every document that travels,
and they hold for the service and for every app alike:

1. **A newer side reads what an older one wrote.** Every stored or travelling
   form an earlier build wrote is read by every later build, with a witness
   that holds a probe of the old form.
2. **An older side passes over what it does not know.** An unknown field,
   kind or `art` is left untouched and passed on where the way passes it on;
   it is never an error for the whole answer or the whole document.
3. **No field changes its meaning.** A new meaning takes a new field; an
   existing field, header or status keeps its unit, its form and its sense. A
   status may carry a further reason of the same kind, and then this file
   names every reason.
4. **Something goes away only after an announced version.** First a version
   that no longer needs the old thing and still understands it; only a later
   one removes it from the service, and between the two every device must
   have been able to update.

Every delivery that touches a stored or travelling form states which of the
four it touches, with its witness.

**Three exceptions, each named.** In each, passing over would lose something:

- **`/v1/key` answers `404` in version 6** with no version in between (rule
  4). It stands as it was built (below): an app of version 5 stops before it
  sends a password.
- **A client at an older `X-Maer-Format` does not overwrite a document
  written at a newer one.** The write is refused with `409`: the older client
  would drop the fields it does not know.
- **A service rolled back to an older build does not open a store laid down
  by a newer one.** It refuses to start and says why, instead of reading a
  form it does not know.

## The paths

| path | what it is |
| --- | --- |
| `/v1/health` | is anything there. Answers 200 with `{"ok":true}`, so a check can tell this service from another one on the port. Needs no token and says nothing else |
| `/v1/token` | trades owner and a sign-in proof for a bearer token (below, version 6) |
| `/v1/doc/<kind>?scope=<scope>` | one document: `GET` reads, `PUT` writes |
| `/v1/docs/<kind>` | the listing of a kind: which scopes exist, at which version |
| `/v1/changes` | the socket that says a document moved |
| `/v2/key` | the service's static public key, so a device can pin it, and the contract version it speaks |
| `/v1/session` | without `X-Maer-Session`: trades a Noise handshake for an encrypted session. With it: carries one sealed request in that session |
| `/v1/salt?owner=<owner>` | the salt and the stretching an owner's password is derived with |
| `/v1/password` | sets a new password: the current credential proves who asks, the new one arrives only as a proof |
| `/v2/session` | addition `session-pq-1`: the same as `/v1/session`, with the hybrid handshake (X25519 plus ML-KEM-768, below). A session name from either handshake is carried on either path |
| `/v1/sign-out` | addition `sign-out-1`: ends the one token the request was made with (below) |
| `/v1/own-token` | addition `sign-out-1`: gives a device a token of its own when the one it holds was issued to another (below) |
| `/v1/katalog/<source>` | addition `katalog-1`: the catalog index of one source, read only: the full state in pages, or with `seit` the rows since a version (below) |

**`/v2/key` and `/v1/session` carry no token, and that is the pattern rather
than an omission.** The caller proves who it is INSIDE the session, which is
what lets a SIGN IN be protected: a sign in carries the account secret and
happens before there is any token to prove anything with. Version 3 is these
two paths and the header below; nothing about the five older ones changed.

**`/v2/key` is the trust on first use channel.** Over a plain connection
whoever sits in the middle can answer it with their own key. That is the
migration the operator chose: trust the first time, hold on afterwards, and
the holding is what turns a later swap into an EVENT instead of a silence.

## One secret (version 6)

**An owner has one secret, the password, and it never reaches the service in
any form a person could use.** Before version 6 the password travelled at
every sign in, inside the session but in the clear to the service's own
process, and a second code on the devices sealed the feed credentials. Version
6 derives both from the password ON THE DEVICE: one value signs in, the other
seals, and the service only ever sees the first.

**The derivation, byte for byte:**

    P      = the password, Unicode NFC, UTF-8, nothing trimmed
    S      = the owner's salt, 16 bytes, from /v1/salt
    M      = PBKDF2-HMAC-SHA256(P, S, rounds, 32 bytes)
    proof  = HKDF-SHA256(IKM = M, salt = none, info = "maer sign in v1", 32 bytes)
    feed   = HKDF-SHA256(IKM = M, salt = none, info = "maer feed auth v2", 32 bytes)

`rounds` is 600000 in version 6 and comes with the salt, so a later version
can raise it without a new wire. `proof` travels as standard base64 with
padding. **`feed` never leaves the device**; what the device seals with it is
the app's business, like every document format. The vectors in
`sign-in-v6.json` hold both sides to the same bytes; each side's fence reads
them.

**The service stores `proof` the way it stored the password before**, behind
its own stretching. A thief of the service's data can still guess passwords,
at the cost of both stretchings per guess; the running service learns nothing
it could open a sealed document with.

**The three sign-in paths speak only inside a session.** `/v1/salt`,
`/v1/token` and `/v1/password` answer a plain request with `426`, whatever
the plain ways switch says: they carry the only values that stand for a
person.

**`/v1/salt?owner=<owner>`** answers

    {"salt": "<base64, 16 bytes>", "kdf": "pbkdf2-hmac-sha256", "rounds": 600000, "form": "proof"}

for every owner name, known or not: for a name without an account the salt is
derived from the service's own secret and the name, the same on every
question, so the answer does not say who has an account. `"form": "secret"`
marks an account whose password the service already knows: one that has not
moved to version 6 yet, or one whose password the operator set (below). That
one answer does tell an account apart, for as long as it holds, and only
inside a session. **A device that reads `"form": "secret"` never signs in; it
changes the password** (`/v1/password` with `current.secret`), because a
password the service knows must never become `feed`.

**`/v1/token`** takes `{"owner", "proof", "device"}` and answers `{"token"}`,
or `401` for a wrong proof and an unknown owner alike; an account in form
`secret` answers a proof with `401` too. **A body with `secret` instead of
`proof` is refused with `401` for a moved account without being stretched,
compared or logged**. "Logged" means the password: the refusal itself is
logged like every refusal, without it. For an account whose password the
operator set it
answers `428`, and no token comes from that password; for an account that has
not moved it is the sign in of version 5, unchanged.

**`/v1/password`** takes

    {"owner": "<owner>", "device": "<device>",
     "current": {"proof": "<base64>"} or {"secret": "<a password the service knows>"},
     "new": {"proof": "<base64>", "salt": "<base64, 16 bytes>", "kdf": "pbkdf2-hmac-sha256", "rounds": 600000}}

and answers `{"token"}` for this device. `current` proves who asks: the proof
of the password in force, or, for an account in form `secret`, that password
itself (`secret`): the old password once per account, which is the move to
version 6, or the one the operator set. The device picks the new salt at
random. After it: the new proof is the only
one that signs in, **every other token of the owner is withdrawn**, the
earlier tokens of the asking device included (it holds only the one this
answer brings), and a
request with one of them answers `401` with `X-Maer-Refusal: password-changed`,
so the device can say why instead of asking as if nothing happened. A wrong
`current` is `401`, a `new` the service cannot read (salt not 16 bytes, rounds
below 600000, proof not 32 bytes) is `400`.

**Guessing has a limit.** Ten failed attempts on `/v1/token` and
`/v1/password` for one owner name from one address within fifteen minutes,
unknown names counted the same, and the next one is answered `429` with
`Retry-After: <seconds>`, before any stretching. The device says when to try
again; it does not retry by itself. One address also has a limit over all
names together, high enough for a household: sixty failed attempts in the same
time, and the same answer.

**What counts.** A failed attempt is a `401` on `/v1/token` or
`/v1/password`, whatever its reason. `400`, `413`, `428`, `429` and `503` are not
attempts. A token, or the `428` for a password the operator set, clears the
count for that owner and address. The fifteen minutes run from the first
failed attempt; after the tenth the pair is held until they end. The count
may live in memory only, so a restart clears it.

**The service cannot see a password, so it cannot judge one.** The rule for a
new password, at least twelve characters, lives in every client, before the
derivation; a client built from this file must hold it.

**The move of an existing account is a password CHANGE, never a keeping.**
Every password in use before version 6 has reached the service; none of them
may ever become `feed`. So the move signs in with the old password once more
(`current.secret`) and sets a new one in the same request. The device checks
that they differ; the service cannot.

**`/v1/key` answers `404` in version 6, on purpose.** An app of version 5
asks it before every sign in and every session, and a `404` there stops it
BEFORE it sends a password: it says the service is older than itself (the
wrong sentence, and the only one it has) and stops syncing. That is the price
of the rule above: an app that still sent `secret` would send the new
password to the service the first time someone typed it there. **Every device
of an account is updated before the operator switches.**

**`/v2/key` carries `X-Maer-Contract: 6`.** A device that finds a version
higher than its own says so before it asks for a password.

## The catalog (addition katalog-1 to version 6)

**A service may carry a catalog index of public sources**: the records of
free catalogs (titles, rights, covers), built by a fetch program of its own
and read by the service. It is not user data, and the service never writes it.
The audio file always comes from the source, never from the service.

**The paths.** `GET /v1/katalog/<source>` and `GET /v1/katalog/<source>?seit=<v>`,
both with `nach=<id>` and `anzahl=<n>`. They sit behind the same gate and the
same token as the document paths and answer the same when either is missing.
`<source>` is exactly one of `librivox`, `archive-buch`, `netlabel`,
`schellack`, `otr`, `gutenberg`, `musopen`, `radio`, `hoerspiel-feed`; anything
else is 404. Only `GET`; any other method is 405. **A service without a catalog
answers these paths with 404 and is otherwise unchanged**; a device reads that
as "this service carries no catalog" and builds its own.

**The answer** is JSON:

    {"katalog_format": 1, "quelle": "<source>", "version": <n>,
     "zeilen": [<row>, ...], "weiter": "<id>" | null}

A row carries `id`, `art` (`hoerbuch`, `hoerspiel`, `musik`, `sender`),
`titel`, `urheber`, `sprache`, `jahr`, `rechte` (`kennung`, `url`), `laden`
(true or false), `reihen` (a list), `auch` (a list), `tief` (an object or
`null`) and, when it has one, `beliebt_stufe` (below). Rows come in byte order
of `id`. `anzahl` lies between 1 and 5000 and
defaults to 5000; anything else is 400. `weiter` is the last `id` of the page,
and `null` on the last page; it is never missing. A `nach` that names an `id`
which does not exist (any more) is no error: the page continues after it in
the order.

**The full state** carries live rows only. **The delta** `?seit=<v>` carries
every row whose version is greater than `v`: a live row with all its fields and
`"geloescht": false`, and a deletion mark as exactly
`{"id": "<id>", "geloescht": true}`, nothing more. A `v` below the oldest
version the service still answers a delta for is 410 with
`{"reason": "<text>", "voll": "/v1/katalog/<source>"}`; a `v` above the version
is 400. A service that keeps every deletion mark never answers this 410; a
device has to be ready for it all the same.

**`beliebt_stufe`** is the tenth of its source a row stands in by the number
the source states for it (archive.org `downloads`, Radio Browser `votes`), from
`1`, the most popular tenth, to `10`; the same number has the same step. It is
missing, never `null` or `0`, when the source states no number (Musopen) or
when the row came first through a delta: only a full pass sees every row of a
source, so only a full pass sets it, and a delta keeps the step a row has. A
row changes, and takes a new version, only when its step does. A trend has no
step: it moves every day, and a device asks the source for it.

**`ETag: "<katalog_format>-<source>-<version>"`** stands on every page, the
delta's too; `If-None-Match` with that value is 304 without a body. The tag
holds for the address it came with: a device sends it back only with the same
source, `seit`, `nach` and `anzahl`, never with another page or another delta. A source
before its first run answers 200 with `version` 0, `zeilen` empty and `weiter`
`null`, and a delta `?seit=0` against it the same. A catalog the service cannot
read right now is 503 with `Retry-After`.

**What a device must do with it:**

- A `katalog_format` it does not know: take nothing over, build its own.
- A field or an `art` it does not know: pass over it and take the rest of the
  row.
- A row without `beliebt_stufe`: order it behind the rows that have one.
- `version` 0 means "no run yet", not "the source is empty": keep the last
  state or build its own.
- A `version` that changes between two pages of one walk: start the walk again,
  or fetch the delta from the first version.
- A row with `laden` false is never loaded into the library; `rechte.kennung`
  `unbekannt` is shown as "rights not stated".
- 503, any other 5xx, a timeout: the last state stays. Unknown never becomes
  empty.

## Inside a session (version 5)

**Every one of the five older ways can be spoken INSIDE a session, and then
nobody between the device and the service reads a byte of it: not the token,
not the path, not the document.** The device opens a handshake on
`/v1/session`, gets a name back in `X-Maer-Session`, and from then on sends
each request as ONE sealed message: `POST /v1/session` with `X-Maer-Session:
<name>` and the sealed frame as the body, `application/octet-stream`. The
service unseals it, runs it through the very same doors a plain request goes
through, and answers `200` with the sealed reply as the body. The statuses of
the inner request live INSIDE the reply, untouched; the outer status speaks
only about the session.

**The frame is the ordinary wire, whole.** Two bytes of length, big endian,
then a small JSON head, then the raw body:

    request head: {"method": "GET", "target": "/v1/doc/stands?scope=", "headers": {"Authorization": "Bearer <token>", ...}}
    reply head:   {"status": 200, "headers": {"ETag": "3", "X-Maer-Format": "1", ...}}

So the token rides in `Authorization` exactly as above, only sealed, and a
second client built from this file learns nothing twice. The body is bytes on
purpose: documents are the bulk, and base64 would make each a third larger.
`/v1/session`, `/v2/session` and `/v2/key` are not answered inside (a session does not nest,
and the key is what the session was made from); `/v1/health` is a question
about reach and stays outside.

**The sealing is the transport phase of `Noise_NK_25519_ChaChaPoly_SHA256`,
messages in order, one counter per direction.** A device therefore sends one
request at a time per session and waits for its reply; two in flight could
arrive in the other order and the second would not open. **The changes socket
wants a session of its own** for the same reason: a stream of announcements
interleaved with the replies of a request session would race its counter. On
that socket the upgrade request carries `X-Maer-Session` instead of
`Authorization`, the FIRST frame the device sends is a sealed request head
carrying its `Authorization`, and every announcement afterwards comes back as
sealed bytes of the same JSON text.

**Close codes, once a socket is open:** `4410` no such session, `4401` the
first frame carried no valid token, `4400` the first frame was not sealed.
`4401` also closes an open socket, sealed or plain, whose token was withdrawn,
at the next announcement, and at once when the token signed out (`sign-out-1`). `1011` means the service could not answer: nothing
was decided about the token, and the device connects again later. `4426` stands
for plain sockets that are off (below); that is known before a socket opens, so
it arrives as the `403` of the next sentence. **A socket that may not open is
refused before the upgrade, with `403` and without a reason**; what a device
does then stands under "The answers".

**The first sealed frame has ten seconds** from the moment the socket opens.
After that the service ends the socket without one of these codes, and nothing
was decided about the token.

**A session ends, and that is not an error.** It ends after an hour without a
message (a session with an open changes socket does not count as silent), after
a day in any case, after a minute if it never carried a request that proved who
was asking, and whenever the service restarts, because its keys live in memory
and nowhere else. The service says `410` on the session path, and the device's
answer is ONE new handshake and ONE retry of the request, never a sentence to a
person. A message that does not open under a live name is `400`, and the session
survives it.

**The plain ways stay on until the operator turns them off.** A device that
was not updated speaks in the clear, and it must keep syncing until it is.
`MAER_SYNC_PLAIN_WAYS=off` (default `on`) makes every plain request to the
five older ways answer `426` with a sentence, and refuses a plain socket with
`403` before it opens; the three paths above it never sit behind that switch.
**When to turn it off is a decision about the devices in use, not about the
code.**

A `kind` is a name, and the service checks its FORM, never a list of known
names. That is why a new kind needs no deployment: the feed credentials became
the sixth kind without the service learning a word about feeds.

## The hybrid session (addition session-pq-1 to version 6)

**What it protects against.** Somebody who records today's traffic and can run
a quantum computer later could recover the X25519 secrets of a `/v1/session`
handshake and open everything sealed in it. `/v2/session` adds ML-KEM-768
(FIPS 203) to the same handshake, so a recording stays closed as long as
EITHER X25519 OR ML-KEM holds. It is a protection against later decryption of
recorded traffic. It does not add post-quantum authentication: the service is
still recognised by its X25519 static key from `/v2/key`, exactly as before.

**The pattern is Noise NK with the KEM extension of the Noise HFS draft,
nothing invented:** `Noise_NKhfs_25519+MLKEM768_ChaChaPoly_SHA256`.

    <- s
    ...
    -> e, es, e1
    <- e, ee, ekem1

Prologue empty, as on `/v1`. Hash, cipher and the key derivation are those of
`/v1` unchanged; only two tokens are new:

- `e1` (device): generate a fresh ML-KEM-768 key pair, append
  `EncryptAndHash(e1.public)`. It comes after `es`, so the 1184 byte public key
  already travels encrypted.
- `ekem1` (service): `(ct, ss) = ML-KEM.Encaps(re1)`, append
  `EncryptAndHash(ct)`, then `MixKey(ss)`. The device does
  `ct = DecryptAndHash(...)`, `ss = ML-KEM.Decaps(e1.private, ct)`,
  `MixKey(ss)`. Because `ct` is authenticated before it is decapsulated, a
  changed ciphertext fails on its tag and never reaches ML-KEM.

**The bytes on the wire.**

| message | layout | length |
| --- | --- | --- |
| device to service, body of `POST /v2/session` | `e.public` (32) · `e1.public` sealed (1184 + 16) · payload sealed (n + 16) | 1248 + n |
| service to device, body of the `200` | `e.public` (32) · `ct` sealed (1088 + 16) · payload sealed (n + 16) | 1152 + n |

The payloads are what they are on `/v1`. Both messages stay far below the
65535 bytes of a Noise message. After `Split` the session is the session of
`/v1` in every respect: the same transport phase, the same frame, the same
lifetimes, `410` when it ended, `400` for a message that does not open.

**The paths.** `POST /v2/session` without `X-Maer-Session` answers the hybrid
handshake: `200`, the reply as `application/octet-stream`, the new name in
`X-Maer-Session`. A body that is not such a handshake is `400` with the same
sentence as on `/v1`, and nothing is kept. With `X-Maer-Session`, `/v2/session`
and `/v1/session` are the SAME door: a name from either handshake is carried on
either path, because names live in one table. `/v2/session` is not answered
inside a session, like `/v1/session`. `/v2/key` is unchanged; the hybrid
handshake needs no second static key, because the KEM key is ephemeral on the
device's side.

**The fallback.** A device uses `/v2/session` when it can do ML-KEM-768 and
the service carries the addition. It falls back to `/v1/session`, without a
sentence to a person:

1. when `/v2/session` answers the handshake, which is sent without
   `X-Maer-Session`, with `404`, `401` or `426`: the service does not carry the
   addition. One from before it treats this path like any other it does not
   know, and asks for a token or a session first,
2. when the device has no ML-KEM: Apple devices before iOS 26 and macOS 26,
   and any build without the library.

A fallback is logged once per service and start (rule 3), so a device that
should be hybrid and is not can be found. An active attacker can force the
fallback with such an answer; a passive recording, which is what this protects
against, cannot.

**How devices reach the service** is up to its operator. Where every way leads
through TLS, forcing the fallback needs an attacker who breaks the
authentication of that TLS. Where a device reaches the service over plain
`http`, anyone on the path can force it: the session is then the one of
`/v1/session`, still sealed, but a recording of it is not protected against a
later quantum computer.

Whether a device that once spoke `/v2` with a pinned key should refuse to fall
back is a decision for the operator, not written here.

**Backwards compatible, the four points.**

1. A newer side reads what an older one wrote: nothing stored changes. A
   session is not stored, and documents are sealed by the apps, not by the
   session.
2. Nothing new is rejected by the old: an old app never asks `/v2/session` and
   keeps using `/v1`; a new app meets an old service, gets `401`, `426` or
   `404`, and uses `/v1`.
3. No field is reinterpreted: `/v1/session` keeps its pattern and its bytes;
   the new pattern has its own path and its own protocol name.
4. `/v1/session` is removed only after an announced version, and not while an
   app supports a system without ML-KEM. With iOS 18 as the oldest target that
   is not in sight.

**The library.** The service takes ML-KEM from RustCrypto `ml-kem`. Its own
documentation says it has never been independently audited. The service
encapsulates with the 32 byte `m` of FIPS 203 drawn fresh for every reply; a
fixed `m` enters only through the vector tests.

**The vectors** are `vektoren/noise-nkhfs.json`: two handshakes with
transport messages, and two refusals. A device checks the bytes it writes and
the reply it reads; it never encapsulates and so needs no fixed randomness.
The ML-KEM seed is the 64 bytes `d || z` of FIPS 203. Every side holds both
lengths of the table with a witness at both vectors: vector 0 carries a
payload of 16 bytes (1264 bytes on the wire), vector 1 none (1248).

## Signing out (addition sign-out-1 to version 6)

**A device takes back its own token, and only that one.** `POST /v1/sign-out`
stands behind the same gate and the same token as the document paths. The token
in the `Authorization` header is the one that ends; the request names no device, no owner and no other token, and a service
passes over whatever stands in the body. There is no way here to sign another
device out: ending every other token is what `/v1/password` does.

- `200` with `{"ok":true}`: the token has ended. From then on it is answered
  `401` everywhere, without `X-Maer-Refusal`.
- `401`: this token does not hold: it was taken back before, was withdrawn, or
  was never one. A second call ends here and is no error.
- `404`: this service does not carry the addition.
- Any method but `POST` is `405`.

**Open sockets of this token are closed with `4401` at once**, sealed and
plain. Every other socket stays open, those of the same owner too. No document
is written or removed and no announcement goes out: the other devices of the
account notice nothing.

**What signing out does not do.** It ends one token on the service. It is no
help against a stolen copy: whoever holds a copy may have traded it for a token
of its own (below) before the device signed out, and the service cannot tell a
new phone from a thief. **Against a stolen token helps a change of password,
which withdraws every token of the owner, and nothing else.**

**A token of its own.** A backup may carry a token onto a second device. Both
then hold the same one, and signing one of them out would sign out the other.
`POST /v1/own-token`, with the token in the `Authorization` header as
everywhere, and

    {"device": "<device>"}

asks whether this token was issued to that device name.

- `200` with `{"own":true}`: it was. Nothing changes.
- `200` with `{"own":false,"token":"<token>"}`: it was issued to another name.
  The new token belongs to the same owner and to the name given. **The token
  asked with keeps holding**, because another device may still use it.
- `400`: the body names no device, or an empty one.
- `401`, `404` and `405` as on `/v1/sign-out`.

The path answers only inside a session, a plain request is `426`: its answer
carries a token. A device whose answer was lost asks again and gets another
token; the one nobody received ends with the next change of password.

**What a device does with it.** It asks once for each token it holds, at the
first start with a network, and names the lasting id it also signs in with. While
that id cannot be read it does not ask. It stores the new token before it uses
it, and opens its changes socket again with it. When the new token cannot be
stored, the old one stays in use. A token from its own sign in is its own
without asking, and a device whose tokens never travel need not ask.

**What a device does to sign out.** It removes the token first, and with that
the person is signed out. Only then the call to `/v1/sign-out` goes out beside
it, once, for five seconds at most, with the token held in memory only; when the
app ends before, the call is lost and the token holds on the service until the
password changes. The call goes the way the documents go, inside a session where
there is one. It does not go out

- when the token is not known to be the device's own,
- when the service key does not match the one held, or a change of it waits for
  an answer.

No answer to it reaches a person, and a `401` to a request still under way with
the removed token is not shown as a refused sign in.

## The headers

| header | direction | meaning |
| --- | --- | --- |
| `Authorization: Bearer <token>` | app to service | who is asking |
| `X-Maer-Format: <n>` | both ways | the format of the BODY, per kind |
| `If-Match: <etag>` | app to service | write only if the version still stands |
| `If-None-Match: <etag>` | app to service | addition `katalog-1`: on a catalog path, answer 304 if the catalog still has exactly this version |
| `X-Maer-Declared-Shrink: 1` | app to service | "I meant to make it smaller" |
| `ETag: <version>` | service to app | the version this document now has; on a catalog path, the tag of the page (above) |
| `X-Maer-Contract: <n>` | service to app | on `/v2/key`: the version of this file the service speaks |
| `X-Maer-Refusal: password-changed` | service to app | on a `401`: this token was withdrawn because the password changed |
| `Retry-After: <seconds>` | service to app | on a `429`: how long until the next attempt is taken; on a `503` that carries it: when to ask again |

**`ETag` is where `If-Match` gets its value, and version 1 of this file forgot
to say so.** The service sets it on every read and on every accepted write; the
app keeps it and sends it back as `If-Match` on the next write. The whole
version discipline rests on that one round trip, and the file described the
discipline while leaving out where the number comes from. A second client built
from this document alone, which is exactly the Android case, would not have
found it.

**The shrink header is the one that carries real weight.** Without it, a write
that leaves less than half of the stored bytes is refused, because the usual
cause of such a drop is a device that lost its state and is about to publish
that loss. With it, the caller says the shrink is the point (a claim released,
a credential removed).

## The answers

| status | when |
| --- | --- |
| 200 | read or write went through |
| 304 | addition `katalog-1`: on a catalog path, `If-None-Match` names the version the catalog still has |
| 400 | the request is not a request: bad scope, unreadable body |
| 401 | no token, or not this owner's |
| 404 | no such path, or no such document |
| 405 | the path exists and not for this method |
| 409 | the write left less than half of the stored bytes and did not declare it, or it came at an older `X-Maer-Format` than the document was written at |
| 410 | on `/v1/session` or `/v2/session` with a name: that session has ended; handshake again and retry once. On a catalog delta: `seit` is older than the service still answers; read the full state |
| 412 | `If-Match` named a version that has moved |
| 413 | the body is larger than the host accepts |
| 426 | the plain ways are off on this service; speak inside a session. On the three sign-in paths and on `/v1/own-token` always |
| 428 | on `/v1/token` with `secret`: the operator set this password; it only changes itself on `/v1/password` |
| 429 | on `/v1/token` and `/v1/password`: too many failed attempts for this owner from this address, or from this address over all names; wait for `Retry-After` |
| 503 | this service has no static key, so it cannot answer a handshake. On a catalog path: the catalog cannot be read right now; ask again after `Retry-After`. With `Retry-After` on any other path: the service is busy, nothing was decided about the request; send it again after that time |

**428 and 429 are the two of version 6, and both reach a person**: 428 as the
question for a new password, since nothing else happens with the password the
operator set, and 429 as the sentence that says when to try again.

**410 and 426 are the two of version 5, and neither reaches a person.** A 410
costs a device one handshake; a 426 tells a device that still speaks in the
clear where to go, and until every device has been updated the operator leaves
the plain ways on, so it is not answered at all.

**503 is the newest, and it was missing from this list while the service
already answered it.** That is worth saying rather than quietly adding,
because it is the shape of mistake this file exists against: the fence held
that every declared PATH exists in the service and the other way round, and
for statuses it held only one direction. A status the code answers and the
contract does not name stayed green. Version 4 is this line plus the fence
that would have caught it.

**And it is a status a person can act on**, which is why it must not arrive
as a bare number: it says the operator has not yet let the service make its
identity, and the answer carries that sentence.

**403 is not in the list above, because it can arrive from two different
places**, and telling them apart is the whole value of this paragraph:

- **On `/v1/changes`, a 403 means this socket may not open.** The service
  answers it before the upgrade, with an empty body, and the service itself
  writes a 403 nowhere but to refuse an upgrade. What it says depends on what
  the device asked with:
  - **With `Authorization`:** NOT AUTHORIZED, or the plain ways are off. The
    next ordinary request says which, with `401` or `426`.
  - **With `X-Maer-Session`:** that session has ended. Nothing was decided about
    the token, which travels only in the first sealed frame. The device makes
    ONE new handshake and tries once more, as after a 410; only a `401` or a
    `4401` puts its token in doubt.

  When the service cannot look a token up, it refuses with `500` instead (below).
- **On an ordinary request, a 403 comes from something IN FRONT of the
  service**, a proxy or a mesh refusing a device outside the tunnel, and the
  app reads it as "the service answered, but not from this network". The same
  refusal can meet `/v1/changes`; the next ordinary request then gets a 403
  too.

Reading the first case as the second would tell a person their network is wrong
when their token is.

**500 is not in the list either, because any path that needs the store can
answer it.** The service could not read or write what it keeps. The answer has
no body to read, and it says nothing about the token and nothing about the
data: it is never "no document" and never "not authorized". The device asks
again later, a write with the same `If-Match`.

**409 and 412 are not errors on the app side.** 412 means someone else wrote
first and the app merges and repeats; 409 means the app must say what it meant,
or, for an older `X-Maer-Format`, that the document was written by a newer
build and the app writes that kind again only once it reads the newer form.
A carrier that treats them as failures loses data by giving up.

## What the socket says

`/v1/changes` carries one message shape and nothing else, as JSON text:

    {"kind": "<kind>", "scope": "<scope>", "version": "<etag>"}

It is sent to every socket of the owner after an accepted write, and it names
only WHERE something moved, never what. The receiver fetches.

**A message it cannot read is not an error.** The socket is an accelerator: a
client that fails to parse one simply misses a nudge and falls back to its own
polling, so the takeover gets slower and nothing breaks. That is a comfortable
failure and therefore a dangerous one, because nothing looks wrong. **It is the
reason this shape is written down here instead of living in two
implementations that happen to agree today.**

## The kinds in use

`stands` · `claim` · `stats` · `playlists` · `choices` · `feedauth`

Their formats are each side's business and travel in `X-Maer-Format`; the
service never reads them, it only hands them back.

**In `choices` an entry may carry a value of a kind a reader does not know.** It
is passed on unchanged and never read as a removal, unless the device has a
younger statement of its own for the same key.

## What is deliberately NOT in here

The media stream. It does not go through the service at all, and no sentence in
this file covers it.

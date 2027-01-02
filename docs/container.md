# Running it in a container

The quick start with Docker as it was run, and what the image and the compose file decide. Back to the [README](../README.md).

## Quick start with Docker

**Run on 02.01.2027 on a Debian host (x86_64, Docker 29.10.2, Compose 5.8.1)**,
from a fresh clone of `github.com/maer-lzs/maer-sync` at the code of `v0.6.0`,
with its own project name and port beside a running service
(`COMPOSE_PROJECT_NAME=maer-sync-probe`, `MAER_SYNC_HOST_PORT=18199`). The
output under each command is the one that came back; where the published port
shows, it is that port. **Not run in that trial: the app (step 6)**, because
signing in needs a device with it. Caddy, as in step 4, was run on the same day
in front of the binary with a self-signed certificate: sign-in, documents of
2.5 MB and the socket went through.

You need a Linux host with Docker (with Compose) and git, and a name that
points at it, here `sync.example.com`. Six steps from nothing to a signed-in
device:

**1. Fetch it and start it.** The first start builds the image and needs the
network; the build took 84 seconds on the measured host, which had
the base image already, and takes longer on a slower one.

    git clone https://github.com/maer-lzs/maer-sync.git
    cd maer-sync
    git checkout v0.6.0
    docker compose up -d --build
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**2. Note the key, and keep a copy of it.** The first start makes the key of
this service and says so in the log. Every device pins it on first contact;
losing the key means every device has to trust the service again, and an app
may lose what only that device held, its listening history for example.

    docker compose logs --no-log-prefix maer-sync | grep 'answers as'

    this service now answers as TPNW-8BC8-Z8ZH-PRZ6-VEX9-XWZ0

    docker compose cp maer-sync:/var/lib/maer-sync/identity.key ~/maer-sync-identity.key

The key file is 45 bytes. The copy lies outside the clone,
so no `git add` picks it up. Put it somewhere safe, away from this host, and
delete it here. (The fingerprint above belonged to the throwaway service of the
trial, which is gone.)

**3. Create an account.** The password comes in on stdin, never on the
command line. It is only good for the first sign-in: the first device sets a new
one in the same step.

    printf '%s' "$SECRET" | docker compose exec -T maer-sync /maer-sync account someone

    account someone laid down

    docker compose exec maer-sync /maer-sync devices someone

    account someone: form=secret set-by-operator=no moved-at=not yet
    no device has signed in since version 6

An account that is already there is refused, and the command exits 1:

    refused: an account named 'someone' is already here

**4. Put a proxy with TLS in front.** It has to pass the WebSocket upgrade
through, and it has to send `X-Real-IP`. With Caddy, which fetches the
certificate and passes the upgrade by itself:

    sync.example.com {
        reverse_proxy 127.0.0.1:8099 {
            header_up X-Real-IP {remote_host}
        }
    }

With nginx, inside the `server` block that already holds the certificate for
the name:

    location /v1/changes {
        proxy_pass http://127.0.0.1:8099;
        proxy_http_version 1.1;
        proxy_set_header Upgrade    $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header X-Real-IP $remote_addr;
        proxy_read_timeout 3600s;
    }
    location / {
        client_max_body_size 64m;
        proxy_pass http://127.0.0.1:8099;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
    }

**The nginx example was run with nginx 1.29.8 in front of the service, with
another port and a self-signed certificate:** sign-in, a document of 60 MB and
a changes socket idle for 125 seconds went through.

**`client_max_body_size` belongs there.** Without it nginx takes 1 MiB and
answers a larger document itself with `413`: that kind of document no longer syncs, and the
log of the service shows nothing. `64m` is the limit of the service; if you
raise `MAER_SYNC_MAX_BODY_BYTES`, raise both. Caddy sets no limit of its own.

**5. Prove the key and the socket through the proxy.** `/v2/key` answers with
the contract version in a header. Without a token the service answers the
upgrade with `403`: the upgrade got through. A `401` (`426` with the plain ways
off) means the proxy dropped it, and the push will be missing while everything
else looks fine. In the trial both went to the published port, without a proxy:

    curl -s -D - -o /dev/null https://sync.example.com/v2/key | grep -i -E '^HTTP|x-maer'

    HTTP/1.1 200 OK
    x-maer-contract: 6

    curl -s -o /dev/null -w '%{http_code}\n' -N \
      -H 'Connection: Upgrade' -H 'Upgrade: websocket' \
      -H 'Sec-WebSocket-Version: 13' \
      -H "Sec-WebSocket-Key: $(head -c16 /dev/urandom | base64)" \
      https://sync.example.com/v1/changes

    403

**6. Point the app at it.** In Mär: Settings, the Mär Sync Service section.
The address with its scheme (`https://sync.example.com`), the owner
(`someone`) and the password from step 3. The app asks for a new password at
once, at least twelve characters.

**A backup of a store with nothing in it does not pass.** Right after step
3 no device has written anything, and the trial's backup said so and exited
1, as it should (see [step 9 of the setup](setup.md#9-back-it-up-and-let-the-backup-prove-itself)):

    docker compose exec maer-sync /maer-sync backup /var/lib/maer-sync/probe-backup.sqlite

    not_measured: not measured, the backup held no documents

### Updating the container, and the way back

Run on 23.12.2026 with a project name of its own: from `v0.4.1` to a build
that raises the store schema, and back. The new image was built beforehand,
so the line with `git` and the `--build` were not part of that run.
**`v0.5.0` and `v0.6.0` use the same store.** To go back from one to the other
you only need the older image, and nothing has to be restored. Tested on
02.01.2027 with two signed-in devices, there, back and there again: both stayed
signed in, and nothing was lost.
**If you set values such as `MAER_SYNC_HOST_PORT` or `MAER_SYNC_KATALOG` in front
of a command, first write them into a file named `.env` beside `compose.yaml`.**
Otherwise the commands below start the service without them.
**Keep the image now in use, under a name of its own, and back up the
store with it, before you build the next one.**

    docker image tag maer-sync:local maer-sync:previous
    docker compose stop maer-sync
    docker compose run --rm maer-sync backup /var/lib/maer-sync/before-update.sqlite

    fits: 2 documents, 47 bytes, came back unchanged

    mkdir -p -m 700 ~/maer-sync-backup
    docker compose cp maer-sync:/var/lib/maer-sync/before-update.sqlite ~/maer-sync-backup/before-update.sqlite

The backup holds the database only; the copy of `identity.key` from step 2 of
the quick start is the other half. Go on when the backup says `fits`. (A store without documents says `not_measured`;
the copy with its accounts is still made, as long as none lies there yet.)
Then the new version:

    git fetch origin && git checkout <the new tag>
    docker compose up -d --build
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**With the [catalog index](#the-catalog-index-in-the-container) the fetch program
is an image of its own**, and the line above leaves the old one running. Build
and start both:

    docker compose --profile katalog up -d --build

The devices wait while the service is stopped and catch up afterwards.

**The way back, first the image alone.** It keeps everything written since,
and it is enough as long as the new version left the store schema as it was:

    docker image tag maer-sync:previous maer-sync:local
    docker compose up -d --no-build --force-recreate maer-sync
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

If the service does not come up and `docker compose logs maer-sync` says `the
store is at schema 4 and this service only knows 3` (the numbers may differ),
the backup has to go back too. **What was written after the backup is then
missing from the service**, so the whole volume goes aside first, into a folder
that carries the time. Paste it as one block: it ends at the first line that
fails, and a second way back never touches what the first one put aside (run
twice in a row on 24.12.2026, from `v0.4.1` to a newer build and back).

    ( set -e
      test -s ~/maer-sync-backup/before-update.sqlite
      aside=~/maer-sync-backup/after-update-$(date +%Y%m%d-%H%M%S)
      mkdir -m 700 "$aside"
      docker compose stop maer-sync
      docker compose cp maer-sync:/var/lib/maer-sync "$aside"
      : > ~/maer-sync-backup/empty
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-wal
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-shm
      docker compose cp -a ~/maer-sync-backup/before-update.sqlite maer-sync:/var/lib/maer-sync/store.sqlite
      docker compose up -d --no-build maer-sync )
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**The two empty files are not decoration.** `store.sqlite-wal` holds the
latest writes of the newer build, and SQLite would play them into the restored
store: measured without the empty files, the older build refuses as before. The image has no
shell to delete a file with, and an empty `-wal` says the same as none. **`-a`
gives the files to the user of the service**; without it the service cannot
write its store. The folder `after-update-…` also holds the private key of the
service: keep it private, and delete it when you no longer need it.

**The passwords and sign-ins of the backup are back as well.** When a password was
changed or a device signed out after it, run
`docker compose exec maer-sync /maer-sync reset <owner>` once per account; the
reason is given in [Operating a running host](operation.md#updating-a-running-host-and-the-way-back).

**When the store did not come from `backup`** but from a copy of the volume, or
the backup was made by a build that does not know `after-restore`, the command
has to run once, with a build that knows it (the reason is given in
[Operating a running host](operation.md#updating-a-running-host-and-the-way-back)).
The previous image may be too old for it: then it says `no such command:
after-restore`, changes nothing, and serves without. Go on as above and run the
command **after the next update**, once the new image is built:

    docker compose stop maer-sync
    docker compose run --rm maer-sync after-restore

    from here on every document gets versions no device has seen; nothing else was changed
    the passwords and sign-ins of the copy count again, also those ended since it was made; to end them: maer-sync reset <owner>
    accounts: someone

    docker compose up -d --no-build maer-sync

Do not run it with the newer image while the previous one is to serve: opening
the store may raise its schema, and the previous image then refuses it.

**An older tag may no longer build, so do not count on rebuilding it.**
Measured in the trial of 28.11.2026: `v0.3.0` pins the build package to its revision
(`musl-dev=1.2.5-r11`), Alpine now carries only `r12`, and the build stops
with `breaks: world[musl-dev=1.2.5-r11]`. From `v0.4.0` on the pin holds the
version and not the revision (see *What the two files decide* below). What to
rehearse before an update is described in [Updating a running host](operation.md#updating-a-running-host-and-the-way-back).

### Once, after the update: text deleted earlier

A store from `v0.4.1` or older may still hold text that was deleted (see
[Operating a running host](operation.md#once-after-the-update-text-deleted-earlier)).
The image has no `sqlite3`; a backup put in the place of the store clears it.
Run on 23.12.2026, after the update:

    ( set -e
      mkdir -p -m 700 ~/maer-sync-backup
      docker compose stop maer-sync
      docker compose run --rm maer-sync backup /var/lib/maer-sync/compact.sqlite
      docker compose cp maer-sync:/var/lib/maer-sync/compact.sqlite ~/maer-sync-backup/compact.sqlite
      : > ~/maer-sync-backup/empty
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-wal
      docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/store.sqlite-shm
      docker compose cp -a ~/maer-sync-backup/compact.sqlite maer-sync:/var/lib/maer-sync/store.sqlite
      docker compose up -d --no-build maer-sync )

    fits: 10 documents, 470 bytes, came back unchanged

The block ends before it touches the store when the backup does not say `fits`;
the service is then stopped, and `docker compose up -d --no-build maer-sync`
starts it again.

**`before-update.sqlite` and `compact.sqlite` stay in the volume.** They do no
harm there, and the next backup of the same name replaces them. But each keeps
what counted when it was made: text deleted since then still stands in it,
longest in `before-update.sqlite`. Once the copy lies in `~/maer-sync-backup`,
empty the one in the volume; the service may keep running:

    : > ~/maer-sync-backup/empty
    docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/before-update.sqlite
    docker compose cp -a ~/maer-sync-backup/empty maer-sync:/var/lib/maer-sync/compact.sqlite

A file of 0 bytes remains, because the image has no shell to delete it with.
Take only the names of backups here, never `store.sqlite`. The copies in
`~/maer-sync-backup` hold the same text: delete them when you no longer need
the way back. Run on 23.12.2026 with `before-update.sqlite`.

### The catalog index in the container

Run in the trial on 28.11.2026 at `v0.4.0`; it took 72 seconds to build
the fetch program and start both, then with the value in front of the command
instead of in `.env`:

    echo MAER_SYNC_KATALOG=/var/lib/maer-sync-katalog/katalog.db >> .env
    docker compose --profile katalog up -d --build
    docker compose logs --no-log-prefix maer-sync-abruf

    abruf: started, catalog /var/lib/maer-sync-katalog/katalog.db
    lauf quelle=archive-buch art=voll gelesen=0 version=0->0 dauer_ms=604 ausgang=abgewiesen grund=Echo { ... }

The line is cut short here. archive.org returns the query in a different
spelling, and `v0.4.0` refuses four sources because of that; `v0.4.1` and newer accept
it. What the catalog does, and how to switch it off again: [the catalog
index](catalog.md).

**Cleaning up after a trial, with the name of the trial in the command.**
Without `-p` Compose takes the project of this folder, `maer-sync`, and `-v`
then deletes the store and the key of your real service:

    docker compose -p maer-sync-probe --profile katalog down -v

This removes the containers, both volumes and the network of the trial. The
images `maer-sync:local` and `maer-sync-abruf:local` stay; every project on
the host shares these names, so remove them with `docker image rm` only when
no service here runs on them. Counted after the trial: no container, volume or
network of the trial left.

## More on the container

The steps are in the [quick start](#quick-start-with-docker) above. This section says what the
image and the compose file decide, and why.

**The measurements in this section come from a Debian host, on 24.09.2026**,
with a store of 78 documents.

The image has two stages. The first builds the binary in the same pinned
environment as `werkzeug/bau.sh`; the second is empty (`FROM scratch`) and
receives the binary, the data directory, an empty `/tmp` and the two license
texts. No shell, no C library, no package manager, and so nothing underneath
the binary to update. Measured on 02.01.2027 with `v0.6.0`: the
exported file tree is 5433856 bytes, of which the binary is 5383456 and the two
license texts 37718; Docker lists the stored image at 7927617 bytes.

A container answers several of the [setup steps](setup.md) at once: step 1 is
settled anyway, and `restart: unless-stopped` **replaces step 8 entirely**: no unit
file, no system user, and no permissions to fix by hand on the store. **It
does not replace step 7.** The proxy in front still terminates TLS and still
has to pass the WebSocket upgrade through, and that is still the part that
fails quietly.

    docker compose build
    docker compose up -d
    docker compose exec maer-sync /maer-sync health

    healthy: 127.0.0.1:8099

**If `8099` is taken on your host, set the port instead of editing the file:**

    echo MAER_SYNC_HOST_PORT=18099 >> .env
    docker compose up -d

Only the published port moves; inside the container the service stays on
`8099`, and so does everything the proxy in step 7 is configured against.

**A new volume makes its key on the first start. A restored store does not.**
Measured with a copied store and no key file beside it: the service refuses to
start and the container restarts in a loop (`restarting`, exit code 3, seven restarts in the first
twelve seconds, the health check `unhealthy`), and every attempt logs the same
sentence with the way out. Put the key file of the old host into the volume,
and nothing changes for any device (`-a` gives the file to the user of the
service, who could not read it otherwise):

    docker compose stop maer-sync
    docker compose cp -a ~/maer-sync-identity.key maer-sync:/var/lib/maer-sync/identity.key
    docker compose up -d

Only when the old key file is gone for good, make a new identity. Every device
then refuses the service until somebody accepts the new key there, and an app
may lose what only that device held, its listening history for example:

    docker compose run --rm maer-sync key --new
    docker compose up -d

### What the two files decide, and why

**Nothing underneath the binary.** The last stage is empty, and the build stage
is pinned by digest and never shipped.

**What is pinned, and what is not.** The build stage's base image, with its
Rust toolchain, is pinned by digest. The one package named beside it,
`musl-dev`, is held to its version, `1.2.6`, and not to a revision: Alpine
keeps only the newest revision of a version, so a pin on one revision breaks
the build as soon as the next one appears. A revision is a fix of the same
version, so two hosts on two days may build with two revisions, never with two
versions. If `1.2.6` leaves the index, the build stops instead of taking
another version. `tests/abbild.rs` holds both Dockerfiles to the same version.

**The store is a named volume, never a path inside the image.** This is the
line that costs data if it is wrong: a store inside the image is gone with the
next build, and nothing about that is visible while reading the file. Measured:
the backup inside the container said `fits: 78 documents, 3508517 bytes, came
back unchanged` after the first start, again after `docker compose restart`,
and again after a full `down` and `up`, and `/v2/key` answered with the same
fingerprint each time. The store came from a build of version 5 (schema 2); a
build of version 6 raises such a store to schema 3 when it opens it.

**The user has a fixed numeric id, 10001.** The volume belongs to a uid, and
that uid has to survive rebuilds of the image, or the service comes back up
standing in front of its own store without permission to enter it. `docker top` shows both processes, the init and the service, running as
10001.

**Inside, the service listens on all addresses (`MAER_SYNC_BIND=0.0.0.0:8099`),
and outside only on `127.0.0.1`.** Inside a container the published port
reaches the service only if it listens beyond loopback; what is reachable from
outside the host is decided by the port line and by the proxy from step 7,
which is also what holds the certificate.

**Behind the published port the peer is the gateway of the container's
network, not `127.0.0.1`,** so the proxy on the host is not "its own host" to
the service. Measured on 24.09.2026: without the gateway in
`MAER_SYNC_TRUSTED_PROXIES`, ten failed sign-ins from one address locked a
second address out too, because both were counted under the gateway. The
compose file therefore puts its network on a fixed subnet (`10.89.12.0/29`,
outside the ranges Docker hands out by itself) and trusts its gateway
(`10.89.12.1`); measured with it, the two addresses counted apart. If that
subnet collides with a network on your host, set `MAER_SYNC_SUBNET` and
`MAER_SYNC_GATEWAY` together.

**The health check asks the binary itself.** The image carries no curl and no
shell, so `/maer-sync health` asks `/v1/health` and exits 0 or 1. Measured:
with the service stopped, `docker compose run --rm maer-sync health` said `not
healthy: nothing answers on 127.0.0.1:8099: Connection refused (os error 111)`
and exited 1; started again, it said `healthy` and exited 0.

**An init stands in front of the service (`init: true`).** Without one the service is PID 1, and PID 1 has no
default action for a signal: `SIGTERM` does nothing, and every `stop` and
every `restart` waited out Docker's ten seconds and ended in `SIGKILL`, exit
code 137. Measured with it: `stop` took 409 ms and `restart` 502 ms, exit code
143. The init is the one Docker ships (`docker-init`), not a package in the
image. **If you run the image without Compose, pass `--init`.**

**`mem_limit: 384m` is high on purpose.** Measured with the store of 78
documents: about 8 MB in use, a peak of 16.9 MB including a backup. The limit
stays high because a single write may be as large as `MAER_SYNC_MAX_BODY_BYTES`
(64 MiB) and is held in memory before it is judged. The service holds at most
64 MiB of bodies from callers it does not know yet and as much again from
signed-in devices, and answers `503` with `Retry-After` beyond that; the suite
measures the fullest case against this line. An answer that is not read yet
takes its room there too: one counts for at most half of it, all together leave
an eighth free for writes, and a device that reads less than 32 KiB in 30
seconds loses its connection. **If you raise `MAER_SYNC_MAX_BODY_BYTES`, raise
the limit by five times the difference** (`mem_limit` in `compose.yaml`), and
`client_max_body_size` in nginx with it.

### The suite and the image

The image carries no suite and nothing to run one with. The suite runs in the
build container ([step 3 of the setup](setup.md#3-run-the-tests-before-you-carry-it-anywhere)), against the same sources and the same pins, and
`tests/abbild.rs` holds the pins in both Dockerfiles and in `bau.sh` equal, so
the image cannot quietly build with a different toolchain than the one the
suite ran on. **And the binary in the image is the binary `bau.sh` builds**, byte for byte:
the build stage uses the same paths (`CARGO_HOME`, `CARGO_TARGET_DIR`), and
on 24.09.2026 both came out as the same file with the same `sha256`. A host that installs by copy and a host that runs the container run
the same product.

### Why the port is a variable and not an override file

A `compose.override.yaml` does not move the port: **Compose merges list
entries, it does not replace them.** The override adds a *second* port, the
container tries to bind both, and it fails on the one that is taken, the very
port you are avoiding. Measured both ways: with the override, `compose config`
publishes two ports; with the variable, one. `ports: !override` would replace
(Compose 2.24 and newer), but it still needs a second file for something that
one place in the existing file settles.

---

Other pages: [Setting it up by hand](setup.md) · [Running it in a container](container.md) · [The catalog index (optional)](catalog.md) · [Operating a running host](operation.md) · [Accounts and signing in](accounts.md) · [How it is built](design.md) · [Tests and measurements](testing.md)

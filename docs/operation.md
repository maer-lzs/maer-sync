# Operating a running host

Updates and the way back, which build is running, the identity of the service and the session. Back to the [README](../README.md).

## Updating a running host, and the way back

This is the one procedure where a mistake touches real data.

**Before you stop anything.** Build the product ([steps 2 and 3 of the setup](setup.md#2-fetch-it-and-build-the-product)), copy it to the
host, and rehearse against a **copy** of the live store, never against the live
one. The backup from [step 9](setup.md#9-back-it-up-and-let-the-backup-prove-itself) is that copy.
Then run the new build against the copy on a free port and read the documents
back. If the new build raises the store schema, it does so on that copy, and
the run is what shows it rather than the reading.

Rehearse one more thing that no checklist mentions: **whether existing tokens
still work.** Present a token the running service issued to the new build on
the copy. If it answers 200, no device needs to sign in again.

**The switch itself.**

1. Stop the service and **measure** that the port is free, do not assume it.
2. Back up the store while it is stopped (up to `v0.4.1` with the binary that
   was serving, see step 9 of the setup) and check that the backup says `fits`. It holds the database only: make sure
   a copy of `identity.key` lies somewhere else too.
3. Put the new binary in place and keep the previous one aside, under its own
   name.
4. Keep the key file where it is. A new binary is not a new identity.
5. `systemctl daemon-reload` if the unit changed, start, and check
   `is-active`.
6. Prove it with `health` **and** `/v2/key`, locally and through the proxy.
7. Count the documents with a backup and compare against step 2.

**The way back, first the binary alone.** Stop the service, put the previous
binary back, start it, and prove it with `health`. This keeps everything written
since. It is enough as long as the new version left the store schema as it was.
`v0.5.0` and `v0.6.0` use the same store, so nothing has to be restored between
these two.

    sudo systemctl stop maer-sync.service
    sudo install -o <serviceuser> -g <serviceuser> -m 755 \
      "<the previous binary>" /srv/maer-sync/maer-sync
    sudo systemctl start maer-sync.service
    sleep 2
    MAER_SYNC_BIND=127.0.0.1:8099 /srv/maer-sync/maer-sync health

    healthy: 127.0.0.1:8099

**The backup from step 2 has to go back too only if the previous binary refuses
the store because of its schema.** Everything written after that backup is then
missing from the service. The commands below are for that case.

**The store is up to three files; always move them aside together.**
`sync.sqlite-wal` holds the latest writes, `sync.sqlite-shm` belongs to it,
and after a stop both usually still lie there. A backup laid beside the old
`-wal` does not stay as it was: SQLite plays the old file into it, and the service is
back at the newer schema and refuses. Move the three, do not delete them:
what was written after the backup lies there and nowhere else. After `backup`,
`key` or `devices` on a stopped service the two can lie there as well, the
`-wal` empty when nothing was left in it; the next start of the service takes
them over. So whoever copies the store by hand always takes all three.

    sudo sh -e -c '
      test -s "/backups/<the backup from step 2>"
      systemctl stop maer-sync.service
      cd /srv/maer-sync/data
      aside=after-update-$(date +%Y%m%d-%H%M%S)
      mkdir -m 700 "$aside"
      for f in sync.sqlite sync.sqlite-wal sync.sqlite-shm; do
        [ ! -e "$f" ] || mv "$f" "$aside"/
      done
      install -o <serviceuser> -g <serviceuser> -m 600 \
        "/backups/<the backup from step 2>" sync.sqlite'

It ends at the first line that fails, and the folder carries the time: a second
way back never touches what the first one put aside. Then put the previous
binary back and start. `identity.key` stays where it is.
Run on 23.12.2026 in a throwaway folder without `sudo` and systemd, with a
build that had raised the schema: the older build refused with the `-wal` left
in place and served every document of the backup after these lines. The
container has [its own commands](container.md#updating-the-container-and-the-way-back)
for the same way.

**Putting the backup back also brings back its passwords and sign-ins.** A
password that was replaced after the backup signs in again, the new one does
not, and every token that was withdrawn since opens the documents again: also
the one on a stolen phone, if that was the reason for the change. So when a
password was changed or a device was signed out after the backup, reset the
account once, and when in doubt every account:

    sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      /srv/maer-sync/maer-sync reset <owner>

It ends every token and every password of the account and shows a one-time
password. Sign in with that one on one device and choose a new password; every
other device then signs in with the new one. The documents stay as they are.

**No version is given twice after a return.** A device names the version it read
last when it writes, and after the backup the store may have given versions the
backup knows nothing of. So a backup says that it is one, and the first write
after its return raises the versions of the whole store above all of them.
There is nothing to do. **In three cases you have to run a command yourself,** once, with the service
stopped, after the store lies in its place, and with a build that knows the
command:

    sudo -u <serviceuser> env \
      MAER_SYNC_DB=/srv/maer-sync/data/sync.sqlite \
      /srv/maer-sync/maer-sync after-restore

- a store that came back from a copy of the disk, a snapshot or a folder put
  aside, and not from `backup`,
- a backup made by a build that does not know this command (it says `no such
  command`),
- both of these also after an update to a build that knows it, when the older
  build served the returned store first.

**An older build says `no such command: after-restore` and changes nothing.** Let
it serve without the command, and run it after the next update, before the new build
starts. Do not borrow the newer build for this step while the older one is to
serve: opening the store may raise its schema, and the older one then refuses it.
Until the command has run, a device that has not asked since the return may name
a version that was given a second time.

An older build does not read the mark of a backup and continues counting from
the number it finds. The mark stays, and the first write of a newer build raises the
versions. When in doubt, run the command: a second time costs nothing but
numbers, and there are enough of them for at least 4096 returns. Were they ever
used up, the
service would refuse to write (`there is no version left to give in this
store`) and never begin anew.

**Moving to version 6 has two conditions that no rehearsal on the host
shows.** Version 6 raises the store schema to 3, so an older build refuses the
store afterwards, and the way back is the backup. And `/v1/key` answers `404`
in version 6, which an app of version 5 reads as "the service is older than
me" and stops syncing, before it sends a password. **Every device of every
account has to speak version 6 before the service does.** After the switch,
`maer-sync devices <owner>` says, per device, how it last signed in.

**The limit of that way back, said out loud:** it works as long as the clients still speak what the previous build answers. Once a client relies on
something only the newer contract has, the previous build cannot answer it,
and the update becomes a one-way street. That is the reason for the usual
order: service first, clients second. The move to version 6 above is the
exception: there the devices go first.

### Once, after the update: text deleted earlier

This version overwrites what it deletes: a dropped version of a document is
gone from the files of the store after the next checkpoint. An older version
only marked the space as free, so text deleted before the update may still
stand in the file. One rewrite of the store clears it. Make a backup first,
stop the service, and have free space of twice the size of the store:

    sudo systemctl stop maer-sync.service
    sudo -u <serviceuser> sqlite3 /srv/maer-sync/data/sync.sqlite 'VACUUM;'
    sudo systemctl start maer-sync.service

This needs the `sqlite3` program on the host. The image of the container has
none and needs none: there [a backup put in the place of the
store](container.md#once-after-the-update-text-deleted-earlier) does the same,
because a backup is written anew and holds only what still counts. Measured on
23.12.2026 with a store of `v0.4.1` that held two dropped versions: both ways
left none of their text (the `VACUUM` was run through the SQLite of Python).

**What lies elsewhere stays there:** in backups made while the text still
counted, in the backups `account-remove` and `forget-versions` make, and in a
folder put aside for a way back. Delete those by hand when you no longer need them.

**A command that was killed can leave a file that is no backup,** with
`.im-entstehen-` in its name. Delete it; it may hold documents, and so may a
folder `maer-probe-…` in the directory for temporary files. An empty
`….before-remove-….sqlite` comes from an older build; delete it too.

## How long an older version of a document stays

The store keeps the ten newest versions of each document, however old they
are. There is no limit in days: the eleventh write drops the first one, and a
document nobody writes keeps what it has. So a document that held a password
you have changed since may still lie there in an older version, in the form
the device sent it: Mär seals the sign-ins of feeds before it sends them. What
makes the old password worthless is changing it at the server it belongs to.

**`forget-versions` leaves only the newest version of each document.** Without
`--yes` it changes nothing and says how many would go:

    maer-sync forget-versions <owner>                        # counts, for the whole account
    maer-sync forget-versions <owner> --yes                  # and now they go
    maer-sync forget-versions <owner> <kind> <scope> --yes   # only those of one document

The count names kind and scope; a `-` there is the empty scope, which you write
as `''` in a shell. In the container the command goes after `docker compose run --rm
maer-sync`. The service may run meanwhile, and the devices see no difference:
they only ever get the newest version, and it keeps its number.

**The backup it makes first still holds the old versions.** The command drops
them only when that backup lies beside the store and came back from a trial
restore, and prints its name. Until you delete it, and every earlier backup from
the time of the text, the text is not gone. What a device writes after the
backup was made stays; the command says how many older versions that leaves, and
a second run drops them. Cut off halfway, it has dropped all of them or none.
When it fails after the backup was made, the answer names that file, and it stays.

## Knowing which build is running

The binary does not carry its version: `Cargo.toml` says `0.0.0`, and the
service prints none at startup. These commands tell it indirectly:

    systemctl show maer-sync.service -p ExecStart --value
    sha256sum /srv/maer-sync/maer-sync

and, for the question that actually matters in practice, whether the running
build carries the request log:

    grep -c 'access from=' /srv/maer-sync/maer-sync

A build from `v0.2.0` or later contains that string, an older one does not.
This is a workaround, not a feature, and it is listed here because the
alternative, extending `/v1/health`, is forbidden by the contract: that route
answers 200 with `{"ok":true}` and says nothing else.

## Operation

**Put a proxy with a certificate in front (TLS, so that the address begins
with `https`).** The service itself binds to `127.0.0.1`; the proxy has to
carry the WebSocket upgrade on `/v1/changes`.

**Over plain http not everything is exposed, and not everything is protected.**
A device that speaks inside a session sends its token and its documents
sealed. A device that knows no session sends its token and its documents in
the clear, and everything between it and the service can read them;
`MAER_SYNC_PLAIN_WAYS=off` turns such requests away, after they have gone
over the line. Signing in never works that way: it needs a session. On first
contact somebody in between can answer with a key of their own, see `/v2/key`
below. TLS covers all of it.

    MAER_SYNC_DB=maer-sync.sqlite       # the store
    MAER_SYNC_KEY=<beside the store>    # the static key file, default identity.key
    MAER_SYNC_BIND=127.0.0.1:8081       # one address, host and port together
    MAER_SYNC_MAX_BODY_BYTES=67108864   # host protection, 413 above it
    MAER_SYNC_PLAIN_WAYS=on             # off: documents, changes and the catalog answer only inside a session
    MAER_SYNC_TRUSTED_PROXIES=127.0.0.1,::1   # whose X-Real-IP is believed
    MAER_SYNC_KATALOG=                  # empty: no catalog; a path: read this catalog file

**In the container** three of them are yours to set: `MAER_SYNC_PLAIN_WAYS`,
`MAER_SYNC_MAX_BODY_BYTES` and `MAER_SYNC_KATALOG`; `compose.yaml` fixes the
others. Write them into a file `.env` beside `compose.yaml` and run
`docker compose up -d`. A value that stands only in the shell is gone with the
next `up` from another shell.

**If the service cannot read a value, it says so at the start.** For
`MAER_SYNC_PLAIN_WAYS` and `MAER_SYNC_MAX_BODY_BYTES` the default then holds,
and a line names the variable; a limit of `0` counts as unreadable, an empty
value as not set. An unreadable entry in `MAER_SYNC_TRUSTED_PROXIES` stops the
start instead (exit code 6). So does a value of any other variable that is not
text in UTF-8, for every command that reads it: the default in its place would
be an empty store in another folder. The one line names the variable. An empty
`MAER_SYNC_DB` or `MAER_SYNC_BIND` ends the same way, and so does a store named
`:memory:` or beginning with `file:`: what is written there may be gone with the
command. An empty `MAER_SYNC_KEY` or `MAER_SYNC_KATALOG` counts as not set.

    MAER_SYNC_PLAIN_WAYS: 'of' is neither on nor off; the plain ways stay on

### The identity of this service

**`/v2/key`, `/v1/session` and `/v2/session` carry no token, and that is by
design, not an omission.** `/v2/key` hands out the public half so a device can pin
it, and `/v1/session` and `/v2/session` trade a Noise handshake (the second one hybrid) for an encrypted session. The caller proves who it is INSIDE the session,
and that is what makes it possible to protect a sign-in: a sign-in carries the account
secret and happens before there is any token to prove anything with.

**`/v2/key` is the trust-on-first-use channel, and over a plain connection
whoever sits in the middle can answer it with their own key.** So a device
trusts the key the first time and holds on to it afterwards. The holding
happens on the device, and it is what makes a later swap noticeable.

On its first start the service makes itself a static key pair and prints the
fingerprint. From then on that fingerprint is its identity, and devices hold on
to it.

    $ maer-sync key
    key file: /var/lib/maer-sync/identity.key
    fingerprint: <fingerprint>
    this store expects: <fingerprint>
    the key <fingerprint> is the one this store expects

(Run inside the container; the fingerprint is left out here.)

Without a switch the command only shows: it makes no key and no store,
records nothing and leaves an older store in its form.

**The private half is a file beside the store, and deliberately not in the
database.** A copy of the database travels to wherever backups travel, and a
private key in it would let anybody holding an old copy answer as this
service to every device that ever pinned it. The store remembers only the
fingerprint, which names the service but proves nothing, and may safely sit in a backup.

**So a backup is two things, the database and the key file, kept apart.**
If you restore onto the same machine, the key is still there and nothing is asked.
On a new machine put both back, the database and `identity.key`: then no
device notices the move. With the database alone the service refuses to start.

**A key that changed or went missing stops the service instead of making a new
one.** The refusal names the fingerprint it expected, the one it found,
and the way out. The service exits 3 and binds no port.

Two commands say that a change is wanted, and nothing else in the service
will ever change an identity:

    maer-sync key --adopt   # the key here is the right one now
    maer-sync key --new     # make a new identity

**Another key costs something, with either command.** Every device refuses the
service until somebody accepts the new key there, and an app may then start
over and lose what only that device held, its listening history for example.
**If the old key file still exists, put it back instead of making a new one.**
Where the store already remembers another key, `key --adopt` takes the old one
back.

`--adopt` is for moving a service onto a machine that keeps its own key.
`--new` is a deliberate rotation: **every device that pinned the old key
will refuse this service until somebody accepts the new one.** The new key is
completely on the disk before anything changes, and the old one stays at
its place until the new one takes it. The command keeps the
previous key file beside the new one as `identity.key.was-<date>-<time>`,
because a rotation done by mistake must not be unrecoverable. **Every
rotation keeps its own file**, so the second one does not write over what
the first put aside; the command prints the name it used.

When the expected key lies beside its place in such a kept file, because a
change was interrupted, `serve` and `key` name that file. They look only at
files named like that, not at one moved under another name. Give it the name
of the key file again; no device notices. A kept file that cannot be read is
named too and passed over.

**A `key --new` or a first start that was killed can leave a file
`identity.key.` followed by 32 of the characters `0-9a-f`.** It holds a private
key that was never used. Delete it, unless `MAER_SYNC_KEY` names it. The files
`identity.key.was-…` are something else: those were used, keep them.

### Inside a session

Once a device holds the key it opens a handshake on `/v1/session` and from
then on sends every ordinary request SEALED: `POST /v1/session` with the
session's name in `X-Maer-Session` and a sealed frame as the body. The frame
holds the whole ordinary request (method, target, headers, body). The service
runs it through the same doors a plain request goes through, and the reply comes
back sealed. Nobody between the device and this process reads the token, the
path or the document. The exact form is described in `CONTRACT.md`.

**Requests outside a session are answered until you turn them off.**
A device that was not updated speaks in the clear, and it must keep syncing
until it is. When every device speaks inside a session, set `MAER_SYNC_PLAIN_WAYS=off`:
a plain request then gets a `426` with a message, and `/v1/health`,
`/v2/key`, `/v1/session` and `/v2/session` keep answering. In the container the
line goes into `.env`, see above. The suite drives both settings;
**which one your devices need is measured on them, not here.**

**A restart ends every session, on purpose.** The keys live in memory and
nowhere else, so a session that survived a restart would be one whose keys
were on disk. The device answers a `410` with one new handshake and one
retry, and nobody sees a message.

**A socket that may not open is refused before the upgrade, with a `403` and
an empty body**, whatever the reason: a wrong path, no token, an unknown
token, a session that has ended, or a plain socket while the plain ways are
off. The reason is not lost: the log line names it, with the close code it
stands for (for example 4401 for a missing token, 4410 for a session that has
ended, 4426 for a plain socket).
A client that asked with a token reads the `403` as "not authorized" the same
as a REST 401, never as "unreachable"; its REST calls carry the same token and
answer first, so the authorization state is decided there, and the socket only
speeds things up and is reopened silently. A client that asked with a session reads it as
the end of that session: it makes one new handshake and tries once more, and
its token is not in doubt.

**Every refusal leaves a line** in the log (`maer.sync`): the address the
connection came from, the owner, the document, the status and the gate's
sentence; a failed sign-in leaves that address and the owner, one that succeeds
the device name too. Behind a proxy that address is the one of the proxy; only
the line of a sign-in held back for too many attempts names the address from
`X-Real-IP`. Never a token, never a secret, never a body, and a case in the
suite reads the log to make sure of that. Without those lines the case the
service is built for (a device that writes empty at start-up and a client that
swallows the 409) would be invisible for as long as it lasts.

**What a caller chose appears in the log as one word.** In the path, the kind,
the scope, the device, the owner and the source of the catalog a space is written `\u{20}`, a line
break `\u{a}`, any other control character as its number too, and a backslash
is doubled; after 200 characters a value ends in `...<n>-more`. A filter on an
account named `anna b` therefore looks for `owner=anna\u{20}b`.

**The body limit protects the host; it is not a ceiling for data.** A document
larger than `MAER_SYNC_MAX_BODY_BYTES` is refused with 413 before it is
held in memory. It is generous on purpose and set per deployment; the
shrink gate protects the data, this protects the machine.

---

Other pages: [Setting it up by hand](setup.md) · [Running it in a container](container.md) · [The catalog index (optional)](catalog.md) · [Operating a running host](operation.md) · [Accounts and signing in](accounts.md) · [How it is built](design.md) · [Tests and measurements](testing.md)

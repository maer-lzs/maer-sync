# Accounts and signing in

Creating accounts, and how a device signs in since contract version 6. Back to the [README](../README.md).

## Accounts

Every path but `/v1/health`, `/v2/key`, `/v1/session`, `/v2/session` and the three sign-in
paths needs the header `Authorization: Bearer` followed by the token, and the account the request acts on comes
from the store's answer to that token, never from anything the caller wrote.

    maer-sync account <owner>            # password on stdin, never in argv
    maer-sync account-remove <owner>     # the account and its documents leave,
                                         # after a backup that rehearsed its restore
    maer-sync reset <owner>              # a one-time password that only changes the password
    maer-sync devices <owner>            # how each device of an account signed in last
    maer-sync forget-versions <owner>    # how many older versions its documents have,
                                         # and with --yes they go

**`account-remove` never writes over a backup.** Its file stands beside the
store under the name the command prints; if that name is taken, the new one gets
the next number. The account is removed only when the new file is in place and
came back from a trial restore, and for a name nobody has everything stays as it
is. **The file system of the store has to support hard links**: creating one is
the only step that never replaces another file. Without them, on FAT, exFAT and some network shares, the
command refuses and removes nothing. When a later step fails, the answer names
the backup, and it stays.

**It removes only what the backup holds, also while the service runs.** When a
device writes between backup and removal, the backup is made again. After five
backups that were overtaken in this way the command ends with exit code 1, says
so, and removes nothing. In that case sign the devices of the account out first
with `reset`, or stop the service. Once the account is gone its tokens open nothing, neither for a device that is
connected nor for a later account of the same name, which begins empty.

**A name with documents but without an account gets none.** A store from the
time before accounts, or one somebody edited by hand, can hold such documents. The
new account would find them, so `account` ends with exit code 1 and names
`account-remove`, which drops them after a backup.

### Signing in (version 6)

The exact wire format is in `CONTRACT.md`; this is what an operator needs to
know about it.

- **Three paths, only inside a session.** `/v1/salt` tells a device the salt
  and the form of an account, `/v1/token` trades a proof for a token,
  `/v1/password` changes the password. A plain request gets `426`.
- **The service holds a proof, stretched once more with scrypt**, never a
  password. Someone who steals the store can still guess passwords, at the cost of
  both stretchings per guess; the running service learns nothing it could open
  a sealed document with. Tokens are stored as digests, so a leaked store
  hands out no working credential.
- **A wrong proof and an owner that does not exist here get the same answer**, and
  `/v1/salt` answers every name with a salt of the same shape. **One answer
  does tell:** as long as the service knows the password of an account (you
  laid it down and no device has changed it yet, or it dates from before
  version 6), the form reads `secret`, because the device has to know that it
  must set a new password. With the first change of password that ends.
- **A password change withdraws every other token of the owner**, and a
  device holding one is told why (`X-Maer-Refusal: password-changed`).
- **Signing out in an app does not end the token here yet.** The app forgets
  the token, and the service goes on taking it until a change of password or
  `reset`. `devices` therefore still shows the device.
- **The service is ready for more:** a device can end its own token
  (`/v1/sign-out`), and the other devices notice nothing. A device that came by
  its token through a backup can take one of its own first (`/v1/own-token`),
  so that the former device can sign out alone; `devices` shows it as
  `form=own-token` with its time. No released version of the Mär apps asks for
  either so far. Against a stolen token neither helps: only a change of
  password or `reset` does.
- **Ten failed attempts per owner name and address in fifteen minutes**, and
  the next one gets `429` with `Retry-After`. Sixty from one address across all
  names have the same effect. A sign-in that succeeds never counts, so a household
  behind one address signs in as before. Which address counts behind a proxy is in
  [step 7 of the setup](setup.md#7-put-a-proxy-in-front-and-prove-the-socket).
- **`reset <owner>` makes a one-time password and shows it once.** It signs
  nobody in (`428`); it only lets a device set a new password, and every
  token of the account is withdrawn. The operator knows it, which is exactly
  why it can never become the key of the feed credentials.

The token rides in a header, never in the address: a query string is copied
into every access log and proxy record between the device and the service.
The WebSocket handshake takes headers too: a native client sets them, and
it is only browsers that cannot, which is why so many services end up
putting tokens in URLs.

---

Other pages: [Setting it up by hand](setup.md) · [Running it in a container](container.md) · [The catalog index (optional)](catalog.md) · [Operating a running host](operation.md) · [Accounts and signing in](accounts.md) · [How it is built](design.md) · [Tests and measurements](testing.md)

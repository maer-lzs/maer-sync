# Tests and measurements

How to run the suites, and what is measured and what is not. Back to the [README](../README.md).

## Running the tests

    werkzeug/vor-dem-commit.sh          # adds the tree and runs the whole gate
    werkzeug/tor.sh <log>               # the gate: both Rust suites, fences, hooks, server gate
    werkzeug/bau.sh test --offline      # the Rust suite of the service alone
    werkzeug/bau.sh test --offline --manifest-path abruf/Cargo.toml   # the one of the fetch program

The Rust suites run in the pinned build image and print their counts per file.
On a fresh clone, fetch the crates of both first (`werkzeug/bau.sh fetch
--locked`, and once more with `--manifest-path abruf/Cargo.toml`): the runs with
`--offline` do not.
The repository fences run on the host, because they ask git. A case that cannot
be checked on this copy is skipped with its reason instead of passing.

## What is measured, and what is not

- The suites drive the service alone, as units and over real connections:
  signing in, the round trip of a document and the changes socket. Neither the
  app nor a proxy is part of them; what was run through nginx is described in [step 7
  of the setup](setup.md#7-put-a-proxy-in-front-and-prove-the-socket).
- The takeover end to end (a locked, playing device stops within the claim's
  cadence when the other starts) needs two devices and is not measured here.
- The fallback cadence when the changes socket is down (the app polls every
  thirty seconds until it reopens) is a chosen value, not a measured one.

---

Other pages: [Setting it up by hand](setup.md) · [Running it in a container](container.md) · [The catalog index (optional)](catalog.md) · [Operating a running host](operation.md) · [Accounts and signing in](accounts.md) · [How it is built](design.md) · [Tests and measurements](testing.md)

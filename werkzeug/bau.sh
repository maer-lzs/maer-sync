#!/bin/sh
# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
# Builds the service in the pinned image, so no toolchain lies on the host.
#
# The INDEX digest is pinned, not the tag: `rust:1.100.1-alpine` moves with
# the next point release, the digest does not. The index covers
# linux/amd64 and linux/arm64/v8, so one value serves both hosts.
# A new digest is a new dependency and is approved on its own, like a
# crate; no hook holds it. tests/abbild.rs only checks that the three
# places name the same digest.
#
# The target is set EXPLICITLY. Without `--target` the switch
# `-C target-feature=+crt-static` applies to proc macros too, and the build
# stops (measured: "cannot produce proc-macro for curve25519-dalek-derive as
# the target x86_64-unknown-linux-musl does not support these crate types").
# With a target the switches apply to the target only, the proc macro builds,
# and the result runs without musl.
#
# Without `+crt-static` the result is NOT static: `ldd` names the musl loader,
# and in a glibc image it does not start. `ldd` alone is no proof, since it
# names the loader for a static position independent executable anyway.
#
# CARGO_HOME lies in the project and not in the home of the host: the build
# leaves nothing outside the tree, and undoing it means throwing ziel/ away.
set -eu

BASE="rust@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32"
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$HERE")

command -v docker >/dev/null 2>&1 || { echo "bau: no docker here" >&2; exit 1; }

# REACHABLE BEFORE PRESENT. Without this step a refused access looks like a
# missing image: `docker image inspect` gives 1 for both, and the message that
# tells them apart falls into `2>/dev/null`.
if ! why=$(docker version --format '{{.Server.Version}}' 2>&1); then
  echo "bau: docker does not answer, so NOTHING was measured about the images:" >&2
  echo "  $why" >&2
  exit 1
fi

# Without the pinned base image there is no fallback to a tag, or some day
# another version builds unnoticed.
docker image inspect "$BASE" >/dev/null 2>&1 || {
  echo "bau: the pinned base image is not here. Get it with:" >&2
  echo "  docker pull $BASE" >&2
  exit 1
}

# The own layer holds `musl-dev`, which every proc macro links against, to its
# version (see werkzeug/Dockerfile). Its name carries the digest of that file,
# which names the base image too: another text is another image, and a layer
# made from a former text is never used for it.
SUM=$(sha256sum < "$HERE/Dockerfile")
IMAGE="maer-sync-bau:$(printf '%.12s' "$SUM")"
docker image inspect "$IMAGE" >/dev/null 2>&1 || {
  echo "bau: building the layer $IMAGE from $BASE" >&2
  docker build -q -t "$IMAGE" -f "$HERE/Dockerfile" "$HERE" >/dev/null \
    || { echo "bau: the layer could not be built" >&2; exit 1; }
}

# One target per host architecture: x86_64 and aarch64 each build on a host
# of their own, so there is no cross compilation.
case "$(uname -m)" in
  x86_64)  TARGET=x86_64-unknown-linux-musl;  FLAGS=CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS ;;
  aarch64) TARGET=aarch64-unknown-linux-musl; FLAGS=CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS ;;
  *) echo "bau: unknown architecture $(uname -m)" >&2; exit 1 ;;
esac

mkdir -p "$ROOT/ziel/cargo-home"
# As the caller, not as root: a file of another owner in a checkout makes the
# next tool blind.
# `--init`: cargo as the first process of the container would not see the
# signal that ends the run, and the container would go on without its caller.
# MAER_SYNC_GATE goes in as the caller has it, and stays out where it is unset.
exec docker run --rm --init \
  --user "$(id -u):$(id -g)" \
  -v "$ROOT:/bau" \
  -e CARGO_HOME=/bau/ziel/cargo-home \
  -e CARGO_TARGET_DIR=/bau/ziel/abbau \
  -e CARGO_BUILD_TARGET="$TARGET" \
  -e "$FLAGS=-C target-feature=+crt-static" \
  -e MAER_SYNC_GATE \
  -w /bau \
  "$IMAGE" \
  cargo "$@"

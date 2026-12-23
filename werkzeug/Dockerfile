# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

# One layer on the pinned base image: `musl-dev`, held to its version.
#
# Every crate with a proc macro (here `curve25519-dalek-derive`) is built as a
# shared object for the host, and `ld` then looks for the start files of the C
# library in `musl-dev`. `rust:1.100.1-alpine` carries it already, in 1.2.6-r7
# (measured on 23.12.2026; the base image of Rust 1.85.1 did not). The line
# stays as the check: an image with another version stops the build.
#
# THE VERSION, NOT THE REVISION: Alpine keeps only the newest revision of a
# version in its index. A pin on `1.2.5-r11` broke every build on 08.11.2026,
# when the index had moved on to `1.2.5-r12`. A revision is a fix of the same
# version, so two hosts may build with two revisions, never with two versions.
FROM rust@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32
RUN apk add --no-cache musl-dev~1.2.6

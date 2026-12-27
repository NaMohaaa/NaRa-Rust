#!/bin/sh
# usage: release-notes.sh <version> <setup>; prints the text of the GitHub release. NaRa itself shows only what is above "## Install".
set -eu
changes=$(awk -v v="## $1" '$0 == v { on = 1; next } /^## / { on = 0 } on' CHANGELOG.md)
[ -n "$(echo "$changes" | tr -d '[:space:]')" ] || { echo "CHANGELOG.md has nothing about $1" >&2; exit 1; }
hash=$(sha256sum < "$2") # not through a pipe, which would hide that the file is missing
hash=${hash%% *}
cat <<TEXT
$changes

## Install

1. Download **NaRa-Rust-Setup-$1.exe** below and run it.
2. If Windows says "Windows protected your PC", choose **More info**, then **Run anyway**. NaRa is not code-signed.
3. Press **Alt+Space** and type the name of an app. If another app already uses that, it is usually **Win+Alt+N**.

It needs 64-bit Windows 10 (version 2004 or newer) or Windows 11; PCs with an ARM processor need Windows 11. PCs with *Smart App Control* switched on block unsigned apps, so NaRa cannot run there for now.

SHA-256 of the setup: \`$hash\`

We plan to use free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
[Code signing policy](https://github.com/NaMohaaa/NaRa-Rust/blob/main/docs/CODE_SIGNING.md) · [Privacy policy](https://github.com/NaMohaaa/NaRa-Rust/blob/main/docs/PRIVACY.md)
TEXT

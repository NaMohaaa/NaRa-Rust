#!/bin/sh
# usage: publish.sh <folder with the setup>; run by .github/workflows/build.yml after everything was tried.
# Publishes the version of app/Cargo.toml, unless it already is. Every NaRa Rust offers the result, so in doubt it stops.
set -eu
stop() { echo "::error::$1"; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' app/Cargo.toml | head -n 1)
# What core/src/updates understands. Anything else would be published and then offered to nobody.
echo "$version" | grep -Eqx '(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){2}' || stop "'$version' is not a version like 2.0.0"

# Not "gh release view": that also finds the draft which a run leaves behind when it is cancelled during the upload.
published=$(gh release list --limit 1000 --json tagName,isDraft --jq '.[] | select(.isDraft | not) | .tagName')
if echo "$published" | grep -qxF "v$version"; then echo "$version is already published."; exit 0; fi

# Somebody ran an old build again. The newer one publishes by itself.
main=$(git ls-remote origin refs/heads/main)
case $main in "$GITHUB_SHA"*) ;; *) echo "This is no longer the newest commit."; exit 0 ;; esac
# Deleting a release keeps its tag. A version that was withdrawn must not come back with the next push.
tag=$(git ls-remote origin "refs/tags/v$version")
[ -z "$tag" ] || stop "v$version was used before and has no release any more. Raise the version."
newest=$(echo "$published" | sed -En 's/^v([0-9.]+)$/\1/p' | sort -V | tail -n 1)
[ "$(printf '%s\n' "$newest" "$version" | sort -V | tail -n 1)" = "$version" ] || stop "$version is lower than $newest, which is already published"

setup="$1/NaRa-Rust-Setup-$version.exe"
sh tools/release-notes.sh "$version" "$setup" > notes.md
# gh keeps the release a draft until the setup is there, so NaRa never sees one without it.
gh release create "v$version" "$setup" --target "$GITHUB_SHA" --title "NaRa Rust $version" --notes-file notes.md --latest

#!/usr/bin/env bash
# Pull requests only: builds the command line for TARGET as release.yml's build job does on Linux (release-tools.sh, then
# release-build.sh with FAST=1, in a copy of this checkout at /tmp/release-pr/src, where that job's cache restores to),
# and puts its archive in DIST, for the packages, the snap and the MCP bundle that a pull request's desktop job makes
# and checks. Then removes /tmp/release-pr, so the next target's cache restores into an empty directory.
# Usage: packaging/release-pr-cli.sh x86_64-unknown-linux-musl true dist      (RUST set, as in release.yml's env)
set -euo pipefail
target=$1 server=$2
mkdir -p "$3"
dist=$(cd "$3" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
tools=/tmp/release-pr src=/tmp/release-pr/src
# what the cache restored, which mustn't bring config that could change the build (build's "Rust ..." step)
for f in cargo/config cargo/config.toml rustup/settings.toml; do
  [ ! -e "$tools/$f" ] && [ ! -L "$tools/$f" ] || { echo "::error::$tools/$f came from the cache"; exit 1; }
done
mkdir -p "$src"
cp -R "$root/." "$src/"
"$src/packaging/check-build-dir.sh" "$src"
"$src/packaging/release-tools.sh" "$tools" "$target"
out=$src/target/$target/release
# binaries a restored target/ brought, which a build that no longer makes them would leave to be packaged
rm -f "$out/plaintext" "$out/plaintext-server" "$out/plaintext.exe"
FAST=1 "$src/packaging/release-build.sh" "$src" "$target" "$server"
if [ "$target" = x86_64-unknown-linux-musl ]; then "$out/plaintext" --version; fi
if [ "$server" = true ]; then
  chmod 755 "$out/plaintext"
  tar -czf "$dist/plaintext-$target.tar.gz" -C "$out" plaintext
else
  (cd "$out" && zip -q "$dist/plaintext-$target.zip" plaintext.exe)
fi
rm -rf "$tools"

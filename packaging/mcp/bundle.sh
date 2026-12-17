#!/bin/sh
# Makes the MCP bundle (MCPB: a zip with manifest.json, which an MCP client installs in one go) from the release's
# command-line archives in DIST, for Macs (both processors), Windows and Linux:
#   packaging/mcp/bundle.sh 0.1.9 dist   # writes dist/plaintext-mcp.mcpb
# NO_MACOS=1 leaves the Macs out, for a pull request's check (release.yml doesn't upload their builds there).
set -eu
version=$1
dist=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/server"
macs="darwin-aarch64:aarch64-apple-darwin darwin-x86_64:x86_64-apple-darwin"
[ "${NO_MACOS:-}" != 1 ] || macs=
for t in $macs linux-aarch64:aarch64-unknown-linux-musl linux-x86_64:x86_64-unknown-linux-musl; do
  mkdir "$stage/server/${t%%:*}"
  tar -xzf "$dist/plaintext-${t#*:}.tar.gz" -C "$stage/server/${t%%:*}" plaintext
done
mkdir "$stage/server/windows-x86_64"
unzip -q "$dist/plaintext-x86_64-pc-windows-gnu.zip" plaintext.exe -d "$stage/server/windows-x86_64"
install -m 755 "$here/plaintext.sh" "$stage/server/plaintext.sh"
cp "$here/../../apple/Plaintext/Assets.xcassets/AppIcon.appiconset/mac-512.png" "$stage/icon.png"
sed "s/\"version\": \"VERSION\"/\"version\": \"$version\"/" "$here/manifest.json" > "$stage/manifest.json"
grep -q "\"version\": \"$version\"" "$stage/manifest.json"
rm -f "$dist/plaintext-mcp.mcpb"
(cd "$stage" && zip -q -X -r "$dist/plaintext-mcp.mcpb" manifest.json icon.png server)

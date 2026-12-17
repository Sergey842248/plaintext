#!/usr/bin/env bash
# Makes DIST/plaintext-mcp.mcpb from the command line's archives there (bundle.sh) and checks that its Linux command
# line starts as its manifest says, with no key yet: release.yml's mcpb job, and a pull request's desktop job. Needs zip
# and unzip; run it from the repository, on x86_64 Linux. NO_MACOS=1 as in bundle.sh.
# Usage: packaging/mcp/check.sh dist
set -euo pipefail
dist=$1
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
packaging/mcp/bundle.sh "$version" "$dist"
bundle=$(mktemp -d)
trap 'rm -rf "$bundle"' EXIT
unzip -q "$dist/plaintext-mcp.mcpb" -d "$bundle"
grep -q "\"version\": \"$version\"" "$bundle/manifest.json"
[ "$(/bin/sh "$bundle/server/plaintext.sh" --version)" = "plaintext $version" ]
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' |
  env -u PLAINTEXT_AGENT_KEY /bin/sh "$bundle/server/plaintext.sh" mcp > "$bundle/answers"
cat "$bundle/answers"
grep -q '"name":"run_with_secrets"' "$bundle/answers"
unzip -l "$dist/plaintext-mcp.mcpb"

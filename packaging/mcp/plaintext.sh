#!/bin/sh
# Starts the bundle's plaintext for this Mac or Linux machine: MCPB picks a command by OS only, not by processor.
d=$(dirname "$0")
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) exec "$d/darwin-aarch64/plaintext" "$@" ;;
  Darwin-x86_64) exec "$d/darwin-x86_64/plaintext" "$@" ;;
  Linux-aarch64 | Linux-arm64) exec "$d/linux-aarch64/plaintext" "$@" ;;
  Linux-x86_64) exec "$d/linux-x86_64/plaintext" "$@" ;;
  *) echo "plaintext: no build for $(uname -s) on $(uname -m) in this bundle" >&2; exit 1 ;;
esac

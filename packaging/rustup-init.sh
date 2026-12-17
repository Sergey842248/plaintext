#!/bin/sh
# Downloads rustup-init for this machine into DIR and checks it against the SHA-256 pinned here, so release builds
# don't run whatever sh.rustup.rs serves that day. The caller runs DIR/rustup-init (it goes by that name) with the
# toolchain it pins (RUST in release.yml).
# To bump: VERSION from static.rust-lang.org/rustup/release-stable.toml, and each sum from
# static.rust-lang.org/rustup/archive/VERSION/TRIPLE/rustup-init.sha256.
#   packaging/rustup-init.sh "$RUNNER_TEMP"
set -eu
version=1.29.4
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) triple=aarch64-apple-darwin sum=217d1f3386b158fa54c14e234bf59b060abfb955d511e2603e94ace0467796f8 ;;
  Linux/x86_64) triple=x86_64-unknown-linux-gnu sum=dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 ;;
  *) echo "no pinned rustup-init for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac
f=$1/rustup-init
# one already there (release.yml's pull-request cache) that matches is used again
if [ -f "$f" ] && [ "$( (/usr/bin/shasum -a 256 "$f" 2>/dev/null || sha256sum "$f") | cut -d' ' -f1)" = "$sum" ]; then chmod +x "$f"; exit 0; fi
/usr/bin/curl --retry 3 --retry-all-errors --proto '=https' --tlsv1.2 -sSf -o "$f" "https://static.rust-lang.org/rustup/archive/$version/$triple/rustup-init"
got=$( (/usr/bin/shasum -a 256 "$f" 2>/dev/null || sha256sum "$f") | cut -d' ' -f1)
[ "$got" = "$sum" ] || { echo "rustup-init $version for $triple has SHA-256 $got, not $sum" >&2; rm -f "$f"; exit 1; }
chmod +x "$f"

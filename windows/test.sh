#!/bin/sh
# Runs windows/Tests: the Windows app's Core (accounts, unlock, Windows Hello sessions, items, vaults, attachments,
# import and export, the kit, teams) against a local server, on this machine's build of the FFI. Needs the .NET 10 SDK.
set -eu
cd "$(dirname "$0")/.."
HOST=1 windows/build-rust.sh >/dev/null
# The ffi's brand logos as the app builds it (`brands`, which root CI doesn't turn on): every path plain enough for
# XAML's parser, and items matched to their logos.
out=$(cargo test --locked -q -p plaintext-ffi --features brands --lib -- brand_paths_plain site_icons_sealed_and_off 2>&1) || :
case "$out" in *"test result: ok. 2 passed; 0 failed"*) ;; *) printf '%s\n' "$out" >&2; exit 1 ;; esac
cargo build --locked -q -p plaintext-server
dir=$(mktemp -d)
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
PLAINTEXT_ADDR=127.0.0.1:$port PLAINTEXT_TEAMS=1 PLAINTEXT_DB="$dir/db" PLAINTEXT_SETUP_CODE=setup-code PLAINTEXT_NOTICE='Our terms change' PLAINTEXT_NOTICE_URL=https://example.org/terms/ "${CARGO_TARGET_DIR:-target}/debug/plaintext-server" >"$dir/server.log" 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; wait $server 2>/dev/null || :; rm -rf "$dir"' EXIT
dotnet run --project windows/Tests -- "http://127.0.0.1:$port" "$dir/app"

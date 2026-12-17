#!/bin/sh
# Installs what release.yml's build job compiles with into TOOLS, next to the clone: Rust ($RUST, with TARGET) through
# rustup-init.sh's pinned rustup-init, and on Linux zig with cargo-zigbuild and libudev-zero's source, pinned by
# checksum here. Their archives (and rustup-init) go to TOOLS/downloads, and one already there is used again: pull requests restore those
# and the toolchain from a cache (release.yml), keyed on this file, so a bump here starts them fresh. Every archive is
# checked against its sum either way; the restored toolchain isn't checked again.
#   RUST=1.100.1 packaging/release-tools.sh "$tools" x86_64-unknown-linux-musl
set -eu
tools=$1
target=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$tools/downloads"
env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin sh "$here/rustup-init.sh" "$tools/downloads"
# rustup-init fetches the channel's manifest even when a restored toolchain is current, and the home runners' line drops
# connections now and then
for i in 1 2 3; do
  env -i xcrun_nocache=1 HOME="$tools" PATH=/usr/bin:/bin:/usr/sbin:/sbin CARGO_HOME="$tools/cargo" RUSTUP_HOME="$tools/rustup" \
    "$tools/downloads/rustup-init" -y --no-modify-path --profile minimal --default-toolchain "$RUST" --target "$target" && break
  [ "$i" -lt 3 ] || exit 1
  echo "rustup-init failed, try $((i + 1)) of 3 in 20 s"; sleep 20
done
[ "$(uname -s)" = Linux ] || exit 0
while read -r name sum url; do
  f=$tools/downloads/$name
  # one restored that doesn't match is downloaded again
  if [ -f "$f" ] && ! printf '%s  %s\n' "$sum" "$f" | sha256sum -c --status; then rm "$f"; fi
  [ -f "$f" ] || /usr/bin/curl -sSfL "$url" -o "$f"
  printf '%s  %s\n' "$sum" "$f" | sha256sum -c
done <<EOF
zig.tar.xz 3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a https://ziglang.org/download/0.17.1/zig-x86_64-linux-0.17.1.tar.xz
zigbuild.tar.xz f9cc0d0a3d055ff276f097bf5fe0c879c674f27f1bd815fced4bdb0937264cb8 https://github.com/rust-cross/cargo-zigbuild/releases/download/v0.25.0/cargo-zigbuild-x86_64-unknown-linux-musl.tar.xz
libudev.tar.gz bf4372f79ddbe6b0e266a3d2994ffac7018a7edf4f87632aecb5176565d96138 https://github.com/illiliti/libudev-zero/archive/refs/tags/1.0.5.tar.gz
EOF
mkdir "$tools/zig" "$tools/libudev-zero"
tar -xJf "$tools/downloads/zig.tar.xz" -C "$tools/zig" --strip-components 1
tar -xJf "$tools/downloads/zigbuild.tar.xz" -C "$tools/cargo/bin" --strip-components 1 \
  cargo-zigbuild-x86_64-unknown-linux-musl/cargo-zigbuild
tar -xzf "$tools/downloads/libudev.tar.gz" -C "$tools/libudev-zero" --strip-components 1

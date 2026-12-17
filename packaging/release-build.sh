#!/bin/bash
# Compiles the command line (and with SERVER=true the server) for TARGET in SRC, a clone next to the tools
# release-tools.sh installed, with an empty environment: release.yml's build job, and rust-cache.yml's warming of its
# pull-request cache, which has to build the very same way. FAST=1 is the pull requests' profile: no LTO and parallel
# codegen, about half the build. Releases keep Cargo.toml's release profile (lto, codegen-units = 1).
#   FAST=1 packaging/release-build.sh "$SRC" x86_64-unknown-linux-musl true
set -eo pipefail # not -u: macOS's bash 3.2 calls an empty array unset
SRC=$1
TARGET=$2
SERVER=$3
tools=$(dirname "$SRC")
build=build; [ "$(uname -s)" = Linux ] && build=zigbuild
packages="-p plaintext-cli"; [ "$SERVER" = true ] && packages="$packages -p plaintext-server"
# The CLI's security keys go through hidapi, which links libudev: here libudev-zero, built by the same zig
# for the target, and found through packaging/libudev-pkg-config.sh. Device names come from the system's usb.ids
# (hwdata's path; without the file they're just missing).
udev=()
case "$TARGET" in
  *-linux-musl)
    u="$tools/udev"; t=$(echo "$TARGET" | tr - _)
    mkdir -p "$u/include" "$u/lib" "$u/obj"
    cp "$tools/libudev-zero/udev.h" "$u/include/libudev.h"
    for c in "$tools"/libudev-zero/udev*.c; do
      (cd "$u/obj" && env -i HOME="$tools" PATH="$tools/zig:/usr/bin:/bin" \
        zig cc -target "${TARGET%%-*}-linux-musl" -std=c99 -D_XOPEN_SOURCE=700 -DUSB_IDS_PATH='"/usr/share/hwdata/usb.ids"' -O2 -fPIC -c "$c")
    done
    env -i HOME="$tools" PATH="$tools/zig:/usr/bin:/bin" zig ar rc "$u/lib/libudev.a" "$u"/obj/*.o
    udev=("PKG_CONFIG_$t=$SRC/packaging/libudev-pkg-config.sh" "LIBUDEV_DIR=$u" LIBUDEV_STATIC=1 "CFLAGS_$t=-I$u/include")
    ;;
esac
"$SRC/packaging/check-build-dir.sh" "$SRC" # again, since a job running alongside could have planted one since
cd "$SRC"
fast=(); [ "${FAST:-}" = 1 ] && fast=(CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16)
env -i xcrun_nocache=1 HOME="$tools" PATH="$tools/cargo/bin:$tools/zig:/usr/bin:/bin:/usr/sbin:/sbin" \
  CARGO_HOME="$tools/cargo" RUSTUP_HOME="$tools/rustup" "${udev[@]}" "${fast[@]}" \
  cargo $build --release --locked --target "$TARGET" $packages

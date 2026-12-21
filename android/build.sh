#!/bin/sh
# Builds the Rust FFI for Android (cargo-ndk), generates its Kotlin bindings, then the APK.
#   android/build.sh                 release APKs of both flavors (R8), signed when android/keystore.properties exists:
#                                    play (Google Play's billing and Credential Exchange) and foss (no Google libraries)
#   TASK=assembleFossRelease android/build.sh   the release's APK, which F-Droid rebuilds (packaging/fdroid/)
#   TASK=bundlePlayRelease android/build.sh     the bundle for Google Play
#   TASK=assembleFossDebug android/build.sh
#   ABIS="x86_64" android/build.sh   fewer ABIs (default: arm64-v8a x86_64)
#   PROFILE=dev android/build.sh     unoptimized Rust, for quick local iteration
#   GRADLE_FLAGS="--no-watch-fs" android/build.sh   extra flags for Gradle
#   GRADLE=gradle android/build.sh   another Gradle than the wrapper (F-Droid's build server removes the wrapper)
# Needs: rustup, cargo-ndk 4.1.2 (`cargo install cargo-ndk --locked --version 4.1.2`), an Android SDK with NDK
# 28.2.13676358 (ANDROID_HOME, or ANDROID_NDK_HOME), and JDK 17+.
# Release builds are reproducible on Linux x86_64: the same commit gives the same APK in any directory, which F-Droid
# checks before it ships ours (android/release-apk.sh builds the release's APK that way). That takes the pinned Rust,
# NDK and cargo-ndk, and no machine's paths in the libraries (the remaps below). A build on macOS differs.
set -eu
cd "$(dirname "$0")/.."
rust=1.100.1 # release.yml's RUST; bump them together
# The version bump sets both; an APK that names another version than its tag never reaches F-Droid.
[ "$(sed -n 's/^versionName=//p' android/version.properties)" = "$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)" ] ||
  { echo "android/version.properties' versionName isn't Cargo.toml's version: the version bump sets both" >&2; exit 1; }
abis="${ABIS:-arm64-v8a x86_64}"
profile="${PROFILE:-release}"
gen=android/app/build/generated
PATH="$HOME/.cargo/bin:$PATH"
# Homebrew's Rust has no Android targets: put rustup's toolchain first.
targets=
for a in $abis; do
  case $a in
    arm64-v8a) targets="$targets --target aarch64-linux-android" ;;
    x86_64) targets="$targets --target x86_64-linux-android" ;;
    *) echo "unsupported ABI $a" >&2; exit 1 ;;
  esac
done
# shellcheck disable=SC2086 # $targets is a list of options
log=$(rustup toolchain install "$rust" --profile minimal --no-self-update $targets 2>&1) || { echo "$log" >&2; exit 1; }
PATH="$(dirname "$(rustup which --toolchain "$rust" cargo)"):$PATH"
if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -n "${ANDROID_HOME:-}" ]; then
  export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
fi
# No machine's paths in the libraries: the checkout, the target directory (after it: rustc takes the last match) and
# cargo's crate sources get fixed names. Only for this build: the host's tools keep sharing target/ with other builds.
root=$(pwd -P)
target=$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
cargo_home=$(cd "${CARGO_HOME:-$HOME/.cargo}" && pwd -P)
[ -n "$target" ] || { echo "cargo metadata named no target directory" >&2; exit 1; }
case "$root$target$cargo_home" in *[[:space:]]*) echo "RUSTFLAGS can't hold a path with spaces: $root, $target, $cargo_home" >&2; exit 1 ;; esac
remap="--remap-path-prefix=$root=/plaintext --remap-path-prefix=$target=/target --remap-path-prefix=$cargo_home=/cargo"

rm -rf "$gen/jniLibs" "$gen/uniffi" "$gen/assets"
set --
for a in $abis; do set -- "$@" -t "$a"; done
# The built-in brand logos (`brands`) are on, so the app ships client/brands/LICENSE.md as BRANDS.md (Font Awesome's
# CC BY asks for its credits), in its assets.
RUSTFLAGS="${RUSTFLAGS:-} $remap" CFLAGS="${CFLAGS:-} $(echo "$remap" | sed 's/--remap-path-prefix=/-ffile-prefix-map=/g')" \
  cargo ndk "$@" -P 29 -o "$gen/jniLibs" build --locked -p plaintext-ffi --lib --features plaintext-ffi/brands --profile "$profile"
mkdir -p "$gen/assets"
cp client/brands/LICENSE.md "$gen/assets/BRANDS.md"


cargo run --locked -q -p uniffi-bindgen-kotlin -- generate --language kotlin --no-format --out-dir "$gen/uniffi" src:plaintext_ffi

cd android
${GRADLE:-./gradlew} --quiet ${GRADLE_FLAGS:-} "${TASK:-assembleRelease}"
find app/build/outputs/apk -name '*.apk' | sed 's/^/Built android\//'

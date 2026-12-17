#!/bin/sh
# The release's APK: the foss flavor of this commit, built in fdroiddata's own build image (Debian, x86_64; Docker runs
# it through Rosetta or QEMU on a Mac), then signed here with the release key from android/keystore.properties: v2 and
# v3 only, keeping Gradle's alignment, so F-Droid can copy the signature onto its own build (a v1 signature adds files,
# and apksigner's default realignment moves them; minSdk 29 needs no v1).
# F-Droid rebuilds each tag in that image and ships our APK only if its build matches ours byte for byte apart from
# the signature (packaging/fdroid/README.md). Builds there match each other in any directory, but a build on macOS
# lays out the Rust library's code differently, so the release's APK always comes from here. About 30 minutes.
#   android/release-apk.sh dist      → dist/plaintext-android-<versionName>.apk
# Needs Docker, and ANDROID_HOME with build-tools 36.0.0 (for apksigner).
set -eu
cd "$(dirname "$0")/.."
out=${1:?usage: android/release-apk.sh OUTDIR}
image=registry.gitlab.com/fdroid/fdroidserver@sha256:dee12d536b891127ee984a699ce6542486f652b740f9f8ed56a9fa5b9c8a2bf2 # buildserver-trixie
test -z "$(git status --porcelain --untracked-files=no)" || { echo "Commit your changes first: F-Droid builds the commit, not the checkout." >&2; exit 1; }
test -f android/keystore.properties || { echo "android/keystore.properties is missing (android/TESTING.md)." >&2; exit 1; }
# A plain key=value file, as Gradle reads it here (no backslash escapes, so no backslash in the passwords).
prop() { sed -n "s/^$1[[:space:]]*=[[:space:]]*//p" "$2" | tr -d '\r'; }
ks=$(prop storeFile android/keystore.properties)
case $ks in /*) ;; *) ks=android/$ks ;; esac # Gradle reads it relative to android/
apksigner="${ANDROID_HOME:?set ANDROID_HOME}/build-tools/36.0.0/apksigner"
test -x "$apksigner" || { echo "No $apksigner: install build-tools 36.0.0." >&2; exit 1; }
test -f "$ks" || { echo "No keystore at $ks (android/keystore.properties)." >&2; exit 1; }
version=$(prop versionName android/version.properties)
code=$(prop versionCode android/version.properties)
[ -n "$version" ] && [ -n "$code" ] || { echo "android/version.properties needs versionName and versionCode." >&2; exit 1; }
# F-Droid builds the tag, so an APK from any other commit wouldn't match its build and that version wouldn't ship.
[ "$(git tag --points-at HEAD | grep -Fx "v$version")" ] || { echo "HEAD isn't the release tag v$version: git fetch --tags && git checkout v$version" >&2; exit 1; }
mkdir -p "$HOME/.cache"
src=$(mktemp -d "$HOME/.cache/plaintext-apk.XXXXXX") # under $HOME: some Docker setups share only that with the VM
trap 'rm -rf "$src"' EXIT
git archive HEAD | tar -x -C "$src"

# What fdroiddata's CI adds to the image, then the recipe's prebuild and build (packaging/fdroid/com.borodutch.plaintext.yml).
docker run --rm --platform linux/amd64 -v "$src:/src" -w /src -e ORG_GRADLE_PROJECT_versionCode="$code" -e owner="$(id -u):$(id -g)" \
  --entrypoint /bin/bash "$image" -c '
  set -eu
  apt-get update -qq && apt-get install -yqq build-essential openjdk-21-jdk-headless >/dev/null
  update-alternatives --set java /usr/lib/jvm/java-21-openjdk-amd64/bin/java
  export ANDROID_HOME=/opt/android-sdk
  sdkmanager "ndk;28.2.13676358" >/dev/null
  packaging/rustup-init.sh /tmp && /tmp/rustup-init -yq --no-modify-path --profile minimal --default-toolchain 1.100.1
  export PATH="$HOME/.cargo/bin:$PATH"
  cargo install -q cargo-ndk --locked --version 4.1.2
  TASK=assembleFossRelease android/build.sh || { chown -R "$owner" /src || true; exit 1; }
  chown -R "$owner" /src || true'

mkdir -p "$out"
apk="$out/plaintext-android-$version.apk"
p=android/keystore.properties
KS_PASS=$(prop storePassword $p) KEY_PASS=$(prop keyPassword $p) "$apksigner" sign \
  --ks "$ks" --ks-key-alias "$(prop keyAlias $p)" --ks-pass env:KS_PASS --key-pass env:KEY_PASS \
  --v1-signing-enabled false --v4-signing-enabled false --alignment-preserved true \
  --out "$apk" "$src/android/app/build/outputs/apk/foss/release/app-foss-release-unsigned.apk"
echo "Built $apk"

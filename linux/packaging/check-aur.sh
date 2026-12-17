#!/usr/bin/env bash
# test-builds.yml's checks on Arch of the Linux app it built into DIST (version VERSION, its tarball's SHA-256 SHA256):
# the AppImage starts with no GTK on the system, and the AUR package (linux/packaging/aur) builds from the tarball,
# passes namcap, installs and starts. With --cli, plaintext-bin too (linux/packaging/aur-cli), for the newest stable
# release on GitHub (pull requests only, so an apps-* release never waits on GitHub's copy of a v* release). Run it as
# root on Arch, from the repository; SYNCED=1 as in check-appimage.sh.
# Usage: linux/packaging/check-aur.sh 0.1.9-pr.12 <sha256> dist [--cli]
set -euo pipefail
VERSION=$1 SHA256=$2 dist=$3
linux/packaging/check-appimage.sh "$dist"

pacman -S --noconfirm --needed base-devel namcap
useradd -m builder
mkdir pkg
sed -e "s/@PKGVER@/${VERSION//-/_}/" -e "s/@SHA256@/$SHA256/" -e "s/@TAG@/apps-$VERSION/" linux/packaging/aur/PKGBUILD > pkg/PKGBUILD
cp "$dist/plaintext-linux-$VERSION-x86_64.tar.gz" "pkg/plaintext-linux-$VERSION-1-x86_64.tar.gz" # makepkg takes it from here rather than downloading it
chown -R builder pkg
su builder -c 'cd pkg && makepkg --nodeps --noconfirm && makepkg --printsrcinfo > .SRCINFO'
pacman -U --noconfirm pkg/*.pkg.tar.zst
# after installing, so it sees which packages the libraries come from
namcap pkg/PKGBUILD pkg/*.pkg.tar.zst | tee namcap.txt
if grep ' E: ' namcap.txt; then exit 1; fi
test -x /usr/bin/plaintext-desktop
test -x /usr/bin/plaintext-native-host
if ldd /usr/bin/plaintext-desktop /usr/bin/plaintext-native-host | grep 'not found'; then exit 1; fi
linux/packaging/smoke.sh plaintext-desktop

[ "${4:-}" = --cli ] || exit 0
pacman -S --noconfirm --needed openssh
latest=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/backmeupplz/plaintext/releases/latest)
linux/packaging/aur-cli/pkgbuild.sh "${latest##*/v}" aurcli
chown -R builder aurcli
su builder -c 'cd aurcli && makepkg --noconfirm && makepkg --printsrcinfo > .SRCINFO'
pacman -U --noconfirm aurcli/*.pkg.tar.zst
namcap aurcli/PKGBUILD aurcli/*.pkg.tar.zst | tee namcap.txt
if grep ' E: ' namcap.txt; then exit 1; fi
[ "$(plaintext --version)" = "plaintext ${latest##*/v}" ]

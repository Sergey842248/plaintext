#!/usr/bin/env bash
# The AppImage in DIST (linux/packaging/build.sh) starts on an Arch with no GTK: release.yml's appimage-check and a pull
# request's desktop job, and test-builds.yml. Run it as root on Arch, from the repository. SYNCED=1 when this run
# already synced pacman's package list (the job's first step did, for Node); otherwise this does.
# Usage: linux/packaging/check-appimage.sh dist
set -euo pipefail
# what every desktop has, and AppImages leave out, and a compositor to start it in
pacman -S$([ -n "${SYNCED:-}" ] || echo yu) --noconfirm --needed fontconfig freetype2 harfbuzz fribidi e2fsprogs libglvnd mesa libx11 wayland sway
if pacman -Q gtk4; then echo 'GTK is installed, so this proves nothing'; exit 1; fi
app=$(ls "$1"/plaintext-linux-*-x86_64.AppImage)
chmod +x "$app"
linux/packaging/smoke.sh "$app" --appimage-extract-and-run

#!/usr/bin/env bash
# Readies snapcraft's own image (ghcr.io/canonical/snapcraft:8_core24) for build.sh: the package lists that snapcraft
# installs the gnome extension's build packages from, and the extension files where snapcraft looks for them. Run as
# root before build.sh: release.yml's snap job, and the snap step of a pull request's desktop job.
set -euo pipefail
for i in 1 2 3; do
  apt-get update -qq && break
  [ "$i" -lt 3 ] || exit 1
  echo "apt-get failed, try $((i + 1)) of 3 in 20 s"; sleep 20
done
[ -e /usr/share/snapcraft/extensions/desktop ] ||
  ln -s /usr/lib/python3.12/site-packages/extensions/desktop /usr/share/snapcraft/extensions/desktop

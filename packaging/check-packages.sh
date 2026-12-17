#!/usr/bin/env bash
# The amd64 .deb and .rpm packages of the command line and the app (packaging/linux-packages.sh) in DIST install from
# this system's own package manager, the command line runs and the app starts. release.yml runs it on clean Debian,
# Ubuntu and Fedora: in packages-check, and in a pull request's desktop job. Run it as root, from the repository.
# Usage: packaging/check-packages.sh dist
set -euo pipefail
dist=$(cd "$1" && pwd) # apt-get takes a path to a .deb only when it has a slash
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
retry() { # the mirrors can be out of sync for a moment
  for i in 1 2 3; do
    "$@" && return
    [ "$i" -lt 3 ] || return 1
    echo "failed, try $((i + 1)) of 3 in 20 s"; sleep 20
  done
}
apt() { apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "$@"; }
# a compositor and Mesa for linux/packaging/smoke.sh, unless the image has them (ci-fleet's pkgcheck images do)
if ! { command -v sway && command -v dbus-daemon; } >/dev/null; then
  if command -v apt-get >/dev/null; then
    retry apt sway dbus libgl1-mesa-dri
  else
    # zchunk off: on the home runners plain-HTTP goes through apt-cacher-ng (http_proxy), which answers zchunk's
    # multi-range requests with the first range only, so dnf fails with "Unable to validate zchunk checksums"
    dnf install -y -q --setopt=zchunk=False sway dbus-daemon mesa-dri-drivers
  fi
fi
if command -v apt-get >/dev/null; then
  retry apt "$dist/plaintext-$version-amd64.deb" "$dist/plaintext-desktop-$version-amd64.deb"
else
  dnf install -y -q --setopt=zchunk=False "$dist/plaintext-$version-x86_64.rpm" "$dist/plaintext-desktop-$version-x86_64.rpm"
fi
[ "$(plaintext --version)" = "plaintext $version" ]
test -x /usr/bin/plaintext-desktop
test -x /usr/bin/plaintext-native-host
if ldd /usr/bin/plaintext-desktop /usr/bin/plaintext-native-host | grep 'not found'; then exit 1; fi
linux/packaging/smoke.sh plaintext-desktop

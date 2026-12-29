#!/usr/bin/env bash
# Prepare Debian userspace without running router, network, or browser services.
set -euo pipefail
umask 022
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
[[ $# == 3 ]] || { echo 'usage: stage-root.sh ROOT WORK PACKAGE-MANIFEST' >&2; exit 2; }
root="$1"
work="$2"
manifest="$3"
for tool in mmdebstrap tar gpg gpgv python3 dpkg-query; do
    command -v "$tool" >/dev/null || { echo "Privacy image needs $tool; see docs/LIVE.md." >&2; exit 1; }
done
if [[ -z "${LIVE_TOR_BROWSER_KEY:-}" ]]; then
    command -v curl >/dev/null || { echo 'Install curl or supply LIVE_TOR_BROWSER_KEY.' >&2; exit 1; }
fi
: "${LIVE_TOR_BROWSER_ARCHIVE:?Set LIVE_TOR_BROWSER_ARCHIVE to the Tor Project Linux x86-64 .tar.xz.}"
signature="${LIVE_TOR_BROWSER_SIGNATURE:-$LIVE_TOR_BROWSER_ARCHIVE.asc}"
[[ -f "$LIVE_TOR_BROWSER_ARCHIVE" && -f "$signature" ]] || {
    echo 'The official Tor Browser archive and detached .asc signature are required.' >&2; exit 1;
}
packages=(
    tor i2pd nftables iproute2 kmod util-linux python3 ca-certificates
    xserver-xorg-core xserver-xorg-input-evdev xserver-xorg-video-fbdev
    xauth kbd twm x11-xkb-utils xkb-data xfonts-base fonts-dejavu-core firefox-esr libgtk-3-0t64 libdbus-glib-1-2
)
include="$(IFS=,; echo "${packages[*]}")"
mmdebstrap --mode=unshare --variant=minbase --architectures=amd64 \
    --aptopt='APT::Install-Recommends "false"' --aptopt='Acquire::Languages "none"' \
    --include="$include" \
    --setup-hook='mkdir -p "$1/usr/sbin"; printf "#!/bin/sh\nexit 101\n" > "$1/usr/sbin/policy-rc.d"; chmod 755 "$1/usr/sbin/policy-rc.d"' \
    trixie "$work/privacy-root.tar" \
    "deb https://deb.debian.org/debian trixie main" \
    "deb https://deb.debian.org/debian trixie-updates main" \
    "deb https://deb.debian.org/debian-security trixie-security main"
tar --extract --file="$work/privacy-root.tar" --directory="$root" --no-same-owner
dpkg-query --admindir="$root/var/lib/dpkg" -W -f='${binary:Package}\t${Version}\n' > "$manifest"
rm -f "$work/privacy-root.tar"
install -d -m 0755 "$root/etc/plausible-privacy" "$root/etc/plausible-privacy/browser"
for name in net-init firewall.nft torrc i2pd.conf tunnels.conf router-control.py dhcp-hook; do
    [[ -f "$here/$name" ]] || { echo "Missing privacy component: $name" >&2; exit 1; }
    install -m 0644 "$here/$name" "$root/etc/plausible-privacy/$name"
done
chmod 0755 "$root/etc/plausible-privacy/"{net-init,dhcp-hook}
cp -R "$here/browser/." "$root/etc/plausible-privacy/browser/"
install -d "$root/usr/lib/firefox-esr/distribution"
install -m 0644 "$here/browser/i2p-policies.json" "$root/usr/lib/firefox-esr/distribution/policies.json"
if [[ -n "${LIVE_TOR_BROWSER_KEY:-}" ]]; then
    python3 "$here/install-tor-browser.py" "$LIVE_TOR_BROWSER_ARCHIVE" "$signature" "$root" --key "$LIVE_TOR_BROWSER_KEY"
else
    python3 "$here/install-tor-browser.py" "$LIVE_TOR_BROWSER_ARCHIVE" "$signature" "$root"
fi

# Keep the Debian userspace only. No installed services are used to boot this image.
# Avoid importing build host state and remove unused set-ID privileges before
# the root-owned cpio is created. Runtime launchers set UID/GID explicitly.
rm -f "$root/etc/resolv.conf" "$root/etc/machine-id" "$root/var/lib/dbus/machine-id" \
    "$root/etc/hostname" "$root/etc/hosts"
printf 'plausibleos\n' > "$root/etc/hostname"
printf '127.0.0.1 localhost plausibleos\n::1 localhost\n' > "$root/etc/hosts"
: > "$root/etc/resolv.conf"
find "$root" -xdev -type f -perm /6000 -exec chmod a-s {} +
find "$root/var/log" -type f -delete

#!/usr/bin/env bash
# Prepare Debian userspace without running router, network, or browser services.
set -euo pipefail
umask 022
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
[[ $# == 3 ]] || { echo 'usage: stage-root.sh ROOT WORK PACKAGE-MANIFEST' >&2; exit 2; }
root="$1"
work="$2"
manifest="$3"
for tool in mmdebstrap tar gpg gpgv python3 dpkg-query openssl; do
    command -v "$tool" >/dev/null || { echo "Privacy image needs $tool; see docs/LIVE.md." >&2; exit 1; }
done
command -v curl >/dev/null || { echo 'Privacy image needs curl.' >&2; exit 1; }
# Explicit local archive is a convenience, not permission to build stale software.
archive="${LIVE_TOR_BROWSER_ARCHIVE:-}"
if [[ -z "$archive" ]]; then
    archive="$(python3 -B "$here/fetch-tor-browser.py" "$work")"
else
    python3 -B "$here/fetch-tor-browser.py" --check-local "$archive"
fi
signature="${LIVE_TOR_BROWSER_SIGNATURE:-$archive.asc}"
[[ -f "$archive" && -f "$signature" ]] || { echo 'Missing Tor Browser archive or signature.' >&2; exit 1; }
# mmdebstrap's mapped root and APT's _apt/sqv process must both be
# able to traverse this path. The main build directory is intentionally
# mode 0700 and may also be beneath a private TMPDIR. Use an independent
# directory containing only public verification keys and build metadata.
keys="$(mktemp -d /tmp/plausible-apt-keys.XXXXXXXX)"
trap 'rm -rf -- "$keys"' EXIT
"$here/upstream-apt.sh" "$keys"
mkdir -p "$keys/build-prefs"
install -m 0644 "$here/upstream.preferences" "$keys/build-prefs/privacy"
install -m 0755 "$here/assert-current.sh" "$keys/assert-current.sh"
# The temporary GnuPG home was already removed by upstream-apt.sh.
# Do not relax permissions on the main build tree.
chmod 0755 "$keys" "$keys/build-prefs"
# mmdebstrap's setup hook runs before its first authenticated apt update.
# Copy the exact host-path keyrings into the isolated root, for apt inside
# the root as well as the bootstrap APT running outside it.
export PLAUSIBLE_APT_KEYS="$keys"
packages=(
    tor tor-geoipdb deb.torproject.org-keyring i2pd nftables iproute2 kmod util-linux python3 ca-certificates curl openssl
    xserver-xorg-core xserver-xorg-input-evdev xserver-xorg-video-fbdev
    xauth kbd twm x11-utils x11-xkb-utils xkb-data xfonts-base fonts-dejavu-core librewolf libgtk-3-0t64 libdbus-glib-1-2 dbus-daemon libgl1-mesa-dri libglx-mesa0
)
include="$(IFS=,; echo "${packages[*]}")"
mmdebstrap --mode=unshare --variant=minbase --architectures=amd64 \
    --aptopt='APT::Install-Recommends "false"' --aptopt='Acquire::Languages "none"' \
    --aptopt='APT::Update::Error-Mode "any"' --aptopt='Acquire::Check-Valid-Until "true"' \
    --include="$include" \
    --setup-hook='install -d -m 0755 "$1$PLAUSIBLE_APT_KEYS" "$1/etc/apt/preferences.d"; install -m 0644 "$PLAUSIBLE_APT_KEYS/"*.gpg "$1$PLAUSIBLE_APT_KEYS/"; install -m 0755 "$PLAUSIBLE_APT_KEYS/assert-current.sh" "$1$PLAUSIBLE_APT_KEYS/"; install -m 0644 "$PLAUSIBLE_APT_KEYS/build-prefs/privacy" "$1/etc/apt/preferences.d/plausible-upstream"' \
    --setup-hook='mkdir -p "$1/usr/sbin"; printf "#!/bin/sh\nexit 101\n" > "$1/usr/sbin/policy-rc.d"; chmod 755 "$1/usr/sbin/policy-rc.d"' \
    --customize-hook='chroot "$1" "$PLAUSIBLE_APT_KEYS/assert-current.sh"' \
    trixie "$work/privacy-root.tar" \
    "deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] https://deb.debian.org/debian trixie main" \
    "deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] https://deb.debian.org/debian trixie-updates main" \
    "deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] https://deb.debian.org/debian-security trixie-security main" \
    "deb [signed-by=$keys/tor.gpg] https://deb.torproject.org/torproject.org trixie main" \
    "deb [signed-by=$keys/i2pd.gpg] https://repo.i2pd.xyz/debian trixie main" \
    "deb [signed-by=$keys/librewolf.gpg] https://repo.librewolf.net librewolf main"
tar --extract --file="$work/privacy-root.tar" --directory="$root" --no-same-owner
dpkg-query --admindir="$root/var/lib/dpkg" -W -f='${binary:Package}\t${Version}\n' > "$manifest"
rm -f "$work/privacy-root.tar"
for pkg in tor i2pd librewolf; do
    dpkg-query --admindir="$root/var/lib/dpkg" -W -f='installed: ${binary:Package} ${Version}\n' "$pkg"
done
python3 -I -B "$here/reseed.py" verify-bundle "$here/i2pseeds.su3" "$root/usr/share/i2pd/certificates/reseed"
install -d -m 0755 "$root/etc/plausible-privacy" "$root/etc/plausible-privacy/browser"
for name in net-init firewall.nft torrc i2pd.conf tunnels.conf router-control.py reseed.py i2pseeds.su3 dhcp-hook; do
    [[ -f "$here/$name" ]] || { echo "Missing privacy component: $name" >&2; exit 1; }
    install -m 0644 "$here/$name" "$root/etc/plausible-privacy/$name"
done
chmod 0755 "$root/etc/plausible-privacy/"{net-init,dhcp-hook}
cp -R "$here/browser/." "$root/etc/plausible-privacy/browser/"
# Keep the vendor's bundled policies (including extension and privacy
# defaults). Override only our I2P route policy keys. A missing vendor
# policy is an incompatible package layout, not permission to fall back.
librewolf_policy="$root/usr/share/librewolf/distribution/policies.json"
[[ -x "$root/usr/share/librewolf/librewolf" && -f "$librewolf_policy" ]] || {
    echo 'LibreWolf package layout changed; refusing to build an unlocked browser.' >&2; exit 1;
}
python3 -I -B "$here/merge-librewolf-policy.py" "$librewolf_policy" \
    "$here/browser/i2p-policies.json" "$root/etc/plausible-privacy/browser/i2p-policies.json"
install -m 0644 "$root/etc/plausible-privacy/browser/i2p-policies.json" "$librewolf_policy"
if [[ -n "${LIVE_TOR_BROWSER_KEY:-}" ]]; then
    python3 "$here/install-tor-browser.py" "$archive" "$signature" "$root" --key "$LIVE_TOR_BROWSER_KEY"
else
    python3 "$here/install-tor-browser.py" "$archive" "$signature" "$root"
fi

# Preserve a release manifest for the verified Tor Browser bundle as well.
printf 'tor-browser\t%s\t%s\n' "$(basename "$archive")" "$(sha256sum "$archive" | awk '{print $1}')" >> "$manifest"
# The live session is immutable; no runtime apt update mechanism is enabled.
# Keep keys at the corresponding paths without a build-host temporary path.
install -d "$root/etc/apt/keyrings"
for vendor in tor i2pd librewolf; do
    install -m 0644 "$keys/$vendor.gpg" "$root/etc/apt/keyrings/plausible-$vendor.gpg"
    sed -i "s|$keys/$vendor.gpg|/etc/apt/keyrings/plausible-$vendor.gpg|g" "$root/etc/apt/sources.list"
done
rm -rf -- "$root$keys"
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

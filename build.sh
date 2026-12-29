#!/usr/bin/env bash
# Build a rootless, RAM-only, x86-64 BIOS/UEFI live image.
set -euo pipefail
umask 022
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
repo="$PWD"
usage() {
    cat <<'TXT'
Usage: ./build.sh [OUTPUT.iso]
Default: dist/PlausibleOS-live-amd64.iso
Runs on x86-64 Debian Linux; never writes to block devices.
Default privacy build: set LIVE_TOR_BROWSER_ARCHIVE to the official signed
Linux x86-64 Tor Browser .tar.xz and keep its .asc next to it.
LIVE_PRIVACY=0 keeps the original offline-only image without browsers.
Optional: LIVE_TOR_BROWSER_SIGNATURE, LIVE_TOR_BROWSER_KEY, LIVE_KERNEL_DEB and LIVE_BUSYBOX_DEB override build inputs;
          GRUB_LIBDIR and GRUB_FONT override GRUB module/font locations.
TXT
}
if [[ "${1-}" == --help || "${1-}" == -h ]]; then usage; exit 0; fi
if [[ $# -gt 1 ]]; then usage >&2; exit 2; fi
die() { printf 'build.sh: %s\n' "$*" >&2; exit 1; }
[[ "$(uname -sm)" == 'Linux x86_64' ]] || die 'Use an x86-64 Linux build host. The Mac app still uses scripts/build-app.sh.'
privacy="${LIVE_PRIVACY:-1}"
[[ "$privacy" == 0 || "$privacy" == 1 ]] || die 'LIVE_PRIVACY must be 0 or 1.'
if [[ "$privacy" == 1 && -z "${LIVE_TOR_BROWSER_ARCHIVE:-}" ]]; then
    die 'Set LIVE_TOR_BROWSER_ARCHIVE to the official Linux x86-64 .tar.xz and its corresponding .asc, or set LIVE_PRIVACY=0 for an offline image.'
fi
for tool in cargo rustc dpkg-deb grub-mkimage mformat mmd mcopy xorriso cpio gzip python3 depmod modprobe xz zstd readelf sha256sum; do
    command -v "$tool" >/dev/null || die "Missing tool: $tool. See docs/LIVE.md."
done
output="$(realpath -m -- "${1:-dist/PlausibleOS-live-amd64.iso}")"
[[ "$output" == *.iso ]] || die 'The output file name must end in .iso.'
mkdir -p -- "$(dirname "$output")"
work="$(mktemp -d)"
temporary="$(mktemp -- "$(dirname "$output")/.PlausibleOS-iso.XXXXXXXX")"
cleanup() { rm -rf -- "$work"; rm -f -- "$temporary"; }
trap cleanup EXIT
export LC_ALL=C
mkdir -p "$work/kernel" "$work/busybox" "$work/root" "$work/iso/boot/grub" "$work/debs"
if [[ "$privacy" == 1 ]]; then
    scripts/live/privacy/stage-root.sh "$work/root" "$work" "$work/iso/Privacy-packages.txt"
fi
mkdir -p "$work/root/"{bin,etc,proc,sys,dev,tmp,home,run}
grub_lib="${GRUB_LIBDIR:-/usr/lib/grub}"
grub_font="${GRUB_FONT:-/usr/share/grub/unicode.pf2}"
[[ -s "$grub_font" ]] || die "No GRUB font at $grub_font."
for m in i386-pc x86_64-efi; do
    [[ -f "$grub_lib/$m/modinfo.sh" ]] || die "Missing GRUB modules: $grub_lib/$m."
done

download_deb() {
    local name="$1" dest="$2" file
    command -v apt-get >/dev/null || die 'Pass local Debian packages or install apt.'
    mkdir -p "$work/debs/$dest"
    (cd "$work/debs/$dest"; apt-get download "$name" >&2)
    local candidates=("$work/debs/$dest/"*.deb)
    [[ ${#candidates[@]} == 1 && -f "${candidates[0]}" ]] || die "No package downloaded: $name."
    printf '%s\n' "${candidates[0]}"
}
kernel_deb="${LIVE_KERNEL_DEB-}"
busybox_deb="${LIVE_BUSYBOX_DEB-}"
if [[ -z "$kernel_deb" ]]; then
    command -v apt-cache >/dev/null || die 'Install apt or set LIVE_KERNEL_DEB.'
    pkg="$(apt-cache depends linux-image-amd64 | awk '/Depends: linux-image-[0-9]/{print $2;exit}')"
    [[ -n "$pkg" ]] || die 'No amd64 kernel candidate. Run apt update or set LIVE_KERNEL_DEB.'
    kernel_deb="$(download_deb "$pkg" kernel)"
fi
if [[ -z "$busybox_deb" ]]; then busybox_deb="$(download_deb busybox-static busybox)"; fi
for deb in "$kernel_deb" "$busybox_deb"; do
    [[ "$(dpkg-deb -f "$deb" Architecture)" == amd64 ]] || die "Not an amd64 Debian package: $deb"
done
dpkg-deb -x "$kernel_deb" "$work/kernel"
dpkg-deb -x "$busybox_deb" "$work/busybox"
{
    printf '%s\n' 'PlausibleOS Live includes these Debian packages:' ''
    for deb in "$kernel_deb" "$busybox_deb"; do
        dpkg-deb -f "$deb" Package Source Version Architecture
        sha256sum -- "$deb" | awk '{print "Package SHA256: " $1}'
        printf '\n'
    done
    printf '%s\n' 'Corresponding Debian sources: https://sources.debian.org/src/linux/ and https://sources.debian.org/src/busybox/' \
      'GRUB boot loader sources: https://sources.debian.org/src/grub2/' \
      'The ISO build does not install these packages on the host.'
} > "$work/iso/Live-packages.txt"

if [[ ! -e "$work/kernel/lib" && -d "$work/kernel/usr/lib" ]]; then ln -s usr/lib "$work/kernel/lib"; fi
kernels=("$work/kernel/boot/"vmlinuz-*)
if [[ ! -f "${kernels[0]}" ]]; then kernels=("$work/kernel/lib/modules/"*/vmlinuz); fi
[[ ${#kernels[@]} == 1 && -f "${kernels[0]}" ]] || die 'Expected one kernel in the Debian package.'
if [[ "${kernels[0]}" == */vmlinuz ]]; then
    kernel_release="$(basename "$(dirname "${kernels[0]}")")"
else
    kernel_release="$(basename "${kernels[0]}")"; kernel_release="${kernel_release#vmlinuz-}"
fi
[[ -d "$work/kernel/lib/modules/$kernel_release" ]] || die 'Kernel module directory not found.'
install -m 0644 "${kernels[0]}" "$work/iso/boot/vmlinuz"
busybox="$work/busybox/usr/bin/busybox"
[[ -f "$busybox" ]] || busybox="$work/busybox/bin/busybox"
[[ -f "$busybox" ]] || die 'BusyBox binary not found.'
if readelf -l "$busybox" | grep 'Requesting program interpreter' >/dev/null; then die 'BusyBox must be statically linked.'; fi
install -m 0755 "$busybox" "$work/root/bin/busybox"
for applet in mount modprobe setsid su setpriv stty poweroff; do
    "$work/root/bin/busybox" --list | grep -Fx "$applet" >/dev/null || die "BusyBox lacks the $applet applet."
done
if [[ "$privacy" == 1 ]]; then
    "$work/root/bin/busybox" --list | grep -Fx udhcpc >/dev/null || die 'BusyBox lacks udhcpc.'
else
    ln -s busybox "$work/root/bin/sh"
fi

target="${CARGO_TARGET_DIR:-$repo/target/live}"
target="$(realpath -m -- "$target")"
rust_target=x86_64-unknown-linux-musl
CARGO_TARGET_DIR="$target" CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="${CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER:-rust-lld}" \
    cargo build --locked --release --target "$rust_target" --bin plausibleos
app="$target/$rust_target/release/plausibleos"
if readelf -l "$app" | grep 'Requesting program interpreter' >/dev/null; then die 'The live binary must be statically linked.'; fi
install -m 0755 "$app" "$work/root/bin/plausibleos"
install -m 0755 scripts/live/init "$work/root/init"
install -m 0644 scripts/live/modules "$work/root/etc/live-modules"
if [[ "$privacy" == 1 ]]; then
    for account in live:1000 plausibletor:1101 plausiblei2p:1102 torbrowser:1103 i2pbrowser:1104; do
        name="${account%:*}"; id="${account#*:}"
        if awk -F: -v name="$name" -v id="$id" '$1==name || $3==id {found=1} END {exit !found}' \
            "$work/root/etc/passwd" "$work/root/etc/group"; then
            die "Account or numeric ID already in use: $account"
        fi
        printf '%s:x:%s:%s:PlausibleOS:/home/%s:/bin/false\n' "$name" "$id" "$id" "$name" >> "$work/root/etc/passwd"
        printf '%s:x:%s:\n' "$name" "$id" >> "$work/root/etc/group"
    done
    install -m 0644 scripts/live/privacy/modules "$work/root/etc/plausible-privacy/modules"
    cat scripts/live/privacy/modules >> "$work/root/etc/live-modules"
else
    printf '%s\n' 'root:x:0:0:root:/root:/bin/false' 'live:x:1000:1000:PlausibleOS:/home/live:/bin/false' > "$work/root/etc/passwd"
    printf '%s\n' 'root:x:0:' 'live:x:1000:' > "$work/root/etc/group"
fi
python3 scripts/live/copy-modules.py "$work/kernel" "$kernel_release" "$work/root" "$work/root/etc/live-modules"
(
    cd "$work/root"
    find . -print0 | sort -z | cpio --null -o -H newc --owner=0:0 --quiet
) | gzip -n -7 > "$work/iso/boot/initramfs"

boot_privacy=''
if [[ "$privacy" == 1 ]]; then boot_privacy='plausible.privacy=1'; fi
sed "s/@PRIVACY@/$boot_privacy/g" scripts/live/grub.cfg > "$work/iso/boot/grub/grub.cfg"
install -m 0644 "$grub_font" "$work/iso/boot/grub/unicode.pf2"
printf '%s\n' 'PlausibleOS live media' > "$work/iso/boot/plausible-live"
printf '%s\n' 'search --file --set=root /boot/plausible-live' 'configfile /boot/grub/grub.cfg' > "$work/early.cfg"
common=(normal configfile search search_fs_file iso9660 linux all_video gfxterm font)
bios="$grub_lib/i386-pc"; efi="$grub_lib/x86_64-efi"
grub-mkimage -O i386-pc-eltorito -d "$bios" -o "$work/iso/boot/grub/bios.img" -p /boot/grub -c "$work/early.cfg" biosdisk "${common[@]}"
grub-mkimage -O x86_64-efi -d "$efi" -o "$work/BOOTX64.EFI" -p /boot/grub -c "$work/early.cfg" fat part_gpt part_msdos "${common[@]}"
efi_image="$work/efi.img"
truncate -s 12M "$efi_image"
mkdir -p "$work/iso/EFI/BOOT"
install -m 0644 "$work/BOOTX64.EFI" "$work/iso/EFI/BOOT/BOOTX64.EFI"
mformat -i "$efi_image" ::
mmd -i "$efi_image" ::/EFI ::/EFI/BOOT
mcopy -i "$efi_image" "$work/BOOTX64.EFI" ::/EFI/BOOT/BOOTX64.EFI
xorriso -as mkisofs -V PLAUSIBLEOS -o "$temporary" \
    --grub2-mbr "$bios/boot_hybrid.img" --protective-msdos-label \
    -b boot/grub/bios.img -no-emul-boot -boot-load-size 4 -boot-info-table --grub2-boot-info \
    -append_partition 2 0xef "$efi_image" -appended_part_as_gpt \
    -eltorito-alt-boot -e '--interval:appended_partition_2:all::' -no-emul-boot "$work/iso"
chmod 0644 "$temporary"
mv -f -- "$temporary" "$output"
(cd "$(dirname "$output")"; sha256sum -- "$(basename "$output")" > "$(basename "$output").sha256")
printf 'Live ISO: %s\n' "$output"

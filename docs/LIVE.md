# PlausibleOS Live

The live image starts a Debian Linux kernel and the PlausibleOS desktop
directly from an initial RAM filesystem. It is **not** a Windows kernel
or emulator. The programs run as Rust ports inside the same desktop core
as the Mac app. The live user is unprivileged. The init script does not mount
disks or configure networking, and the image includes no installer. Files
and settings in the live session are lost at shutdown.

## Build

Use an x86-64 Debian 13 host, with current APT package lists, and a recent
Rust toolchain with its static Linux target:

```sh
sudo apt update
sudo apt install build-essential grub-common grub-pc-bin grub-efi-amd64-bin \
  cpio gzip xz-utils zstd kmod mtools xorriso python3 binutils
rustup target add x86_64-unknown-linux-musl
./build.sh
```

The build itself needs no root privileges. It downloads the amd64 kernel and
BusyBox from the host's authenticated APT repositories and compiles the app
from the locked Rust dependencies. It does not execute Debian package
installation scripts or require host chroot, loop, or mount access.
To reuse already downloaded, trusted packages, set `LIVE_KERNEL_DEB` and
`LIVE_BUSYBOX_DEB` to their absolute paths. Set `GRUB_LIBDIR` and
`GRUB_FONT` only if GRUB lives in nonstandard directories. Use
`./build.sh path/to/name.iso` to name a different output.

Default output: `dist/PlausibleOS-live-amd64.iso` and its `.sha256` file.
The ISO has a BIOS CD boot entry and an x86-64 UEFI boot image.
Check the hash before using the image:

```sh
(cd dist && sha256sum -c PlausibleOS-live-amd64.iso.sha256)
```

## Boot

Try a VM first. This example does not attach a disk or a network:

```sh
qemu-system-x86_64 -m 768 -vga std -nic none -boot d \
  -cdrom dist/PlausibleOS-live-amd64.iso
```

Use x86-64 BIOS or x86-64 UEFI firmware with Secure Boot off. This image
is not signed for Secure Boot. Use a compatible VM or a PC with a supported
Linux framebuffer, keyboard and mouse. If the default entry does not
display, try **firmware graphics**. It is not a native boot image for
Apple Silicon, and the i386/16-bit Windows binaries do not run on it.

The Linux host uses a packed-RGB framebuffer, a US keyboard layout,
and a relative mouse. For QEMU, use the default PS/2 mouse rather than a
USB tablet. Native Linux audio, printers, file pickers, system clipboard
and model providers are not configured in the live image. The app's
built-in dialogs and internal clipboard still work. Exit Program Manager
to power off the session. The Mac app still uses `./scripts/build-app.sh`.

For a repeatable headless boot check, install QEMU and use:

```sh
python3 scripts/live/smoke.py dist/PlausibleOS-live-amd64.iso
```

The test waits for a successfully written desktop frame, then checks mouse
movement and the Help key. With OVMF installed, pass
`--firmware /path/to/OVMF.fd` to check UEFI.

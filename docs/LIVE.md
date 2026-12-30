# PlausibleOS Live: Privacy Edition

The live image starts a Debian Linux kernel and the PlausibleOS desktop from
RAM. It is not a Windows kernel or emulator. The desktop and the original
programs run as Rust ports. There is no installer. The init script does not
mount internal drives, and files and settings are discarded at shutdown.

## Build

Use an x86-64 Debian 13 host with current authenticated APT indexes,
unprivileged user namespaces for `mmdebstrap`, and a recent Rust toolchain:

```sh
sudo apt update
sudo apt install build-essential grub-common grub-pc-bin grub-efi-amd64-bin \
  cpio gzip xz-utils zstd kmod mtools xorriso python3 binutils \
  mmdebstrap uidmap gnupg gpgv curl openssl
rustup target add x86_64-unknown-linux-musl
```

Run the builder:

```sh
./build.sh
```

Each build queries the official stable Tor Browser release metadata and
downloads that Linux x86-64 archive and its matching signature. It verifies
the [published signer fingerprint](https://support.torproject.org/tor-browser/getting-started/verifying-tor-browser/)
and GnuPG signature before unpacking, and matches the signed release notes
to the selected version. The installer normalizes the authenticated bundle's
directory and file modes for its dedicated unprivileged browser account;
the root-owned image does not give the browser write access. It uses fresh
authenticated stable repositories
from [the Tor Project](https://support.torproject.org/little-t-tor/getting-started/installing/),
[PurpleI2P](https://docs.i2pd.website/en/latest/user-guide/install/) and
[LibreWolf](https://librewolf.net/installation/debian/).
APT trust is scoped to each publisher and package; no Debian fallback for
these three applications. The public APT keyrings use a separate,
traversable temporary directory under /tmp so mmdebstrap's mapped root
and APT's unprivileged verifier can read them. The main build tree stays
private. Temporary keyrings are cleaned up even on failure. LibreWolf uses its current signed stable package; Tor Browser retains the official ESR-based Tor Browser bundle. Versions and Tor Browser archive hash
are recorded in `Privacy-packages.txt`. A failed repository refresh,
unexpected key, signature failure or missing upstream package stops the build.

For a previously downloaded official Tor Browser archive, set
`LIVE_TOR_BROWSER_ARCHIVE` (matching `.asc` alongside it). Even that
archive must match the current stable metadata. Optional key and detached
signature paths are `LIVE_TOR_BROWSER_KEY` and `LIVE_TOR_BROWSER_SIGNATURE`.
No generic Firefox substitution is allowed.

The build does not install on the host or write to block devices. It uses
authenticated Debian packages and the locked Rust dependencies. Set
`LIVE_KERNEL_DEB` and `LIVE_BUSYBOX_DEB` to paths to trusted amd64
packages to reuse them. `GRUB_LIBDIR` and `GRUB_FONT` override standard
GRUB paths. The output is `dist/PlausibleOS-live-amd64.iso` and its checksum,
or an alternate path passed to `./build.sh`.

The original offline framebuffer session remains available with
`LIVE_PRIVACY=0 ./build.sh`; this does not include network tooling or the
external browsers. The Apple Silicon app still builds with
`./scripts/build-app.sh`. It does not install this Linux firewall or these
browsers on the Mac.

## Boot and browse

Use x86-64 BIOS or UEFI with Secure Boot off. A VM with a wired virtual NIC,
standard VGA and at least 4 GiB RAM is a practical starting point. Both
relative PS/2 mice and absolute USB tablets are supported. The desktop
does not require a serial port. Program Manager opens maximized with only
the Privacy group expanded; the original groups remain as group icons.
The classic-colors boot entry uses the original gray/blue VGA palette.
This is a native Rust recreation, not a Microsoft Windows installation. Native Apple Silicon boot, Wi-Fi provisioning, and physical PC
compatibility are not verified. If default graphics fail, try the firmware
graphics menu entry. The offline recovery entry disables privacy services
without enabling a direct-network fallback. Late input devices are granted
access without a reboot. The desktop starts without waiting for Tor, I2P,
DHCP or the browser broker. If it exits abnormally,
PID 1 closes the browser session and retries the desktop after five
seconds; a normal Program Manager exit still powers off the VM. There is
no disk persistence. Startup failure diagnostics are shown on the local
console and kept in a RAM-only log; a missing COM1 cannot stop the desktop.
If the framebuffer driver rejects a transfer, the session tries another
supported transfer and reopens the framebuffer without deleting windows.

Program Manager includes retro-style manager and browser shortcuts. The managers show status and can start, stop, or restart their own router without changing the firewall:

- **Tor Manager** shows the system Tor state. **Tor Browser** starts the
  verified Tor Project browser on a separate graphical console, with its
  own process account and RAM profile. Its only network socket route is
  loopback SOCKS on `127.0.0.1:9050`. Its SOCKS-only provider does not
  require a Tor control port. Startup verifies Tor's local SOCKS5
  handshake from the browser account; this does not prove a public
  circuit is usable. To check the current exit route, open
  `https://check.torproject.org/` in Tor Browser. Use it for onion services
  and for clearnet sites through Tor exits.
- **I2P Manager** shows the local i2pd state. **I2P Browser** is a separate
  LibreWolf session locked to the loopback HTTP proxy at
  `127.0.0.1:4444`. I2P outproxies are disabled. Use I2P for I2P sites,
  not as a second route to the clearnet. A listening proxy does not prove
  that I2P tunnels have formed. The build preserves LibreWolf's signed-package
  defaults and merges the I2P-only restrictions, including permitting HTTP
  I2P sites. The local I2P Browser start page explains the allowed address
  formats and the built-in organization-blocked policy message. Ordinary
  internet addresses and search-engine keywords cannot use this browser;
  use Tor Browser for clearnet. There is no stock Firefox fallback.

The browser window manager and chrome match the desktop: the default
PlausibleOS mint/dark palette and the classic VGA gray/blue palette are
selected from the current Program Manager mode on each launch. The
cosmetic stylesheet is scoped to privileged browser chrome only; it is
not applied to websites, does not alter viewport dimensions or fonts,
and does not disable Tor Browser or LibreWolf fingerprinting defenses.
This is not a guarantee of anonymity; a modified browser configuration
is not an independently audited Tor Browser distribution.

The image explicitly includes the X11 misc and 75dpi bitmap fonts. The
build checks their font indexes, and TWM uses the fixed bitmap font for
every decoration with the C locale. Browser locale settings are unchanged.

Each browser gets a local DBus session on a new RAM-only machine ID.
Xorg also gets a separate local system bus under its own restricted UID.
That bus has no IP listener, service activation directories, or access
to ordinary system services. Before launching a browser the broker
verifies that its own root Xorg process accepts the session's X11 cookie.
At launch, the window manager sizes the browser to the current display,
including its title bar and border. Use the maximize button or Alt+F10
to maximize or restore a window manually. Firefox's content letterboxing
and other privacy preferences remain unchanged.

A local notice stays visible while the actual Mozilla browser window is
loading. Cancel closes an unfinished launch. The broker reports success
only after a real browser window maps; a failed launch or a startup
deadline returns to Program Manager. Startup failure diagnostics are bounded;
later browser output is discarded. Alt+F4 or the title-bar close button
returns to Program Manager.
Close the browser window to return to the desktop. Only one browser
console runs at a time. Tor Browser uses an external Tor daemon; its
built-in connection or identity controls can be unavailable without a
control port. The launcher disables the bundled daemon and its control-port
startup test; the system Tor SOCKS listener remains mandatory. There is no browser-to-router control port, shared profile,
stock Firefox fallback for Tor, or native Janus route to the Internet.

## What the firewall covers

The early supervisor applies and checks an nftables default-deny table
**before** configuring the first eligible wired link. If validation fails
there is no supported direct-network fallback. The desktop account
cannot use either browser proxy. Each browser UID may connect only to its
assigned loopback port. No browser may query LAN DNS, connect directly
to another host, forward packets, or use IPv6 networking.

Tor itself must contact relays. i2pd itself must contact I2P peers. Reseed HTTPS and its DNS resolution
run through Tor using a dedicated restricted account; routers and browsers
do not use the LAN DNS resolver. Wired
DHCP and link-layer traffic are required to get online. These are
infrastructure exceptions, not app traffic or a promise of anonymity. A
locally administered MAC address is chosen per boot. Networks that require a
registered MAC will not connect; correct system time is needed for bootstrap.
Do not confuse “Tor and I2P only” with running a Tor exit relay; this
image does not run one.

The structure follows [PrestiumOS](https://github.com/MycroftCanner2/PrestiumOS/tree/55552de3dae84bf4daf141a365dcb36a3aeae8a7):
early filtering (see the [PrestiumOS license](PRESTIUM-LICENSE.txt)), a system Tor daemon rather than a separate bundled Tor
process, and distinct browser profiles. PlausibleOS supplies a separate
initramfs supervisor and firewall suited to its RAM-only environment.

## I2P reseed

The image includes the signed SU3 bootstrap bundle from the referenced
PrestiumOS tree. The build and first boot check its pinned digest and signer using
i2pd's trusted reseed certificates. At build time, the build host also attempts
to fetch a recent SU3 from the approved HTTPS reseed sources. It validates the
signature against the installed i2pd certificates, the timestamp and the peer
record publication times. At boot, the optional image seed is verified again.
An invalid, missing or stale image seed falls back to the signed pinned copy.
The build downloader is not installed in the ISO and does not change the
Tor-only runtime reseed route. Once Tor has bootstrapped, a restricted
helper tries to replace it with fresh, authenticated SU3 from the approved
reseed servers through Tor SOCKS, including remote DNS. It validates the
container, signer, timestamp, and RouterInfo entries, and prevents rollback.
No unsigned seed, direct HTTP/DNS fallback, or unverified replacement is
accepted. The pinned bundled seed can age; it is only a bootstrap fallback
and the manager distinguishes its state from a successful refresh.
Reseed updates remain in RAM. A requested refresh that succeeds restarts
I2P with the authenticated seed and clears only its volatile router database.
An automatic refresh retries after a five-minute cooldown if it fails.
If the current router reports that its initial local seed failed, a verified
replacement triggers recovery; a healthy running router is not restarted
merely because new seed data arrived. An unchanged DHCP lease renewal does
not remove the address or stop either router.

## Verification

`python3 -B scripts/live/privacy/test-build.py` checks build prerequisites,
the firewall marker gate, and the bundle extractor without creating an ISO.
Run `python3 -B scripts/live/privacy/test-fetch-tor-browser.py` for release
metadata and download fixtures.
Run `python3 -B tests/test_live_privacy_network.py` and
`python3 -B scripts/live/privacy/browser/test_broker.py` for offline
firewall/control and browser broker fixtures.
Run `python3 -B tests/test_live_reseed.py` for offline signed SU3 tests.
`python3 scripts/live/smoke.py dist/PlausibleOS-live-amd64.iso` checks
desktop presentation, mouse movement, Help, and an additional 30-second
responsiveness check in a VM with networking disconnected. It allocates
4 GiB by default for the privacy image; use `--memory 768` for the smaller
offline image. Use `--firmware /usr/share/ovmf/OVMF.fd` to repeat the
check with UEFI. To test network reachability and leak resistance, exercise
both browsers inside the newly built image on an isolated test network
before relying on it. An offline VM smoke test is not a network leak test.

For an actual restart regression, first build a local offline image with
`LIVE_PRIVACY=0 ./build.sh`, then run
`python3 scripts/live/test-recovery.py dist/PlausibleOS-live-amd64.iso`.
This creates a disposable fault-injection copy, forces the first desktop
process to exit with status 99, and simulates an unavailable firewall. It
requires a responsive restarted desktop and verifies that the browser
launcher stays disabled. It never changes the input ISO or tests real
network routing.

For a VirtualBox-style regression test on QEMU, select its VMware-compatible
VGA adapter and USB tablet, without a serial device:

```sh
python3 scripts/live/smoke.py dist/PlausibleOS-live-amd64.iso \
  --vga vmware --tablet --no-serial --memory 4096
```

This verifies an actual icon double-click and Help window, followed by a
responsiveness soak. If diagnosing a different VM with serial enabled, save
the boot console using `--serial-log boot.log`.

For responsive pointer movement, the live host reuses the shell's rendered
canvas where safe, composites only changed VGA pixels, and transfers only
damaged framebuffer spans. Large repaints still use a bulk transfer.
Fractional VGA scaling keeps the desktop aspect ratio. No application or
input functionality is removed.

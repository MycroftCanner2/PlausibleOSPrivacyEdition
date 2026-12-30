# Live browser services

The native PlausibleOS managers and shortcuts open a separate live-only
graphical session. Close the browser with its title-bar control or
Ctrl+Shift+W to return to PlausibleOS. Do not expect the desktop and
browser to share a clipboard, downloads, passwords, or profile.

The root-owned browser broker accepts a fixed action from the live desktop
account (UID 1000) on the local browser request socket. It checks the live
network firewall marker and the selected router state before switching
to VT2. The client sends exactly `tor\n`, `i2p\n`, `tor classic\n` or `i2p classic\n`, shuts down the write
side, and reads one reply. The broker permits only one browser at a time. A startup notice offers
Cancel; the broker returns to the desktop if startup fails or no usable
browser window appears before the deadline. It never reports success for
an unmapped browser process.
Browser, window manager, and profile run as the selected unprivileged
browser account. Xorg listens locally and requires the per-session
authorization token. The profiles reside under `/run` and are removed
after each session. Browser accounts cannot use the other router or take
a direct network route under the live firewall.

- **Tor Browser** starts the build-verified Tor Project bundle in
  `/opt/tor-browser`, preserving its supplied profile defaults. The signed
  bundle’s directories and executable files are installed mode 0755 and data
  files mode 0644 so the dedicated browser UID can read and execute them but
  cannot modify the root-owned installation. It uses the
  system Tor SOCKS listener on `127.0.0.1:9050`. It does not start its own
  Tor daemon or use ordinary Firefox as a fallback. The configuration does
  not expose a Tor control port to Tor Browser. Control-dependent UI
  (including circuit display and New Identity) is unavailable; some
  upstream builds may show a control-port warning. Close and reopen the
  browser for a fresh profile. Obtain Tor Browser release updates when
  rebuilding the image. Do not use this browser if the build's authenticity
  has not been verified.
- **I2P Browser** is LibreWolf from its signed stable Debian package with locked I2P-only preferences
  and the local i2pd HTTP(S) proxy on `127.0.0.1:4444`. It is not an official
  I2P browser distribution. The live I2P daemon has no clearnet outproxy.
  Enter an `http://…i2p` or `https://…i2p` address. No direct or Tor fallback
  is configured. The local help page opens on startup and explains this policy.
  LibreWolf’s built-in “Your organization has blocked access” message is
  expected for clearnet URLs. For a valid .i2p URL that fails, use the complete
  address and inspect I2P Manager; its local proxy can run before tunnels
  are established. The only non-I2P WebsiteFilter exception is the bundled
  local help page; the address bar does not send keyword searches to a public
  search engine.

The separate graphical shell uses the packaged framebuffer driver and
static local keyboard and mouse devices found at launch. If a keyboard,
mouse, framebuffer, verified Tor Browser, locked I2P policy, or the
corresponding local router is unavailable, the broker refuses that launch.
This arrangement is not a full desktop sandbox or a guarantee of
anonymity against compromised software or hardware.

The Tor launch pattern is adapted from
[PrestiumOS](https://github.com/MycroftCanner2/PrestiumOS/blob/main/config/includes.chroot/usr/local/bin/tor-browser),
without its control-port filter or external I2P outproxy. Firefox-compatible policy
options are documented by [Mozilla](https://mozilla.github.io/policy-templates/).

Both browser windows use the active PlausibleOS dark/mint or classic
gray/blue palette. The fixed request selects only a bundled theme, never
an arbitrary path. Browser chrome CSS is scoped to browser.xhtml, leaving
webpage content styling, zoom, viewport and privacy preferences unchanged.
The official Tor Browser bundle keeps its Tor-specific defenses and uses
the already-running Tor daemon; only its bundled daemon launcher is skipped.

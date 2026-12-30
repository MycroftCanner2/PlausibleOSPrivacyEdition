"""No sockets or real interface writes: verify the boot guard and fake DHCP."""
import configparser
import importlib.util
import struct
import os
import pathlib
import subprocess
import tempfile
import unittest

CONFIG = pathlib.Path(os.environ.get(
    "PRIVACY_TEST_CONFIG", pathlib.Path(__file__).resolve().parents[1] / "scripts/live/privacy"
))

def put(path, text, mode=0o644):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(mode)

class PrivacyBoot(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.conf = self.root / "conf"
        self.conf.mkdir()
        self.run_dir = self.root / "state"
        self.bin = self.root / "bin"
        self.bootlog = self.root / "bootlog"
        self.env = dict(os.environ, TEST_LOG=str(self.bootlog), TEST_STATE=str(self.run_dir))
        for name in ("firewall.nft", "torrc", "i2pd.conf", "tunnels.conf", "dhcp-hook", "router-control.py", "reseed.py"):
            put(self.conf / name, (CONFIG / name).read_text(), 0o755)
        put(self.root / "cmdline", "quiet plausible.privacy=1")
        (self.root / "sys/class/net/eth0/device").mkdir(parents=True)
        put(self.root / "sys/class/net/eth0/type", "1\n")
        (self.root / "sys/class/net/lo").mkdir()
        (self.root / "certificates/reseed").mkdir(parents=True)
        put(self.bin / "bb", """#!/bin/sh
case "$1" in
 id) printf '0\\n' ;;
 cat) shift; exec cat "$@" ;;
 sysctl) echo SYSCTL >> "$TEST_LOG" ;;
 od) printf ' 01 02 03 04 05\n' ;;
 udhcpc) test "$(cat "$TEST_STATE/firewall-ready")" = ready || exit 2
         echo DHCP >> "$TEST_LOG"; exit 1 ;;
 *) exit 1 ;;
esac
""", 0o755)
        put(self.bin / "nft", """#!/bin/sh
echo "NFT $*" >> "$TEST_LOG"
case "$1" in
 list) echo 'policy drop;' ;;
 -f) if [ "$2" != "-" ] && [ "${FAIL_FIREWALL-}" = 1 ]; then exit 1; fi
     if [ "$2" = "-" ]; then cat >> "$TEST_LOG"; else cat "$2" >> "$TEST_LOG"; fi ;;
esac
""", 0o755)
        put(self.bin / "ip", '#!/bin/sh\necho "IP $*" >> "$TEST_LOG"\n', 0o755)
        for name in ("setpriv", "tor", "i2pd", "chown", "python3"):
            put(self.bin / name, "#!/bin/sh\nexit 0\n", 0o755)
        self.replace = {
            "PATH=/usr/sbin:/usr/bin:/sbin:/bin": f"PATH={self.bin}:/usr/bin:/bin",
            "/bin/busybox": str(self.bin / "bb"),
            "/etc/plausible-privacy": str(self.conf),
            "/run/plausible-privacy": str(self.run_dir),
            "/proc/cmdline": str(self.root / "cmdline"),
            "/sys/class/net": str(self.root / "sys/class/net"),
            "/usr/share/i2pd/certificates": str(self.root / "certificates"),
            "/run/plausible-tor": str(self.root / "tor"),
            "/run/plausible-i2p": str(self.root / "i2p"),
            "/etc/.plausible-resolv.tmp": str(self.root / "resolv.tmp"),
            "/etc/resolv.conf": str(self.root / "resolv.conf"),
        }

    def run_script(self, name, args=(), **environment):
        source = (CONFIG / name).read_text()
        for left, right in self.replace.items():
            source = source.replace(left, right)
        return subprocess.run(
            ["sh", "-s", "--", *args], input=source, text=True,
            capture_output=True, timeout=5, env=dict(self.env, **environment),
        )

    def test_missing_marker_refuses_without_side_effects(self):
        put(self.root / "cmdline", "quiet")
        p = self.run_script("net-init")
        self.assertNotEqual(p.returncode, 0)
        self.assertFalse(self.bootlog.exists())
        self.assertFalse(self.run_dir.exists())

    def test_failed_firewall_leaves_all_links_down(self):
        p = self.run_script("net-init", FAIL_FIREWALL="1")
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        trace = self.bootlog.read_text()
        self.assertIn("IP link set dev eth0 down", trace)
        self.assertNotIn("IP link set dev eth0 up", trace)
        self.assertNotIn("DHCP", trace)
        self.assertFalse((self.run_dir / "firewall-ready").exists())

    def test_firewall_then_route_and_dhcp(self):
        p = self.run_script("net-init")
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)  # fake DHCP exits
        trace = self.bootlog.read_text()
        order = [
            "IP link set dev eth0 down", "NFT -c -f", "NFT -f",
            "NFT list chain inet plausible_privacy forward",
            "IP link set dev eth0 address 02:01:02:03:04:05",
            'add element inet plausible_privacy uplinks { "eth0" }',
            "IP link set dev eth0 up", "DHCP",
        ]
        self.assertTrue(all(item in trace for item in order), trace + p.stderr)
        indices = [trace.index(item) for item in order]
        self.assertEqual(indices, sorted(indices))
        self.assertFalse((self.run_dir / "firewall-ready").exists())

    def test_dhcp_masks_and_resolver_are_not_arbitrary_commands(self):
        put(self.run_dir / "private/interface", "eth0\n")
        opts = dict(interface="eth0", ip="10.0.2.15", subnet="255.255.255.0",
                    router="10.0.2.2 10.0.2.3", dns="10.0.2.3 10.0.2.3 1.1.1.1 ; bad",
                    domain="hidden.example", search="private.example")
        p = self.run_script("dhcp-hook", ["bound"], **opts)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertTrue((self.run_dir / "private/leased").is_file())
        self.assertFalse((self.root / "resolv.conf").exists())
        trace = self.bootlog.read_text()
        self.assertIn("IP -4 addr add 10.0.2.15/24 dev eth0", trace)
        self.assertIn("IP -4 route replace default via 10.0.2.2 dev eth0", trace)
        for bad in ("1.2.3.4;echo", "001.2.3.4", "1.2.3.256"):
            p = self.run_script("dhcp-hook", ["renew"], **dict(opts, ip=bad))
            self.assertNotEqual(p.returncode, 0)
            self.assertFalse((self.run_dir / "private/leased").exists())
        for bad in ("255.0.255.0", "255.255.255.255", "255.255.0.0;echo"):
            p = self.run_script("dhcp-hook", ["renew"], **dict(opts, subnet=bad))
            self.assertNotEqual(p.returncode, 0)
            self.assertFalse((self.run_dir / "private/leased").exists())

    def test_dhcp_same_lease_renewal_preserves_live_routes(self):
        put(self.run_dir / "private/interface", "eth0\n")
        opts = dict(interface="eth0", ip="10.0.2.15", subnet="255.255.255.0", router="10.0.2.2")
        first = self.run_script("dhcp-hook", ["bound"], **opts)
        self.assertEqual(first.returncode, 0, first.stderr)
        marker = self.run_dir / "private/leased"
        self.assertEqual(marker.read_text(), "10.0.2.15/24 10.0.2.2\n")
        inode = marker.stat().st_ino
        trace = self.bootlog.read_text()
        renew = self.run_script("dhcp-hook", ["renew"], **opts)
        self.assertEqual(renew.returncode, 0, renew.stderr)
        self.assertEqual(self.bootlog.read_text(), trace)  # no ip commands
        self.assertEqual(marker.stat().st_ino, inode)  # no lease transition
        changed = self.run_script("dhcp-hook", ["renew"], **dict(opts, router="10.0.2.3"))
        self.assertEqual(changed.returncode, 0, changed.stderr)
        self.assertIn("IP -4 route replace default via 10.0.2.3 dev eth0", self.bootlog.read_text()[len(trace):])
        self.assertEqual(marker.read_text(), "10.0.2.15/24 10.0.2.3\n")

    def run_reseed_poll(self, steps):
        # Execute the production poll and reload functions, not a duplicate
        # implementation. Substitute only the external process/file boundary.
        source = (CONFIG / "net-init").read_text()
        start = source.index("reload_i2p_seed() {")
        end = source.index('\nwhile kill -0 "$dhcp"', start)
        functions = source[start:end].replace("/run/plausible-i2p", str(self.root / "i2p"))
        functions = functions.replace("/proc/uptime", str(self.root / "uptime"))
        private = self.run_dir / "private"
        put(private / "i2p.log", "normal startup\n")
        put(self.root / "i2p/netDb/routerInfo-test.dat", "volatile")
        put(self.root / "i2p/router.keys", "identity")
        put(self.root / "uptime", "1000.0 100.0\n")
        put(self.bin / "python3", '#!/bin/sh\necho FETCH >> "$TEST_LOG"\nexit 0\n', 0o755)
        setup = f'''set -eu
PATH="{self.bin}:/usr/bin:/bin"
private="{private}"
state="{self.run_dir}"
conf="{self.conf}"
want_i2p=1
reseed_pid=
reseed_manual=0
reseed_requested=0
reseed_refreshed=0
reseed_finished=
reseed_reload_pending=0
i2p_pid=$$
tor_ready=0
status() {{ printf '%s %s\n' "$1" "$2" >> "$TEST_LOG"; }}
stop_router() {{ printf 'STOP %s\n' "$1" >> "$TEST_LOG"; i2p_pid=; }}
complete_refresh() {{ (exit "$1") & reseed_pid=$!; sleep 0.05; poll_reseed; }}
'''
        result = subprocess.run(["sh", "-s"], input=setup + functions + "\n" + steps,
                                text=True, capture_output=True, timeout=5, env=self.env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "i2p/router.keys").read_text(), "identity")
        return self.bootlog.read_text()

    def test_auto_refresh_retains_healthy_i2p_but_recovers_failed_bootstrap(self):
        trace = self.run_reseed_poll('''
complete_refresh 0
[ "$reseed_refreshed" = 1 ]
[ -n "$i2p_pid" ]
[ "$reseed_reload_pending" = 1 ]
# The old process may finish its initial local seed load after refresh.
printf 'Reseed: Failed to reseed from %s/reseed.su3\n' "$state" > "$private/i2p.log"
poll_reseed
[ -z "$i2p_pid" ]
[ "$reseed_reload_pending" = 0 ]
poll_reseed
''')
        self.assertEqual(trace.count("STOP i2p"), 1)
        self.assertLess(trace.index("reseed refreshed"), trace.index("STOP i2p"))
        self.assertFalse((self.root / "i2p/netDb").exists())

    def test_manual_refresh_failure_retains_db_and_auto_failure_retries(self):
        trace = self.run_reseed_poll('''
reseed_manual=1
complete_refresh 1
[ "$reseed_refreshed" = 0 ]
[ -n "$i2p_pid" ]
# Cooldown uses monotonic uptime, not wall clock or an immediate retry.
tor_ready=1
poll_reseed
[ -z "$reseed_pid" ]
printf '1300.0 100.0\n' > "${state%/state}/uptime"
poll_reseed
[ -n "$reseed_pid" ]
sleep 0.05
poll_reseed
[ "$reseed_refreshed" = 1 ]
''')
        self.assertIn("reseed failed", trace)
        self.assertIn("reseed cooldown", trace)
        self.assertEqual(trace.count("FETCH"), 1)
        self.assertNotIn("STOP i2p", trace)
        self.assertTrue((self.root / "i2p/netDb/routerInfo-test.dat").is_file())

    def test_manual_verified_refresh_restarts_i2p_once(self):
        trace = self.run_reseed_poll('''
reseed_manual=1
complete_refresh 0
[ "$reseed_refreshed" = 1 ]
[ -z "$i2p_pid" ]
poll_reseed
''')
        self.assertEqual(trace.count("STOP i2p"), 1)
        self.assertFalse((self.root / "i2p/netDb").exists())

    def test_proxy_ports_and_no_admin_exceptions(self):
        nft = (CONFIG / "firewall.nft").read_text()
        self.assertEqual(nft.count("policy drop;"), 3)
        self.assertNotIn("meta skuid 1000", nft)
        self.assertIn("{ 1103, 1105 } tcp dport 9050", nft)
        self.assertNotIn("reseed_dns", nft)
        self.assertIn("1104 tcp dport 4444", nft)
        for port in (7070, 9151, 9051, 4447, 7656):
            self.assertNotIn(str(port), nft)
        tor = (CONFIG / "torrc").read_text()
        self.assertIn("SocksPort 127.0.0.1:9050 ", tor)
        self.assertIn("ControlPort 0", tor)
        self.assertIn("DNSPort 0", tor)
        self.assertIn("TransPort 0", tor)
        i2p = configparser.ConfigParser()
        i2p.read_string("[global]\n" + (CONFIG / "i2pd.conf").read_text())
        self.assertEqual(i2p["httpproxy"]["address"], "127.0.0.1")
        self.assertEqual(i2p["httpproxy"]["port"], "4444")
        self.assertEqual(i2p["httpproxy"]["outproxy"], "")
        self.assertTrue(i2p["reseed"].getboolean("verify"))
        self.assertEqual(i2p["reseed"]["file"], "/run/plausible-privacy/reseed.su3")
        self.assertEqual(i2p["reseed"]["urls"], "")
        self.assertEqual(i2p["reseed"]["yggurls"], "")
        for channel in ("http", "socksproxy", "sam", "bob", "i2cp", "i2pcontrol", "upnp"):
            self.assertFalse(i2p[channel].getboolean("enabled"))

    def test_router_manager_accepts_only_bounded_typed_commands(self):
        path = CONFIG / "router-control.py"
        spec = importlib.util.spec_from_file_location("router_control", path)
        router = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(router)

        class Client:
            def __init__(self, data, uid=1000):
                self.data, self.uid = data, uid
            def recv(self, length):
                block, self.data = self.data[:length], self.data[length:]
                return block
            def getsockopt(self, *parameters):
                return struct.pack("3i", 1, self.uid, 1000)
        self.assertEqual(router.peer_uid(Client(b"")), 1000)
        self.assertNotEqual(router.peer_uid(Client(b"", uid=1103)), router.DESKTOP_UID)
        self.assertEqual(router.REQUESTS.get(router.request_bytes(Client(b"restart tor\n"))),
                         ("tor", "restart"))
        for bad in (b"stop tor", b"restart tor\nrestart i2p\n",
                    b"start ../x\n", b"start tor; sh\n", b"start tor\x00\n"):
            self.assertNotIn(router.request_bytes(Client(bad)), router.REQUESTS)
        router.PRIVATE = self.run_dir / "private"
        router.PRIVATE.mkdir(parents=True)
        router.queue_action("i2p", "stop")
        router.queue_action("i2p", "restart")
        self.assertEqual((router.PRIVATE / "i2p.control").read_text(), "restart\n")
        with self.assertRaises(ValueError):
            router.queue_action("../other", "restart")

if __name__ == "__main__":
    unittest.main()

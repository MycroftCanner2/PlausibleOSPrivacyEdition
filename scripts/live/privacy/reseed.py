#!/usr/bin/python3
"""Verify and refresh I2P SU3 seeds; networking is only via the Tor SOCKS port."""
import hashlib
import hmac
import io
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import sys
import tempfile
import time
import zipfile

CONFIG = Path("/etc/plausible-privacy")
STATE = Path("/run/plausible-privacy")
CERTS = Path("/usr/share/i2pd/certificates/reseed")
BUNDLED = CONFIG / "i2pseeds.su3"
BUILD_SEED = CONFIG / "build-seed.su3"
BUNDLED_SHA256 = "ba0ab819b162cac4394d3c3175a6363fa791bc135fbe6726eb52878f07347fe9"
MAX_BYTES = 10 * 1024 * 1024
MAX_AGE = 7 * 24 * 3600
ROUTER_FUTURE_SKEW = 120  # i2pd NetDb expiration threshold
TOR = "127.0.0.1:9050"
UID = 1105
SOURCES = (
    ("https://reseed.stormycloud.org/i2pseeds.su3", ("admin@stormycloud.org", "idk@stormycloud.org")),
    ("https://reseed2.i2p.net/i2pseeds.su3", ("echelon3@mail.i2p",)),
    ("https://reseed.onion.im/i2pseeds.su3", ("lazygravy@mail.i2p",)),
    ("https://reseed-fr.i2pd.xyz/i2pseeds.su3", ("r4sas-reseed@mail.i2p",)),
    ("https://www2.mk16.de/i2pseeds.su3", ("i2p-reseed@mk16.de",)),
)


class BadSeed(ValueError):
    pass


def read_seed(path):
    with path.open("rb") as stream:
        data = stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise BadSeed("SU3 exceeds configured size limit")
    return data


def verify_signature(body, signature, signer, certs):
    cert = certs / (signer.replace("@", "_at_") + ".crt")
    # SU3 type 6 signs the raw SHA-512 digest with RSA PKCS#1 v1.5 padding.
    # OpenSSL checks the key/signature/padding; the Python boundary only checks
    # that the recovered digest equals the digest of these exact signed bytes.
    pubkey = subprocess.check_output(
        ["/usr/bin/openssl", "x509", "-in", str(cert), "-noout", "-pubkey"],
        stderr=subprocess.DEVNULL, timeout=5,
    )
    subprocess.run(
        ["/usr/bin/openssl", "x509", "-in", str(cert), "-noout", "-checkend", "0"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5, check=True,
    )
    with tempfile.TemporaryDirectory(prefix="plausible-su3-") as work:
        key = Path(work) / "pubkey.pem"
        key.write_bytes(pubkey)
        recovered = subprocess.check_output(
            ["/usr/bin/openssl", "pkeyutl", "-verifyrecover", "-pubin", "-inkey",
             str(key), "-pkeyopt", "rsa_padding_mode:pkcs1"],
            input=signature, stderr=subprocess.DEVNULL, timeout=5,
        )
    if not hmac.compare_digest(recovered, hashlib.sha512(body).digest()):
        raise BadSeed("SU3 signature mismatch")


def verify_seed(data, signers, *, certs=CERTS, allow_old=False, now=None,
                max_age=MAX_AGE, require_recent_routers=False):
    if not 40 <= len(data) <= MAX_BYTES or data[:6] != b"I2Psu3" or data[7] != 0:
        raise BadSeed("invalid SU3 header")
    sig_type, sig_size = struct.unpack_from(">HH", data, 8)
    version_size, signer_size = data[13], data[15]
    content_size = struct.unpack_from(">Q", data, 16)[0]
    start = 40 + version_size + signer_size
    end = start + content_size
    if ((sig_type, sig_size, data[25], data[27]) != (6, 512, 0, 3)
            or version_size < 16 or signer_size == 0
            or end + sig_size != len(data) or data[start:start + 4] != b"PK\x03\x04"):
        raise BadSeed("invalid SU3 reseed type or bounds")
    try:
        version = data[40:40 + version_size].rstrip(b"\0").decode("ascii")
        signer = data[40 + version_size:start].decode("ascii")
    except UnicodeError as exc:
        raise BadSeed("non-ASCII SU3 fields") from exc
    if (not re.fullmatch(r"[0-9]{1,12}", version)
            or not re.fullmatch(r"[A-Za-z0-9._-]+@[A-Za-z0-9.-]+", signer)
            or signer not in signers):
        raise BadSeed("unapproved SU3 signer or version")
    ts = int(version)
    now = time.time() if now is None else now
    max_future = ROUTER_FUTURE_SKEW if require_recent_routers else 24 * 3600
    if ts >= now + max_future or (now - ts > max_age and not allow_old):
        raise BadSeed("SU3 timestamp is outside the allowed window")
    verify_signature(data[:end], data[end:], signer, certs)
    try:
        with zipfile.ZipFile(io.BytesIO(data[start:end])) as archive:
            entries = archive.infolist()
            names = {item.filename for item in entries}
            if (not 20 <= len(entries) <= 1024 or len(names) != len(entries)
                    or any(not re.fullmatch(r"routerInfo-[A-Za-z0-9_~+=-]+\.dat", item.filename)
                           or not 1 <= item.file_size <= 65536 for item in entries)
                    or sum(item.file_size for item in entries) > 16 * 1024 * 1024
                    or archive.testzip() is not None):
                raise BadSeed("SU3 has invalid RouterInfo zip entries")
            if require_recent_routers:
                # RouterIdentity = fixed 384-byte key fields, a 3-byte
                # certificate header and certificate payload. Its following
                # eight bytes are the signed RouterInfo publication time.
                # A fresh SU3 wrapper around obsolete routers is not a
                # usable bootstrap; i2pd rejects a majority >270h old.
                recent = 0
                for item in entries:
                    info = archive.read(item)
                    if len(info) < 395:
                        raise BadSeed("truncated RouterInfo identity")
                    offset = 387 + struct.unpack_from(">H", info, 385)[0]
                    if offset + 8 > len(info):
                        raise BadSeed("invalid RouterInfo certificate length")
                    published = struct.unpack_from(">Q", info, offset)[0] / 1000
                    if now - max_age <= published < now + ROUTER_FUTURE_SKEW:
                        recent += 1
                if recent <= len(entries) // 2:
                    raise BadSeed("too few recent RouterInfos for bootstrap")
    except (zipfile.BadZipFile, RuntimeError, NotImplementedError) as exc:
        raise BadSeed("SU3 RouterInfo zip is malformed") from exc
    return ts


def verify_fresh_seed(data, signers, *, certs=CERTS, now=None):
    return verify_seed(data, signers, certs=certs, now=now,
                       max_age=MAX_AGE, require_recent_routers=True)


def active_path():
    return STATE / "reseed.su3"


def publish(data):
    # Directory and file names are fixed and controlled by live-session root.
    fd, name = tempfile.mkstemp(prefix=".su3-", dir=STATE)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            os.fchmod(stream.fileno(), 0o644)
        os.replace(name, active_path())
    finally:
        Path(name).unlink(missing_ok=True)


def verify_bundle(path, certs=CERTS):
    data = read_seed(path)
    if not hmac.compare_digest(hashlib.sha256(data).hexdigest(), BUNDLED_SHA256):
        raise BadSeed("bundled seed digest mismatch")
    stamp = verify_seed(data, ("echelon3@mail.i2p",), certs=certs, allow_old=True)
    return data, stamp


def bundled():
    if active_path().is_file():
        return
    # The optional build-host download is independent of the pinned seed.
    # Authenticate it again against installed signer certificates at every
    # boot. An expired/missing/invalid candidate never replaces the fallback.
    try:
        data = read_seed(BUILD_SEED)
        verify_fresh_seed(data, tuple(signer for _, names in SOURCES for signer in names), certs=CERTS)
    except (BadSeed, OSError, subprocess.SubprocessError):
        print("No recent authenticated build seed; using the pinned bundle.")
    else:
        publish(data)
        print("Using a recent authenticated build seed.")
        return
    data, stamp = verify_bundle(BUNDLED)
    publish(data)
    if time.time() - stamp > MAX_AGE:
        print("Using a signed older bootstrap bundle until a fresh Tor download is available.")


def download(url):
    cmd = [
        "/usr/bin/setpriv", f"--reuid={UID}", f"--regid={UID}", "--clear-groups",
        "--no-new-privs", "--bounding-set=-all", "--inh-caps=-all", "--ambient-caps=-all",
        "/usr/bin/curl", "-q", "--fail", "--silent", "--show-error",
        "--proto", "=https", "--proto-redir", "=https", "--http1.1", "--tlsv1.2",
        "--socks5-hostname", TOR, "--noproxy", "", "--connect-timeout", "8",
        "--max-time", "16", "--max-filesize", str(MAX_BYTES), "--", url,
    ]
    with tempfile.TemporaryFile() as output:
        subprocess.run(
            cmd, stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.DEVNULL,
            env={"PATH": "/usr/bin:/bin", "LC_ALL": "C", "HOME": "/nonexistent"},
            close_fds=True, check=True, timeout=18,
        )
        output.seek(0)
        data = output.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise BadSeed("download exceeds size limit")
    return data


def refresh():
    current = active_path()
    current_stamp = 0
    if current.is_file():
        data = read_seed(current)
        # The root-private updater is the only writer. This is just an
        # anti-rollback threshold, not a substitute for verifying a new seed.
        size = data[13]
        current_stamp = int(data[40:40 + size].rstrip(b"\0"))
    for url, signers in SOURCES:
        try:
            data = download(url)
            stamp = verify_fresh_seed(data, signers, certs=CERTS)
            if stamp < current_stamp:
                raise BadSeed("download is older than the current seed")
            publish(data)
            return
        except (BadSeed, OSError, subprocess.SubprocessError):
            continue
    raise BadSeed("no fresh verified SU3 from the Tor-only sources")


def main():
    if len(sys.argv) == 4 and sys.argv[1] == "verify-bundle":
        # Builder check: use the target package's certificates without routing,
        # writing into the live root, or depending on a running daemon.
        verify_bundle(Path(sys.argv[2]), Path(sys.argv[3]))
        return
    directory = STATE.lstat()
    if (os.geteuid() != 0 or directory.st_uid != 0 or not stat.S_ISDIR(directory.st_mode)
            or directory.st_mode & 0o022 or (STATE / "firewall-ready").read_text() != "ready\n"):
        raise BadSeed("the live default-deny firewall is required")
    os.umask(0o077)
    if sys.argv[1:] == ["bundled"]:
        bundled()
    elif sys.argv[1:] == ["refresh"]:
        refresh()
    else:
        raise BadSeed("expected bundled or refresh")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        print(f"Reseed: {exc}", file=sys.stderr)
        sys.exit(1)

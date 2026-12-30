#!/usr/bin/python3
"""Optional build-only HTTPS prefetch; never install this downloader in the ISO."""
import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

# Use the exact verifier shipped to the live image, including certificate
# trust, SU3 signatures, size bounds, and RouterInfo freshness checks.
reseed = runpy.run_path(Path(__file__).with_name("reseed.py"))
SOURCES = reseed["SOURCES"]
MAX_BYTES = reseed["MAX_BYTES"]
BadSeed = reseed["BadSeed"]
read_seed = reseed["read_seed"]
verify_fresh_seed = reseed["verify_fresh_seed"]


def download(url):
    with tempfile.TemporaryDirectory(prefix="plausible-build-seed-") as directory:
        candidate = Path(directory) / "candidate.su3"
        # Honor the builder's configured HTTPS proxy/CA, exactly as for
        # package downloads. Do not inherit arbitrary user options or rc.
        environment = {"PATH": "/usr/bin:/bin", "LC_ALL": "C", "HOME": "/nonexistent"}
        for key in ("https_proxy", "HTTPS_PROXY", "http_proxy", "HTTP_PROXY",
                    "all_proxy", "ALL_PROXY", "no_proxy", "NO_PROXY",
                    "SSL_CERT_FILE", "SSL_CERT_DIR", "CURL_CA_BUNDLE"):
            if key in os.environ:
                environment[key] = os.environ[key]
        result = subprocess.run(
            ["/usr/bin/curl", "-q", "--fail", "--silent", "--show-error",
             "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "0",
             "--tlsv1.2", "--connect-timeout", "8", "--max-time", "16",
             "--max-filesize", str(MAX_BYTES), "--output", str(candidate),
             "--write-out", "%{http_code}", "--", url],
            stdin=subprocess.DEVNULL, capture_output=True, text=True,
            env=environment,
            timeout=18, check=True,
        )
        if result.stdout != "200":
            raise BadSeed("build reseed response was not HTTPS 200")
        return read_seed(candidate)


def prefetch(certs, destination):
    for url, signers in SOURCES:
        try:
            data = download(url)
            stamp = verify_fresh_seed(data, signers, certs=certs)
        except (BadSeed, OSError, subprocess.SubprocessError):
            continue
        fd, name = tempfile.mkstemp(prefix=".build-seed-", dir=destination.parent)
        try:
            with os.fdopen(fd, "wb") as stream:
                stream.write(data)
                os.fchmod(stream.fileno(), 0o644)
            os.replace(name, destination)
        finally:
            Path(name).unlink(missing_ok=True)
        print(f"Authenticated build seed: {stamp}, SHA256 {hashlib.sha256(data).hexdigest()}")
        return True
    return False


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: fetch-i2p-build-seed.py CERTS DESTINATION")
    if not prefetch(Path(sys.argv[1]), Path(sys.argv[2])):
        sys.exit("No fresh signed build seed available")

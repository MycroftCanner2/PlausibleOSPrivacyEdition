#!/usr/bin/python3
"""Accept fixed desktop router requests; never interpret a request as a command."""
import os
from pathlib import Path
import socket
import stat
import struct
import tempfile

DIRECTORY = Path("/run/plausible-privacy")
SOCKET = DIRECTORY / "router-control.sock"
PRIVATE = DIRECTORY / "private"
DESKTOP_UID = 1000
REQUESTS = {
    f"{action} {service}\n".encode("ascii"): (service, action)
    for action in ("start", "stop", "restart")
    for service in ("tor", "i2p")
}
REQUESTS[b"reseed i2p\n"] = ("i2p", "reseed")
MAX_REQUEST = max(map(len, REQUESTS))


def request_bytes(client):
    data = bytearray()
    while len(data) <= MAX_REQUEST:
        part = client.recv(MAX_REQUEST + 1 - len(data))
        if not part:
            return bytes(data)
        data.extend(part)
    return b""


def queue_action(service, action):
    if (service, action) not in REQUESTS.values():
        raise ValueError("Unrecognized router control action.")
    fd, pending = tempfile.mkstemp(prefix=".control-", dir=PRIVATE)
    try:
        with os.fdopen(fd, "w", encoding="ascii") as stream:
            stream.write(action + "\n")
        os.replace(pending, PRIVATE / (service + ".control"))
    finally:
        Path(pending).unlink(missing_ok=True)


def peer_uid(client):
    creds = client.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
    return struct.unpack("3i", creds)[1]


def serve():
    root = PRIVATE.lstat()
    marker = (DIRECTORY / "firewall-ready").lstat()
    if (os.geteuid() != 0 or root.st_uid != 0 or not stat.S_ISDIR(root.st_mode)
            or root.st_mode & 0o022 or marker.st_uid != 0
            or not stat.S_ISREG(marker.st_mode) or marker.st_mode & 0o022):
        raise SystemExit("Router control requires the live firewall and a root-owned directory.")
    if (DIRECTORY / "firewall-ready").read_text(encoding="ascii") != "ready\n":
        raise SystemExit("Router control requires the live firewall.")
    os.umask(0o077)
    SOCKET.unlink(missing_ok=True)
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as server:
        server.bind(str(SOCKET))
        os.chown(SOCKET, 0, DESKTOP_UID)
        os.chmod(SOCKET, 0o660)
        server.listen(6)
        while True:
            client, _ = server.accept()
            with client:
                client.settimeout(0.25)
                try:
                    selected = REQUESTS.get(request_bytes(client)) if peer_uid(client) == DESKTOP_UID else None
                    if selected is None:
                        client.sendall(b"denied\n")
                        continue
                    queue_action(*selected)
                    client.sendall(b"queued\n")
                except OSError:
                    # The desktop disappearing or misbehaving cannot stop the
                    # firewall or change which processes may reach the network.
                    continue

if __name__ == "__main__":
    serve()

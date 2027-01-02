"""Public Codex pilot: restricted HTTPS CONNECT proxy and namespace bridge.

The outside process accepts only a Unix socket; the inside bridge exposes it
on isolated loopback. The proxy only connects to public addresses for an
explicit service hostname and TCP port. TLS remains end-to-end in Codex.
"""
import ipaddress
import os
from pathlib import Path
import select
import socket
import sys
import threading
import time

ALLOWED = frozenset({"chatgpt.com"})
HEADER_LIMIT = 8192
LIFETIME = 600


def destination(header):
    if len(header) > HEADER_LIMIT or not header.endswith(b"\r\n\r\n"):
        raise ValueError("invalid proxy request")
    first = header.split(b"\r\n", 1)[0].decode("ascii")
    parts = first.split(" ")
    if len(parts) != 3 or parts[0] != "CONNECT" or parts[2] not in ("HTTP/1.0", "HTTP/1.1"):
        raise ValueError("CONNECT required")
    host, colon, port = parts[1].rpartition(":")
    if not colon or host.lower() not in ALLOWED or port != "443":
        raise ValueError("destination denied")
    return host.lower(), 443


def public_address(raw):
    ip = ipaddress.ip_address(raw.split("%", 1)[0])
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    return ip.is_global and not (ip.is_multicast or ip.is_reserved or ip.is_unspecified)


def relay(a, b):
    deadline = time.monotonic() + LIFETIME
    while time.monotonic() < deadline:
        readable, _, _ = select.select([a, b], [], [], min(30, deadline - time.monotonic()))
        for source in readable:
            chunk = source.recv(65536)
            if not chunk:
                return
            (b if source is a else a).sendall(chunk)


def outside_connection(client):
    with client:
        client.settimeout(10)
        try:
            request = bytearray()
            # Read just the header: never consume the first bytes of TLS.
            while not request.endswith(b"\r\n\r\n") and len(request) <= HEADER_LIMIT:
                part = client.recv(1)
                if not part:
                    return
                request.extend(part)
            host, port = destination(bytes(request))
            addresses = socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)
            # Fail closed if resolution contains a local or non-public address.
            if not addresses or any(not public_address(entry[4][0]) for entry in addresses):
                raise ValueError("non-public address")
            remote = None
            for family, kind, proto, _, address in addresses:
                candidate = socket.socket(family, kind, proto)
                candidate.settimeout(10)
                try:
                    candidate.connect(address)
                    remote = candidate
                    break
                except OSError:
                    candidate.close()
            if remote is None:
                raise OSError("service unavailable")
            with remote:
                client.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                client.settimeout(None)
                remote.settimeout(None)
                relay(client, remote)
        except (OSError, ValueError, UnicodeError):
            try:
                client.sendall(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n")
            except OSError:
                pass


def bridge_connection(client, target):
    with client, socket.socket(socket.AF_UNIX) as upstream:
        try:
            upstream.connect(target)
            relay(client, upstream)
        except OSError:
            return


def serve(sock, handler, *args):
    sock.listen(16)
    sock.settimeout(1)
    deadline = time.monotonic() + LIFETIME
    while time.monotonic() < deadline:
        try:
            client, _ = sock.accept()
        except TimeoutError:
            continue
        threading.Thread(target=handler, args=(client, *args), daemon=True).start()


def main():
    if len(sys.argv) != 3:
        raise SystemExit("expected outside/bridge and socket path")
    mode, path = sys.argv[1:]
    if mode == "outside":
        os.umask(0o077)
        with socket.socket(socket.AF_UNIX) as server:
            server.bind(path)
            serve(server, outside_connection)
    elif mode == "bridge":
        with socket.socket(socket.AF_INET) as server:
            server.bind(("127.0.0.1", 18736))
            serve(server, bridge_connection, path)
    else:
        raise SystemExit("invalid proxy mode")


if __name__ == "__main__":
    main()

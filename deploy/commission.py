#!/usr/bin/env python3
"""Temporary E-Ink setup frames for a dedicated, display-only Home appliance.

Run as the appliance service user with access to the wpa_supplicant control
socket. Point --screen at a private runtime file watched by the panel driver.
No credentials go to the dashboard or a web server.
"""

import argparse
import ipaddress
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time


def command(*argv, data=None):
    result = subprocess.run(argv, input=data, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            text=True, timeout=10, check=True)
    return result.stdout.strip()


def replace(path, svg):
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as output:
        output.write(svg)
        name = output.name
    os.replace(name, path)


def provision(interface, screen, binary, timeout=180):
    def wifi(*args):
        result = command("wpa_cli", "-i", interface, *args)
        if not result or result.startswith(("FAIL", "UNKNOWN")):
            raise RuntimeError("Wi-Fi Easy Connect unavailable")
        return result

    def address():
        status = dict(line.split("=", 1) for line in wifi("status").splitlines() if "=" in line)
        if status.get("wpa_state") == "COMPLETED" and status.get("ip_address"):
            ip = ipaddress.IPv4Address(status["ip_address"])
            if ip.is_private and not ip.is_link_local and not ip.is_loopback:
                return str(ip)
        return None

    current = address()
    if current:
        return current
    if len(wifi("list_networks").splitlines()) > 1:
        raise RuntimeError("Saved network unavailable. Waiting for reconnection.")
    mac = Path("/sys/class/net", interface, "address").read_text().strip().replace(":", "")
    if len(mac) != 12 or not all(c in "0123456789abcdef" for c in mac):
        raise ValueError("Bad adapter address")
    bootstrap = wifi("dpp_bootstrap_gen", "type=qrcode", "chan=81/1", "mac=" + mac)
    if not bootstrap.isdecimal():
        raise RuntimeError("Missing bootstrap ID")
    try:
        uri = wifi("dpp_bootstrap_get_uri", bootstrap)
        frame = command(binary, "wifi-screen", data=uri)
        wifi("set", "dpp_config_processing", "2")
        wifi("dpp_listen", "2412", "role=enrollee")
        replace(screen, frame)
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            current = address()
            if current:
                wifi("save_config")
                return current
            time.sleep(2)
        raise TimeoutError("Network setup expired")
    finally:
        screen.unlink(missing_ok=True)
        try:
            wifi("dpp_stop_listen")
        finally:
            wifi("dpp_bootstrap_remove", bootstrap)


def claimed(data):
    with sqlite3.connect((data / "heim.sqlite").resolve().as_uri() + "?mode=ro", uri=True) as db:
        row = db.execute("SELECT owner IS NOT NULL FROM home WHERE id=1").fetchone()
        if not row:
            raise RuntimeError("Start a scoped home first")
        return bool(row[0])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--data-dir", type=Path, default=Path("/var/lib/heim"))
    parser.add_argument("--interface", default="wlan0")
    parser.add_argument("--screen", type=Path, required=True)
    parser.add_argument("--binary", default="/usr/local/bin/heim")
    parser.add_argument("--port", type=int, default=43517)
    args = parser.parse_args()
    os.umask(0o077)
    if not args.interface.isalnum() or args.screen.suffix != ".svg":
        parser.error("Invalid interface or frame")
    args.screen.unlink(missing_ok=True)
    if claimed(args.data_dir):
        return
    ip = provision(args.interface, args.screen, args.binary)
    if claimed(args.data_dir):
        return
    frame = command(args.binary, "setup", "--data-dir", str(args.data_dir),
                    "--address", f"{ip}:{args.port}", "--svg")
    try:
        replace(args.screen, frame)
        end = time.monotonic() + 300
        while time.monotonic() < end and not claimed(args.data_dir):
            time.sleep(2)
    finally:
        args.screen.unlink(missing_ok=True)


if __name__ == "__main__":
    main()

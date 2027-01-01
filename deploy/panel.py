"""Optional local handoff from Heim to a separate, unprivileged display process."""

import argparse
import json
import os
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

FIELDS = ("schema_version", "total_bytes", "quota_bytes", "authorized_peers",
          "envelope_count", "blob_count")
MAX_BYTES = 4096
MAX_AGE = 15 * 60


def parse(raw, *, stamped=False):
    if len(raw) > MAX_BYTES:
        raise ValueError("Oversized status")
    data = json.loads(raw)
    keys = FIELDS + (("observed_at",) if stamped else ())
    if not isinstance(data, dict) or data.get("schema_version") != 1:
        raise ValueError("Unsupported status")
    if any(type(data.get(k)) is not int or not 0 <= data[k] < 2**64 for k in keys):
        raise ValueError("Invalid aggregate")
    return {k: data[k] for k in keys}


def collect(raw, directory, now):
    """Only pass explicitly selected integers across the service boundary."""
    snapshot = parse(raw)
    snapshot["observed_at"] = now
    with tempfile.NamedTemporaryFile(dir=directory, mode="w", delete=False) as out:
        path = Path(out.name)
        try:
            json.dump(snapshot, out)
            out.write("\n")
            out.flush()
            os.fchmod(out.fileno(), 0o640)
            os.replace(path, directory / "status.json")
        finally:
            path.unlink(missing_ok=True)


def reading(directory, now):
    try:
        with (directory / "status.json").open("rb") as src:
            data = parse(src.read(MAX_BYTES + 1), stamped=True)
        stamp = data["observed_at"]
        if stamp <= 0 or stamp > now:
            raise ValueError("Unknown observation time")
        if now - stamp >= MAX_AGE:
            return "Reading overdue", data
        if data["total_bytes"] >= data["quota_bytes"]:
            return "Quota reached", data
        return "Storage snapshot", data
    except (OSError, ValueError, RecursionError):
        return "No reading", None


def size(value):
    for unit in ("B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"):
        if value < 1024:
            amount = f"{value:.1f}".removesuffix(".0")
            return f"{amount} {unit}"
        value /= 1024


def count(value):
    return f"{value:,}" if value < 1_000_000_000 else "1B+"


def render(state, data, *, dark=False, counts=True):
    """Render a single monochrome frame. The driver controls refresh and rotation."""
    from PIL import Image, ImageDraw, ImageFont

    paper, ink = (0, 255) if dark else (255, 0)
    image = Image.new("1", (400, 300), paper)
    draw = ImageDraw.Draw(image)
    draw.fontmode = "1"

    def label(x, y, text, px, *, right=False, bold=False, width=360):
        font = ImageFont.truetype("DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf", px)
        while font.getlength(text) > width:
            px -= 1
            font = font.font_variant(size=px)
        draw.text((x, y), text, font=font, fill=ink, anchor="rm" if right else "lm")

    draw.rounded_rectangle((20, 16, 49, 45), radius=6, outline=ink, width=2)
    draw.line([(25, 30), (35, 22), (44, 30)], fill=ink, width=2)
    draw.line([(28, 28), (28, 39), (41, 39), (41, 28)], fill=ink, width=2)
    draw.ellipse((33, 31, 36, 34), fill=ink)
    label(59, 30, "Heim", 23, bold=True)
    label(380, 30, state, 18, right=True, bold=state != "Storage snapshot")
    draw.line((20, 59, 379, 59), fill=ink)
    stamp = "Unavailable"
    if data is None:
        label(20, 132, "Storage unavailable", 29, bold=True)
        label(20, 175, "Check the local status collector.", 19)
    else:
        total, quota = data["total_bytes"], data["quota_bytes"]
        stamp = datetime.fromtimestamp(data["observed_at"], timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
        y = 100 if counts else 135
        label(20, y, size(total), 42, bold=True, width=204)
        label(380, y + 5, f"of {size(quota)}", 21, right=True, width=144)
        draw.rectangle((20, y + 32, 379, y + 46), outline=ink, width=2)
        fill = min(352, 352 * total // quota) if quota else 352
        if fill:
            draw.rectangle((24, y + 36, 23 + fill, y + 42), fill=ink)
        if counts:
            label(20, 182, "Authorized devices", 19)
            label(380, 182, count(data["authorized_peers"]), 19, right=True, bold=True)
            draw.line((20, 202, 379, 202), fill=ink)
            label(20, 223, "Stored records", 19)
            label(380, 223, count(data["envelope_count"] + data["blob_count"]), 19,
                  right=True, bold=True)
    draw.line((20, 249, 379, 249), fill=ink)
    label(20, 273, "Last reading", 16)
    label(380, 273, stamp, 16, right=True)
    return image


def dashboard(state, data, *, counts=True):
    """Render an offline browser snapshot from the same aggregate-only input."""
    page = Path(__file__).with_name("panel.html").read_text(encoding="utf-8")
    values = dict(STATE=state, CLASS="" if state == "Storage snapshot" else "warn",
                  HIDDEN="" if counts and data else "hidden", EPOCH="0",
                  WIDTH="0", USED="No reading", QUOTA="", FREE="Quota unavailable",
                  PEERS="", FILES="", RECORDS="", STAMP="Unavailable", PERCENT="",
                  MAXAGE=str(MAX_AGE))
    if data:
        total, quota = data["total_bytes"], data["quota_bytes"]
        percentage = min(100, 100 * total / quota) if quota else 100
        observed = datetime.fromtimestamp(data["observed_at"], timezone.utc)
        values.update(WIDTH=f"{percentage:.2f}", USED=size(total),
                      QUOTA=f"of {size(quota)}", FREE=f"{size(max(0, quota-total))} remaining",
                      STAMP=observed.strftime("%d %b %Y · %H:%M UTC"),
                      EPOCH=str(data["observed_at"]), PERCENT=f"{percentage:.0f}% of quota")
        if counts:
            values.update(PEERS=count(data["authorized_peers"]),
                          FILES=count(data["blob_count"]), RECORDS=count(data["envelope_count"]))
    for key, value in values.items():
        page = page.replace("@@" + key + "@@", value)
    return page


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    collect_cmd = commands.add_parser("collect", help="Read heim status --json from stdin")
    collect_cmd.add_argument("directory", type=Path)
    render_cmd = commands.add_parser("render", help="Write one 400 x 300, 1-bit PNG to stdout")
    render_cmd.add_argument("directory", type=Path)
    render_cmd.add_argument("--dark", action="store_true")
    render_cmd.add_argument("--hide-counts", action="store_true")
    page = commands.add_parser("dashboard", help="Write a self-contained HTML snapshot to stdout")
    page.add_argument("directory", type=Path)
    page.add_argument("--hide-counts", action="store_true")
    args = parser.parse_args()
    if args.command == "collect":
        try:
            raw = sys.stdin.buffer.read(MAX_BYTES + 1)
            collect(raw, args.directory, int(time.time()))
        except (ValueError, OSError, RecursionError):
            parser.error("No valid snapshot written. Check Heim status and directory permissions.")
    elif args.command == "dashboard":
        html = dashboard(*reading(args.directory, int(time.time())), counts=not args.hide_counts)
        sys.stdout.buffer.write(html.encode("utf-8"))
    else:
        frame = render(*reading(args.directory, int(time.time())),
                       dark=args.dark, counts=not args.hide_counts)
        frame.save(sys.stdout.buffer, format="PNG")


if __name__ == "__main__":
    main()

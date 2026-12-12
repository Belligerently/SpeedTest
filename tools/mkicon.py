#!/usr/bin/env python3
"""Speed Test's icon: a speedometer on a dark tile, its arc going from the
download colour to the upload colour.

    python3 tools/mkicon.py png  OUT.png SIZE   a PNG with rounded corners (aShop, README)
    python3 tools/mkicon.py text OUT.icon       the 1-bit Home Menu icon, 32 x 32
    python3 tools/mkicon.py embed APP.bin       put the 32 x 32 colour icon (AIC1) in the app

Drawn from shapes, 8 x 8 samples a pixel, so it stays smooth at any size.
AIC1 is AuroraOS's colour icon (docs/apps.md, "Colour icons and 3D banners"):
"AIC1", an animation byte, three zero bytes, then 32 x 32 RGB565,
little-endian, right after the app's code. The OS rounds its corners itself.
Needs only the Python standard library.
"""
import math
import struct
import sys
import zlib

BG_TOP = (40, 45, 56)
BG_BOT = (16, 18, 24)
EDGE = (64, 71, 88)
TRACK = (56, 62, 78)
DOWN = (88, 200, 222)
UP = (190, 140, 240)
NEEDLE = (236, 239, 245)
SS = 8  # samples per pixel, each way

# In units of the tile (0..1).
RADIUS = 0.22
CX, CY, R = 0.5, 0.56, 0.29
ARC_W = 0.095
START, SWEEP = 0.75 * math.pi, 1.5 * math.pi  # clockwise on screen, y down
FILL = 0.72
NEEDLE_LEN, NEEDLE_W, HUB = 0.25, 0.055, 0.065


def seg_dist(px, py, a, b):
    ax, ay = a
    bx, by = b
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    return math.hypot(px - ax - t * dx, py - ay - t * dy)


def in_round_rect(x, y, r):
    cx = min(max(x, r), 1 - r)
    cy = min(max(y, r), 1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


def arc_frac(x, y):
    """How far round the gauge (x, y) is, 0..1, or None outside its sweep."""
    a = (math.atan2(y - CY, x - CX) - START) % (2 * math.pi)
    return a / SWEEP if a <= SWEEP else None


def needle_tip():
    a = START + SWEEP * FILL
    return CX + math.cos(a) * NEEDLE_LEN, CY + math.sin(a) * NEEDLE_LEN


def sample(x, y, edge_w):
    """Colour of one point of the tile, and whether it is part of the gauge."""
    if not in_round_rect(x, y, RADIUS):
        return None, False
    col = mix(BG_TOP, BG_BOT, y)
    if not in_round_rect((x - 0.5) * (1 + 2 * edge_w) + 0.5, (y - 0.5) * (1 + 2 * edge_w) + 0.5, RADIUS):
        col = EDGE
    d_centre = math.hypot(x - CX, y - CY)
    f = arc_frac(x, y)
    # Round ends: the arc's band, plus a disc at each end.
    ends = [(CX + math.cos(START + SWEEP * t) * R, CY + math.sin(START + SWEEP * t) * R) for t in (0, 1)]
    on_band = f is not None and abs(d_centre - R) <= ARC_W / 2
    on_cap = any(math.hypot(x - ex, y - ey) <= ARC_W / 2 for ex, ey in ends)
    if on_band or on_cap:
        t = f if f is not None else (0.0 if math.hypot(x - ends[0][0], y - ends[0][1]) < 0.2 else 1.0)
        return (mix(DOWN, UP, t / FILL) if t <= FILL else TRACK), True
    if seg_dist(x, y, (CX, CY), needle_tip()) <= NEEDLE_W / 2 or d_centre <= HUB:
        return NEEDLE, True
    # A soft glow inside the lit part of the arc.
    if f is not None and f <= FILL and d_centre < R:
        g = max(0.0, 1 - (R - d_centre) / 0.12) ** 2 * 0.22
        col = mix(col, mix(DOWN, UP, f / FILL), g)
    return col, False


def render(size):
    """RGBA rows, size x size, and which pixels are mostly gauge."""
    edge_w = 1.0 / size
    rows, mask = [], []
    for py in range(size):
        row, mrow = [], []
        for px in range(size):
            acc = [0.0, 0.0, 0.0]
            n = fg = 0
            for sy in range(SS):
                for sx in range(SS):
                    c, on = sample((px + (sx + 0.5) / SS) / size, (py + (sy + 0.5) / SS) / size, edge_w)
                    if c:
                        n += 1
                        fg += on
                        for i in range(3):
                            acc[i] += c[i]
            a = n / (SS * SS)
            row.append(tuple(int(acc[i] / n + 0.5) for i in range(3)) + (int(a * 255 + 0.5),) if n else (0, 0, 0, 0))
            mrow.append(fg * 2 >= SS * SS)
        rows.append(row)
        mask.append(mrow)
    return rows, mask


def png(rows):
    size = len(rows)
    raw = b"".join(b"\0" + bytes(v for p in r for v in p) for r in rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def text_icon():
    """The 1-bit icon: the gauge lit, in a rounded frame like the SDK's."""
    _, mask = render(32)
    lines = ["; Speed Test: a speedometer"]
    for y in range(32):
        row = ""
        for x in range(32):
            frame = in_round_rect((x + 0.5) / 32, (y + 0.5) / 32, 0.2) and not in_round_rect(
                (x + 0.5 - 16) / 28 + 0.5, (y + 0.5 - 16) / 28 + 0.5, 0.2)
            row += "#" if mask[y][x] or frame else " "
        lines.append(row)
    return "\n".join(lines) + "\n"


def aic1():
    out = bytearray(b"AIC1\0\0\0\0")
    for r in render(32)[0]:
        for red, gr, bl, a in r:
            # The OS rounds the corners; fill them with the tile's own colour.
            if a < 255:
                k = a / 255
                red, gr, bl = (int(red * k + BG_BOT[0] * (1 - k)), int(gr * k + BG_BOT[1] * (1 - k)),
                               int(bl * k + BG_BOT[2] * (1 - k)))
            out += struct.pack("<H", ((red >> 3) << 11) | ((gr >> 2) << 5) | (bl >> 3))
    assert len(out) == 2056
    return bytes(out)


def embed(path):
    data = open(path, "rb").read()
    if data[:4] not in (b"AURC", b"AUR1", b"AOS1"):
        sys.exit(f"{path}: not an Aurora app")
    end = 36 + struct.unpack_from("<I", data, 8)[0]
    rest = data[end:]
    if rest[:4] == b"AIC1":
        rest = rest[2056:]
    open(path, "wb").write(data[:end] + aic1() + rest)
    print(f"Colour icon added to {path}")


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "png":
        open(sys.argv[2], "wb").write(png(render(int(sys.argv[3]))[0]))
    elif len(sys.argv) == 3 and sys.argv[1] == "text":
        open(sys.argv[2], "w").write(text_icon())
    elif len(sys.argv) == 3 and sys.argv[1] == "embed":
        embed(sys.argv[2])
    else:
        sys.exit(__doc__)

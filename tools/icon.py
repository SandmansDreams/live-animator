"""Draws the app's icon: a ball mid-bounce, with the frames before it showing through like an onion
skin. Run it again after changing it: python3 tools/icon.py"""

import pathlib
import struct
import zlib

SIZE = 512
# How many points are looked at across each pixel, for smooth edges.
FINE = 3
TOP, BOTTOM = (0x3A, 0x8C, 0xF5), (0x16, 0x4F, 0xB5)
# Where each ball is, how big it is and how solid. The last one is the frame that's showing.
BALLS = [(0.27, 0.62, 0.105, 0.28), (0.40, 0.42, 0.115, 0.5), (0.635, 0.365, 0.165, 1.0)]
GROUND = (0.22, 0.78, 0.735, 0.765)


def inside_tile(x, y):
    # A margin around it, as macOS icons have, and rounded corners.
    edge, r = 0.09, 0.19
    dx, dy = max(abs(x - 0.5) - (0.5 - edge - r), 0), max(abs(y - 0.5) - (0.5 - edge - r), 0)
    return dx * dx + dy * dy <= r * r


def color(x, y):
    if not inside_tile(x, y):
        return (0, 0, 0, 0)
    c = [a + (b - a) * y for a, b in zip(TOP, BOTTOM)]
    left, right, top, bottom = GROUND
    r = (bottom - top) / 2
    nearest = min(max(x, left + r), right - r)
    shapes = [(255, 0.55, (x - nearest) ** 2 + (y - top - r) ** 2 <= r * r)]
    shapes += [(255, solid, (x - bx) ** 2 + (y - by) ** 2 <= size * size) for bx, by, size, solid in BALLS]
    for white, solid, hit in shapes:
        if hit:
            c = [v + (white - v) * solid for v in c]
    return (*c, 255)


rows = bytearray()
for py in range(SIZE):
    rows.append(0)
    for px in range(SIZE):
        total = [0.0] * 4
        for n in range(FINE * FINE):
            c = color((px + (n % FINE + 0.5) / FINE) / SIZE, (py + (n // FINE + 0.5) / FINE) / SIZE)
            for i in range(3):
                total[i] += c[i] * c[3] / 255
            total[3] += c[3]
        solid = total[3] / 255
        rows += bytes(round(v / solid) if solid else 0 for v in total[:3]) + bytes([round(total[3] / FINE**2)])


def part(name, data):
    return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))


png = b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)) + part(b"IDAT", zlib.compress(bytes(rows), 9)) + part(b"IEND", b"")
to = pathlib.Path(__file__).resolve().parent.parent / "crates/app/assets/icon.png"
to.write_bytes(png)
print(f"{to}: {len(png)} bytes")

"""Draw src-tauri/icons/icon.png: a semiconductor chip on a gradient rounded square."""
import os
import struct
import zlib

N = 512
SS = 3  # samples per pixel and axis, for smooth edges


def rounded(x, y, left, top, right, bottom, r):
    if not (left <= x <= right and top <= y <= bottom):
        return False
    dx = max(left + r - x, 0, x - (right - r))
    dy = max(top + r - y, 0, y - (bottom - r))
    return dx * dx + dy * dy <= r * r


def pins(x, y):
    for centre in (196, 256, 316):
        if rounded(x, y, centre - 13, 74, centre + 13, 150, 12) or rounded(x, y, centre - 13, 362, centre + 13, 438, 12):
            return True
        if rounded(x, y, 74, centre - 13, 150, centre + 13, 12) or rounded(x, y, 362, centre - 13, 438, centre + 13, 12):
            return True
    return False


def bolt(x, y):
    points = [(274, 190), (216, 266), (251, 266), (238, 322), (298, 242), (262, 242)]
    hit = False
    for i in range(len(points)):
        (x1, y1), (x2, y2) = points[i], points[i - 1]
        if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
            hit = not hit
    return hit


def sample(x, y):
    if not rounded(x, y, 32, 32, 480, 480, 104):
        return (0, 0, 0, 0)
    t = (x + y) / (2 * N)
    background = (int(124 - 90 * t), int(92 + 120 * t), int(255 - 17 * t), 255)
    if rounded(x, y, 132, 132, 380, 380, 34):  # chip package
        if rounded(x, y, 176, 176, 336, 336, 18):  # die
            return (255, 255, 255, 255) if bolt(x, y) else (47, 55, 92, 255)
        if (x - 160) ** 2 + (y - 160) ** 2 <= 9 ** 2:  # pin-1 marker
            return (125, 211, 252, 255)
        return (19, 23, 41, 255)
    if pins(x, y):
        return (238, 242, 255, 255)
    return background


rows = []
for py in range(N):
    row = bytearray([0])
    for px in range(N):
        samples = [sample(px + (i + 0.5) / SS, py + (j + 0.5) / SS) for i in range(SS) for j in range(SS)]
        alpha = sum(s[3] for s in samples)
        colour = [sum(s[c] * s[3] for s in samples) // alpha if alpha else 0 for c in range(3)]
        row += bytes((*colour, alpha // len(samples)))
    rows.append(bytes(row))


def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))


png = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0))
       + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b""))
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri", "icons", "icon.png"), "wb") as handle:
    handle.write(png)

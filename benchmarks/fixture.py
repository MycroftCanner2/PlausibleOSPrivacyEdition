"""A deterministic, uncompressed, bottom-up VGA bitmap for both paint programs."""
import struct
from pathlib import Path

WIDTH, HEIGHT = 320, 200
COLORS = (0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080,
          0x008080, 0x808080, 0xc0c0c0, 0xff0000, 0x00ff00, 0xffff00,
          0x0000ff, 0xff00ff, 0x00ffff, 0xffffff)


def index(x, y):
    return ((x // 20) + 3 * (y // 20)) % 16


def bitmap():
    palette = b''.join(struct.pack('<I', rgb) for rgb in COLORS)
    pixels = bytes((index(x, y) << 4) | index(x + 1, y)
                   for y in reversed(range(HEIGHT)) for x in range(0, WIDTH, 2))
    offset = 14 + 40 + len(palette)
    header = struct.pack('<2sIHHI', b'BM', offset + len(pixels), 0, 0, offset)
    info = struct.pack('<IiiHHIIiiII', 40, WIDTH, HEIGHT, 1, 4, 0, len(pixels),
                       0, 0, len(COLORS), 0)
    return header + info + palette + pixels


if __name__ == '__main__':
    import sys
    with Path(sys.argv[1]).open('xb') as out:
        out.write(bitmap())

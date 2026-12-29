"""Generate and verify the GDI workload independently of either renderer."""
import argparse
import hashlib
import struct
from pathlib import Path

HERE = Path(__file__).resolve().parent
W, H, SW, SH = 320, 200, 352, 224
# WIN31/DRIVERS/DISPLAY/4PLANE/VGA/VGA.ASM DIMapSeg_color_table, RGB.
RGB = (0, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0x808080,
       0xC0C0C0, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF)
HEADER = struct.Struct('<IiiHHIIiiII')
STEP = struct.Struct('<6H')


def pixel(x, y):
    # High-frequency foreground and coarse tiles expose wrong strides and origins.
    return ((x * 17 + y * 29) ^ ((x >> 3) * 7) ^ ((y >> 2) * 13)
            ^ (((x + 5) * (y + 3)) >> 5)) & 15


def steps(count):
    if not 1 <= count <= 1024:
        raise ValueError('expected 1..1024 frames')
    for i in range(count):
        x, y = (7*i + 3) % 32, (5*i + 2) % 23
        left, top = (13*i + 5) % 308, (11*i + 7) % 190
        px, py = (left + 6, top + 5) if i % 4 == 0 else ((37*i + 19) % W, (43*i + 17) % H)
        yield x, y, left, top, px, py


def make(folder, count):
    folder.mkdir(exist_ok=True, parents=True)
    header = HEADER.pack(40, SW, SH, 1, 4, 0, SW*SH//2, 0, 0, 16, 16)
    palette = struct.pack('<16I', *RGB)
    data = bytes((pixel(x, y) << 4) | pixel(x+1, y) for y in reversed(range(SH))
                 for x in range(0, SW, 2))
    (folder / 'SCENE.DIB').write_bytes(header + palette + data)
    (folder / 'STEPS.BIN').write_bytes(b''.join(STEP.pack(*s) for s in steps(count)))


def sample(step, x, y):
    dx, dy, left, top, _, _ = step
    return 11 if left <= x < left + 13 and top <= y < top + 11 else pixel(x + dx, y + dy)


def reference(count):
    schedule = list(steps(count))
    expected = bytes(sample(schedule[-1], x, y) for y in range(H) for x in range(W))
    return expected, bytes(sample(s, s[4], s[5]) for s in schedule)


def read_win16(folder):
    frame = (folder / 'FRAME.DIB').read_bytes()
    if len(frame) != 104 + W*H//2 or HEADER.unpack_from(frame)[:6] != (40, W, H, 1, 4, 0):
        raise ValueError(f'Invalid output DIB header or byte count ({len(frame)})')
    palette = struct.unpack_from('<16I', frame, 40)
    # Translate the returned palette, rather than assuming its index order.
    order = [RGB.index(c & 0xffffff) for c in palette]
    def at(x, y):
        b = frame[104 + (H-1-y)*(W//2) + x//2]
        return order[(b & 15) if x % 2 else (b >> 4)]
    out = bytes(at(x, y) for y in range(H) for x in range(W))
    probes = (folder / 'PROBES.BIN').read_bytes()
    if len(probes) % 4:
        raise ValueError('Incomplete COLORREF')
    return out, bytes(RGB.index(int.from_bytes(probes[i:i+3], 'big'))
                      for i in range(0, len(probes), 4))


def verify(folder, count, native=False):
    data = ((folder/'FRAME.IDX').read_bytes(), (folder/'PROBES.IDX').read_bytes()) if native else read_win16(folder)
    for kind, actual, expected in zip(('frame', 'probes'), data, reference(count)):
        if len(actual) != len(expected):
            raise ValueError(f'{kind} size {len(actual)}, expected {len(expected)}')
        if actual != expected:
            mismatches = [i for i, (a, e) in enumerate(zip(actual, expected)) if a != e]
            i = mismatches[0]
            where = (i % W, i // W) if kind == 'frame' else i
            raise ValueError(f'{kind}: {len(mismatches)} differences, first {where}: '
                             f'got {actual[i]} expected {expected[i]}')
    return dict(pixels=len(data[0]), probes=len(data[1]),
                frame_sha256=hashlib.sha256(data[0]).hexdigest(),
                probes_sha256=hashlib.sha256(data[1]).hexdigest())


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('action', choices=('make','win16','native'))
    p.add_argument('folder', type=Path)
    p.add_argument('--frames', type=int, default=128)
    a = p.parse_args()
    if a.action == 'make':
        make(a.folder, a.frames)
    else:
        print(verify(a.folder, a.frames, native=a.action == 'native'))

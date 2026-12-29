# Writes MaraShapes, a tiny icon font with a regular and an italic face.
# Run: python3 -I assets/fonts-make.py assets
import struct, sys

def glyph(contours):
    if not contours:
        return b''
    points = [p for c in contours for p in c]
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    out = struct.pack('>hhhhh', len(contours), min(xs), min(ys), max(xs), max(ys))
    end = -1
    for c in contours:
        end += len(c)
        out += struct.pack('>H', end)
    out += struct.pack('>H', 0) + b'\x01' * len(points)
    for axis in (0, 1):
        last = 0
        for p in points:
            out += struct.pack('>h', p[axis] - last)
            last = p[axis]
    return out + b'\0' * (-len(out) % 4)

# Outer contours run clockwise, holes the other way.
SQUARE = [[(100, 0), (100, 800), (900, 800), (900, 0)]]
TRIANGLE = [[(100, 0), (500, 800), (900, 0)]]
FRAME = SQUARE + [[(300, 200), (700, 200), (700, 600), (300, 600)]]

def font(style, italic):
    # .notdef, space, A, U+E000 triangle, U+E001 frame
    shapes = [[], [], TRIANGLE if italic else SQUARE, TRIANGLE, FRAME]
    glyphs = [glyph(s) for s in shapes]
    loca, at = [0], 0
    for g in glyphs:
        at += len(g)
        loca.append(at)
    groups = [(32, 32, 1), (65, 65, 2), (0xE000, 0xE001, 3)]
    sub = struct.pack('>HHIII', 12, 0, 16 + 12 * len(groups), 0, len(groups))
    sub += b''.join(struct.pack('>III', *g) for g in groups)
    names = {1: 'MaraShapes', 2: style, 3: 'MaraShapes ' + style, 4: 'MaraShapes ' + style,
             5: 'Version 1.0', 6: 'MaraShapes-' + style}
    strings, records = b'', b''
    for key, value in names.items():
        data = value.encode('utf-16-be')
        records += struct.pack('>HHHHHH', 3, 1, 0x409, key, len(data), len(strings))
        strings += data
    tables = {
        b'cmap': struct.pack('>HHHHI', 0, 1, 3, 10, 12) + sub,
        b'glyf': b''.join(glyphs),
        b'head': struct.pack('>IIIIHHqqhhhhHHhhh', 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, 1000, 0, 0,
                             100, 0, 900, 800, 2 if italic else 0, 8, 2, 1, 0),
        b'hhea': struct.pack('>IhhhHhhhhhhhhhhhH', 0x10000, 800, -200, 0, 1000, 0, 0, 900, 1, 0, 0,
                             0, 0, 0, 0, 0, len(glyphs)),
        b'hmtx': b''.join(struct.pack('>Hh', 1000, 100 if s else 0) for s in shapes),
        b'loca': b''.join(struct.pack('>I', v) for v in loca),
        b'maxp': struct.pack('>IHHHHHHHHHHHHHH', 0x10000, len(glyphs), 8, 2, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0),
        b'name': struct.pack('>HHH', 0, len(names), 6 + 12 * len(names)) + records + strings,
        b'OS/2': struct.pack('>HhHHHhhhhhhhhhhh10sIIII4sHHHhhhHHIIhhHHH', 4, 1000, 400, 5, 0,
                             650, 600, 0, 75, 650, 600, 0, 350, 50, 250, 0, bytes(10),
                             1, 0, 0, 0, b'MARA', 1 if italic else 64, 32, 0xE001,
                             800, -200, 0, 800, 200, 1, 0, 500, 800, 0, 32, 1),
        b'post': struct.pack('>IihhIIIII', 0x30000, -12 << 16 if italic else 0, -100, 50, 0, 0, 0, 0, 0),
    }
    count = len(tables)
    power = 1 << (count.bit_length() - 1)
    head = struct.pack('>IHHHH', 0x10000, count, power * 16, power.bit_length() - 1, count * 16 - power * 16)
    offset, directory, body, head_at = 12 + 16 * count, b'', b'', 0
    for tag in sorted(tables):
        data = tables[tag]
        padded = data + b'\0' * (-len(data) % 4)
        checksum = sum(struct.unpack('>%dI' % (len(padded) // 4), padded)) & 0xFFFFFFFF
        directory += struct.pack('>4sIII', tag, checksum, offset, len(data))
        if tag == b'head':
            head_at = offset
        body += padded
        offset += len(padded)
    out = bytearray(head + directory + body)
    total = sum(struct.unpack('>%dI' % (len(out) // 4), bytes(out))) & 0xFFFFFFFF
    out[head_at + 8:head_at + 12] = struct.pack('>I', (0xB1B0AFBA - total) & 0xFFFFFFFF)
    return bytes(out)

for style, italic in (('Regular', False), ('Italic', True)):
    with open(f'{sys.argv[1]}/fonts-shapes-{style.lower()}.ttf', 'wb') as out:
        out.write(font(style, italic))

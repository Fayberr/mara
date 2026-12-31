# Writes the small test pictures of this crate. Run: python3 -I assets/boxes-make.py assets
import struct, sys, zlib

def png(path, width, height, pixel):
    raw = b''.join(b'\0' + bytes(v for x in range(width) for v in pixel(x, y)) for y in range(height))
    def chunk(tag, body):
        return struct.pack('>I', len(body)) + tag + body + struct.pack('>I', zlib.crc32(tag + body))
    with open(path, 'wb') as out:
        out.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 6, 0, 0, 0))
                  + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))

def photo(x, y):
    # Uneven fields and a diagonal, so cropping and mirroring show.
    if abs(x * 2 - y * 3) < 4:
        return (20, 20, 30, 255)
    if x < 30:
        return (214, 72, 58, 255) if y < 14 else (44, 122, 92, 255)
    return (240, 188, 76, 255) if y < 36 else (52, 86, 178, 255)

def dusk(x, y):
    return (30 + x * 2, 40 + y * 2, 190 - x, 255)

def blob(x, y):
    # Alpha mask: an off center soft disc and a hard bar.
    d = ((x - 24) ** 2 + (y - 28) ** 2) ** 0.5
    alpha = max(0, min(255, int((24 - d) * 32)))
    if 50 <= x < 60:
        alpha = 255 if y < 40 else 110
    return (0, 0, 0, alpha)

def frame(x, y):
    # Nine parts of 10 pixels: round corners, notched edges, a see-through middle.
    cx, cy = min(x, 29 - x), min(y, 29 - y)
    if cx < 10 and cy < 10:
        d = ((9.5 - cx) ** 2 + (9.5 - cy) ** 2) ** 0.5
        color = (190, 60, 70) if d > 6 else (250, 210, 90)
        return color + (max(0, min(255, int((10 - d) * 255))),)
    if cx >= 10 and cy >= 10:
        return (60, 110, 200, 150)
    along, across = (x - 10, cy) if cy < 10 else (y - 10, cx)
    if across < 3 and 3 <= along < 7:
        return (0, 0, 0, 0)
    return (190, 60, 70, 255) if across < 6 else (250, 210, 90, 255)

folder = sys.argv[1]
png(folder + '/boxes-photo.png', 64, 48, photo)
png(folder + '/boxes-dusk.png', 64, 48, dusk)
png(folder + '/clipping-mask.png', 64, 64, blob)
png(folder + '/borders-frame.png', 30, 30, frame)

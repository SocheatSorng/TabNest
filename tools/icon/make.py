# /// script
# dependencies = ["pillow==11.3.0"]
# ///
"""Makes installer/tabnest.ico from icon.png. Run it after changing the picture: uv run tools/icon/make.py"""

import io
import struct
from pathlib import Path

from PIL import Image

HERE = Path(__file__).parent
# The sizes that Windows shows small icons in. It shrinks or grows the nearest one for the others.
SMALL = [16, 20, 24, 32, 40, 48, 64]


def shrink(picture, size):
    # With the colours weighted by how solid they are, or the edges get a dark rim.
    return picture.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")


def bitmap(picture):
    size = picture.width
    # The height counts the picture and the mask after it. Rows go from the bottom up.
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    rows = picture.transpose(Image.FLIP_TOP_BOTTOM).tobytes("raw", "BGRA")
    # An empty mask, because the picture itself says what is see-through.
    return header + rows + bytes((size + 31) // 32 * 4 * size)


def png(picture):
    out = io.BytesIO()
    picture.save(out, "PNG", optimize=True)
    return out.getvalue()


picture = Image.open(HERE / "icon.png").convert("RGBA")
images = [(size, bitmap(shrink(picture, size))) for size in SMALL]
# Windows wants the large one packed. Its size is written as 0.
images.append((0, png(shrink(picture, 256))))

start = 6 + 16 * len(images)
entries = b""
for size, data in images:
    entries += struct.pack("<BBBBHHII", size, size, 0, 0, 1, 32, len(data), start)
    start += len(data)
file = struct.pack("<HHH", 0, 1, len(images)) + entries + b"".join(data for _, data in images)
(HERE.parent.parent / "installer" / "tabnest.ico").write_bytes(file)
print(f"installer/tabnest.ico: {len(file)} bytes")

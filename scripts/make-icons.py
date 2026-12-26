"""由 src-tauri/icons/source/*.svg 產生所有圖示（需要 rsvg-convert 和 Pillow）：python3 scripts/make-icons.py"""
import io, struct, subprocess
from pathlib import Path
from PIL import Image

ICONS = Path(__file__).resolve().parent.parent / "src-tauri/icons"

def draw(size):
    name = "logo-small.svg" if size <= 24 else "logo.svg"
    png = subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), ICONS / "source" / name], check=True, capture_output=True).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")

def png(im):
    b = io.BytesIO(); im.save(b, "PNG"); return b.getvalue()

def dib(im):
    """ICO 裡的小圖用 BMP 格式（相容性最好），只有 256 用 PNG"""
    w, h = im.size
    pixels = im.transpose(Image.FLIP_TOP_BOTTOM).tobytes("raw", "BGRA")
    mask = bytes(((w + 31) // 32) * 4 * h)
    return struct.pack("<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, len(pixels) + len(mask), 0, 0, 0, 0) + pixels + mask

for name, s in {"32x32.png": 32, "128x128.png": 128, "128x128@2x.png": 256, "icon.png": 512}.items():
    draw(s).save(ICONS / name)

sizes = [32, 16, 20, 24, 40, 48, 64, 256]  # 32 放第一個：Tauri 用第一張當視窗圖示
data = [png(draw(s)) if s == 256 else dib(draw(s)) for s in sizes]
head, off = struct.pack("<HHH", 0, 1, len(sizes)), 6 + 16 * len(sizes)
for s, d in zip(sizes, data):
    head += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(d), off); off += len(d)
(ICONS / "icon.ico").write_bytes(head + b"".join(data))

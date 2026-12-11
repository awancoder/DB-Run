"""Regenerate every icon size from one master image.

    python assets/make_icons.py path/to/master.png

Outputs (each size is rendered separately from the master, never rescaled from
another output):
  assets/icon.ico            exe / taskbar / window icon, 16-256 px
  assets/logo-512.png        trimmed square master kept for future edits
  src/ui/tray.rgba           32x32 raw RGBA tray icon
  src/ui/brand/logo-64.png   in-app logo (sidebar), shown at ~32 px
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image

root = Path(__file__).resolve().parent.parent
src = Image.open(sys.argv[1]).convert("RGBA")

alpha = np.array(src)[:, :, 3]
ys, xs = np.where(alpha > 10)
box = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
art = src.crop(box)

side = int(max(art.size) * 1.06)
master = Image.new("RGBA", (side, side), (0, 0, 0, 0))
master.paste(art, ((side - art.width) // 2, (side - art.height) // 2))


def render(size: int) -> Image.Image:
    return master.resize((size, size), Image.LANCZOS)


def save_png(image: Image.Image, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path, optimize=True)
    print(path.relative_to(root), path.stat().st_size, "bytes")


save_png(render(512), root / "assets" / "logo-512.png")
save_png(render(64), root / "src" / "ui" / "brand" / "logo-64.png")

tray = render(32)
(root / "src" / "ui" / "tray.rgba").write_bytes(tray.tobytes())
print("src/ui/tray.rgba", 32 * 32 * 4, "bytes")

sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
frames = [render(s) for s in sizes]
ico = root / "assets" / "icon.ico"
frames[-1].save(ico, format="ICO", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
print(ico.relative_to(root), ico.stat().st_size, "bytes")

"""Gambar bendera untuk pemilih bahasa (src/ui/brand/flag-*.png), 3x lalu diperkecil agar halus."""
from pathlib import Path
from PIL import Image, ImageDraw

out = Path(__file__).resolve().parent.parent / "src" / "ui" / "brand"
W, H, S = 48, 32, 6  # ukuran akhir dan faktor supersampling


def finish(image: Image.Image, name: str) -> None:
    mask = Image.new("L", image.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, image.width - 1, image.height - 1), radius=4 * S, fill=255)
    image.putalpha(mask)
    image = image.resize((W, H), Image.LANCZOS)
    image.save(out / name, optimize=True)
    print(name, (out / name).stat().st_size, "bytes")


# Indonesia: merah di atas, putih di bawah.
flag = Image.new("RGB", (W * S, H * S), "#ffffff")
ImageDraw.Draw(flag).rectangle((0, 0, W * S, H * S // 2), fill="#ce1126")
finish(flag, "flag-id.png")

# Inggris (Union Jack).
w, h = W * S, H * S
flag = Image.new("RGB", (w, h), "#012169")
d = ImageDraw.Draw(flag)
white, red = "#ffffff", "#c8102e"
def diagonal(width, color):
    for a, b in (((0, 0), (w, h)), ((w, 0), (0, h))):
        d.line((a, b), fill=color, width=width)
diagonal(int(h * 0.20), white)
# garis merah diagonal tipis (digeser tipis seperti aslinya)
d.line(((0, 0), (w, h)), fill=red, width=int(h * 0.07))
d.line(((w, 0), (0, h)), fill=red, width=int(h * 0.07))
d.rectangle((0, h * 0.5 - h * 0.17, w, h * 0.5 + h * 0.17), fill=white)
d.rectangle((w * 0.5 - h * 0.17, 0, w * 0.5 + h * 0.17, h), fill=white)
d.rectangle((0, h * 0.5 - h * 0.1, w, h * 0.5 + h * 0.1), fill=red)
d.rectangle((w * 0.5 - h * 0.1, 0, w * 0.5 + h * 0.1, h), fill=red)
finish(flag, "flag-gb.png")

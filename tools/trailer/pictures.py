"""Comparison pictures: pictures.py FILM_DIR OUT_DIR"""
import sys
from pathlib import Path
from PIL import Image
from kit import *

film, dest = Path(sys.argv[1]), Path(sys.argv[2])
dest.mkdir(parents=True, exist_ok=True)
o, n = film / "old", film / "new"
back = np.asarray(Image.open(n / "k_menu.png").convert("RGB").resize((240, 135)).filter(ImageFilter.GaussianBlur(14)).resize((W, H), Image.BICUBIC), np.float32)
back = (back * .45).astype(np.uint8)


def pair(name, old, new, title):
    f = back.copy()
    a = np.asarray(old.resize((800, 600), Image.LANCZOS)); b = np.asarray(new.resize((1000, 562), Image.LANCZOS))
    card(f, a, (40, 270), OLD); card(f, b, (880, 289), NEW)
    write(f, title, (W / 2, 80), 78, anchor="c")
    chip(f, "ORIGINAL 2003 · 800×600", (440, 900), OLD, anchor="c")
    chip(f, "REMASTER · 1920×1080", (1380, 900), NEW, anchor="c")
    Image.fromarray(f).save(dest / f"{name}.png", optimize=True)


def split(name, old, new):
    p = Image.new("RGB", (W, H)); p.paste(old.resize((1440, 1080), Image.LANCZOS), (240, 0))
    f = slider(np.asarray(p), np.asarray(new.resize((W, H), Image.LANCZOS)).copy(), W // 2)
    chip(f, "ORIGINAL 2003", (14, 1010), OLD, 34); chip(f, "REMASTER", (W - 40, 1000), NEW, anchor="r")
    Image.fromarray(f).save(dest / f"{name}.png", optimize=True)


def zoom(name, old, oc, new, nc, title):
    f = back.copy()
    a = np.asarray(old.crop(oc).resize((860, 700), Image.NEAREST)); b = np.asarray(new.crop(nc).resize((860, 700), Image.LANCZOS))
    card(f, a, (70, 200), OLD); card(f, b, (990, 200), NEW)
    write(f, title, (W / 2, 60), 78, anchor="c")
    chip(f, "ORIGINAL 2003", (500, 950), OLD, anchor="c"); chip(f, "REMASTER", (1420, 950), NEW, anchor="c")
    Image.fromarray(f).save(dest / f"{name}.png", optimize=True)


if __name__ == "__main__":
    split("01-main-menu", grab(o / "o_menu.mkv", 120), grab(n / "n_menu.mp4", 120))
    pair("02-table", grab(o / "o_break.mkv", 250), grab(n / "n_break.mp4", 262), "TRICKSHOT · 8-BALL")
    pair("03-snooker", grab(o / "o_snooker.mkv", 60), grab(n / "n_snooker.mp4", 60), "TRICKSHOT · SNOOKER")
    split("04-chat-room", grab(o / "o_chat.mkv", 560), grab(n / "n_foyer.mp4", 90))
    r4 = Image.open(n / "k_rack.png").convert("RGB")
    zoom("05-balls-close", grab(o / "o_break.mkv", 250), (484, 253, 699, 428), r4, (2476, 686, 3433, 1465), "THE SAME RACK, UP CLOSE")
    m4 = Image.open(n / "k_menu.png").convert("RGB")
    zoom("06-logo-close", grab(o / "o_menu.mkv", 120), (245, 35, 405, 165), m4, (480 + 245 * 3.6, 35 * 3.6, 480 + 405 * 3.6, 165 * 3.6), "THE LOGO, UP CLOSE")

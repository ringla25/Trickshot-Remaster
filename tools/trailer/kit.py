"""Pieces shared by the trailer and the comparison pictures."""
import subprocess
from functools import lru_cache
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

W, H, FPS = 1920, 1080, 60
FONTS = Path.home() / ".local/share/fonts/saira"
OLD, NEW = (232, 226, 214), (190, 140, 255)


def font(size, heavy=True):
    return ImageFont.truetype(str(FONTS / f"SairaCondensed-{'ExtraBold' if heavy else 'Bold'}.ttf"), size)


class Clip:
    """Frames of a video one after another; the last one stays."""

    def __init__(self, path, start=0, box=(W, H), pad=None, speed=1, flags="bicubic", cut=None):
        w, h = box
        chain = [f"trim=start_frame={start}", "setpts=PTS-STARTPTS"]
        if speed != 1:
            chain += [f"setpts=PTS/{speed}", "fps=60"]
        if cut:
            chain.append(f"crop={cut}")
        chain += [f"scale={w}:{h}:flags={flags}"]
        if pad:
            chain += [f"pad={pad[0]}:{pad[1]}:(ow-iw)/2:(oh-ih)/2"]
            w, h = pad
        self.shape = (h, w, 3)
        self.last = np.zeros(self.shape, np.uint8)
        self.p = subprocess.Popen(["ffmpeg", "-loglevel", "quiet", "-threads", "2", "-i", str(path), "-vf", ",".join(chain),
                                   "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE, bufsize=1 << 24)

    def next(self):
        n = self.shape[0] * self.shape[1] * 3
        b = self.p.stdout.read(n)
        if len(b) == n:
            self.last = np.frombuffer(b, np.uint8).reshape(self.shape)
        return self.last.copy()

    def close(self):
        self.p.stdout.close()
        self.p.kill()
        self.p.wait()


def ease(t):
    t = min(max(t, 0.0), 1.0)
    return t * t * (3 - 2 * t)


def out(t):
    return 1 - (1 - min(max(t, 0.0), 1.0)) ** 3


@lru_cache(None)
def words(text, size, color=(255, 255, 255), glow=(130, 60, 255), heavy=True):
    """The text with a soft glow, as premultiplied colour and coverage."""
    f, m = font(size, heavy), size // 2
    x0, y0, x1, y1 = f.getbbox(text)
    box = (x1 - x0 + 2 * m, y1 - y0 + 2 * m)
    mask = Image.new("L", box)
    ImageDraw.Draw(mask).text((m - x0, m - y0), text, font=f, fill=255)
    body = np.asarray(mask, np.float32)[..., None] / 255
    dark = np.asarray(mask.filter(ImageFilter.GaussianBlur(size / 9)), np.float32)[..., None] / 255
    halo = np.asarray(mask.filter(ImageFilter.GaussianBlur(size / 5)), np.float32)[..., None] / 255
    a = 1 - (1 - np.clip(dark * 1.1, 0, .8)) * (1 - np.clip(halo * .8, 0, .7))
    rgb = np.float32(glow) * np.clip(halo * .8, 0, .7)
    return rgb * (1 - body) + np.float32(color) * body, a * (1 - body) + body, m


def paste(frame, pic, cover, x, y, k=1.0):
    """Lays a premultiplied picture over the frame."""
    h, w = cover.shape[:2]
    x, y = int(round(x)), int(round(y))
    X0, Y0, X1, Y1 = max(x, 0), max(y, 0), min(x + w, frame.shape[1]), min(y + h, frame.shape[0])
    if X0 >= X1 or Y0 >= Y1 or k <= 0:
        return
    s = (slice(Y0 - y, Y1 - y), slice(X0 - x, X1 - x))
    f = frame[Y0:Y1, X0:X1]
    f[:] = np.clip(f * (1 - cover[s] * k) + pic[s] * k, 0, 255).astype(np.uint8)


def write(frame, text, at, size, k=1.0, anchor="l", color=(255, 255, 255), glow=(130, 60, 255), heavy=True):
    if not text or k <= 0:
        return
    pic, a, m = words(text, size, color, glow, heavy)
    w = a.shape[1] - 2 * m
    x = at[0] - {"l": 0, "c": w / 2, "r": w}[anchor]
    paste(frame, pic, a, x - m, at[1] - m, k)


@lru_cache(None)
def chip_art(text, color, size):
    f = font(size)
    x0, y0, x1, y1 = f.getbbox(text)
    w, h = x1 - x0 + size, int(size * 1.35)
    im = Image.new("RGBA", (w * 2, h * 2))
    ImageDraw.Draw(im).rounded_rectangle((0, 0, w * 2 - 1, h * 2 - 1), h * .6, fill=(14, 6, 28, 225), outline=color + (255,), width=5)
    im = im.resize((w, h), Image.LANCZOS)
    ImageDraw.Draw(im).text((w / 2, h / 2), text, font=f, fill=color + (255,), anchor="mm")
    p = np.asarray(im, np.float32)
    a = p[..., 3:] / 255
    return p[..., :3] * a, a


def chip(frame, text, at, color, size=40, k=1.0, anchor="l"):
    if not text:
        return
    pic, a = chip_art(text, color, size)
    x = at[0] - {"l": 0, "c": a.shape[1] / 2, "r": a.shape[1]}[anchor]
    paste(frame, pic, a, x, at[1], k)


def slider(old, new, x):
    """The old picture left of the line, the new one right of it."""
    x = int(min(max(x, 0), W))
    f = new
    f[:, :x] = old[:, :x]
    if 0 < x < W:
        for d, k in ((14, .12), (8, .2), (4, .35)):
            s = f[:, max(x - d, 0):x + d]
            s[:] = np.clip(s + np.float32((170, 110, 255)) * k, 0, 255).astype(np.uint8)
        f[:, max(x - 2, 0):x + 2] = 255
    return f


def card(frame, pic, at, color):
    """A picture with a thin frame around it."""
    x, y = at
    h, w = pic.shape[:2]
    frame[max(y - 4, 0):y + h + 4, max(x - 4, 0):x + w + 4] = color
    frame[y:y + h, x:x + w] = pic


def still(path, box, crop=None, flags=Image.LANCZOS):
    im = Image.open(path).convert("RGB")
    return np.asarray((im.crop(crop) if crop else im).resize(box, flags))


def grab(path, n):
    """One frame of a video at its own size."""
    b = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(path), "-vf", f"select=eq(n\\,{n})", "-frames:v", "1", "-f", "image2pipe",
                        "-c:v", "png", "-"], capture_output=True, check=True).stdout
    import io
    return Image.open(io.BytesIO(b)).convert("RGB")

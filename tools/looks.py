#!/usr/bin/env python3
"""Draws what the installer and the icon look like, without anything from the original game:
python3 tools/looks.py SAIRA_FOLDER   (Saira Condensed, OFL; writes looks/, icon.png, src/assets/icon.rgba, tools/windows/trickshot.ico)"""
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont
SAIRA = sys.argv[1]; rng = np.random.default_rng(8)
font = lambda px, w='ExtraBold': ImageFont.truetype(f'{SAIRA}/SairaCondensed-{w}.ttf', px)

def ball(size, number='8', body=(.035, .03, .045), tilt=(.12, -.16)):
    """A lit ball with a printed number, as an RGBA picture."""
    n = size * 2; y, x = np.mgrid[0:n, 0:n]; x = (x + .5) / n * 2 - 1; y = (y + .5) / n * 2 - 1
    r = np.hypot(x, y); z = np.sqrt(np.clip(1 - r * r, 0, 1)); N = np.stack([x, y, z], -1)
    face = np.array([tilt[0], tilt[1], 1]); face = face / np.linalg.norm(face)
    right = np.cross([0, -1, 0], face); right = right / np.linalg.norm(right); up = np.cross(face, right)
    u, v = N @ right, N @ up; print_ = (N @ face > 0) & (np.hypot(u, v) < .46)
    d = Image.new('L', (800, 800), 0); f = font(620, 'Bold'); l, t, a, b = f.getbbox(number)
    ImageDraw.Draw(d).text((400 - (l + a) / 2, 400 - (t + b) / 2), number, 255, font=f); d = np.asarray(d) / 255
    ui = np.clip((-u if right[0] < 0 else u) / .46 * 400 + 400, 0, 799).astype(int); vi = np.clip((v if up[1] > 0 else -v) / .46 * 400 + 400, 0, 799).astype(int)
    c = np.ones((n, n, 3)) * body; ink = d[vi, ui][..., None]
    c = np.where(print_[..., None], np.array([.96, .94, .9]) * (1 - ink) + .03 * ink, c)
    L = np.array([-.45, -.65, .75]); L = L / np.linalg.norm(L); lit = np.clip(N @ L, 0, 1)
    c = c * (.22 + .85 * lit)[..., None]
    R = 2 * z[..., None] * N - np.array([0, 0, 1]); s = np.clip(R @ L, 0, 1)
    c += (s ** 60 * .9)[..., None] + (s ** 8 * .10)[..., None]
    c += ((1 - z) ** 3 * .55)[..., None] * np.array([.55, .35, 1.0])
    a = np.clip((1 - r) * n / 2, 0, 1)
    return Image.fromarray((np.dstack([c.clip(0, 1), a]) * 255).astype('uint8')).resize((size, size), Image.LANCZOS)

def club(w, h):
    """A dark violet room with beams of light."""
    y, x = np.mgrid[0:h, 0:w].astype('float32'); x = x / h; y = y / h
    c = np.array([.055, .02, .12]) * (1.25 - y)[..., None]
    for px, a, wide, col in [(.1, .35, .10, (.55, .25, 1)), (.42, .08, .07, (.9, .3, .75)), (.95, -.12, .09, (.3, .45, 1)), (1.25, -.4, .10, (.6, .3, 1))]:
        off = np.abs(x - (px + a * (y + .15))) / (wide * (y + .25)); k = np.exp(-off * off * 1.6) * np.exp(-y * 1.5) * .42
        c = c + k[..., None] * np.array(col)
    haze = Image.fromarray((rng.random((12, 16)) * 255).astype('uint8')).resize((w, h), Image.BICUBIC); c = c * (.75 + np.asarray(haze)[..., None] / 510)
    return Image.fromarray((c.clip(0, 1) * 255).astype('uint8')).convert('RGBA')

def shadow(im, at, size):
    s = Image.new('RGBA', im.size, 0); ImageDraw.Draw(s).ellipse([at[0] - size * .02, at[1] + size * .82, at[0] + size * 1.12, at[1] + size * 1.08], fill=(0, 0, 0, 170))
    im.alpha_composite(s.filter(ImageFilter.GaussianBlur(size * .05)))

def splash():
    w, h = 1920, 1440; im = club(w, h); d = ImageDraw.Draw(im)
    cloth = Image.new('RGBA', (w, h), 0); y = np.linspace(0, 1, h - 1150)[:, None]
    g = np.ones((h - 1150, w, 3)) * np.array([22, 78, 78]) * (1.1 - .55 * y)[..., None]; g += rng.normal(0, 2.2, g.shape)
    cloth.paste(Image.fromarray(g.clip(0, 255).astype('uint8')), (0, 1150)); im.alpha_composite(cloth)
    d.rectangle([0, 1138, w, 1152], fill=(86, 44, 20)); d.rectangle([0, 1138, w, 1141], fill=(150, 90, 46))
    # The installer shows x 691-1171, y 605-1368.
    for n, body, at, size in [('9', (.82, .62, .08), (985, 1010), 190), ('3', (.62, .05, .07), (676, 1040), 180), ('8', (.035, .03, .045), (745, 1010), 330)]:
        shadow(im, at, size); im.alpha_composite(ball(size, n, body), at)
    f = font(190); t = 'TRICKSHOT'; l, a, r, b = f.getbbox(t); glow = Image.new('RGBA', im.size, 0)
    ImageDraw.Draw(glow).text(((w - r) / 2, 90), t, (150, 90, 255, 255), font=f); im.alpha_composite(glow.filter(ImageFilter.GaussianBlur(26))); im.alpha_composite(glow.filter(ImageFilter.GaussianBlur(9)))
    ImageDraw.Draw(im).text(((w - r) / 2, 90), t, 'white', font=f)
    return im.convert('RGB')

def letters():
    """Same sheet and list as the game's font, with Saira for the headings."""
    atlas = Image.new('L', (1024, 6144)); small = Image.open('src/assets/small.png'); atlas.paste(small, (0, 5120)); d = ImageDraw.Draw(atlas)
    rows = open('src/assets/small.txt').read().splitlines(); x = y = 4
    for fid, px, up in [(1, 92, 0), (2, 136, 0)]:
        f = font(px, 'Bold'); asc, desc = f.getmetrics(); top = f.getbbox('H')[1]; x = 4
        for c in range(33, 256):
            ch = bytes([c]).decode('cp1252', 'ignore')
            if not ch or c == 127: continue
            l, t, r, b = f.getbbox(ch); l -= 2; t -= 2; r += 2; b += 2
            if x + r - l > 1020: x = 4; y += asc + desc + 8
            d.text((x - l, y - t), ch, 255, font=f); rows.append(f'{fid} {c} {x} {y} {x + r - l} {y + b - t} {l / 4:.2f} {(t - top) / 4 + (4 if fid == 1 else 4):.2f} {f.getlength(ch) / 4 + .3:.2f}'); x += r - l + 4
        y += asc + desc + 12; rows.append(f'{fid} 32 0 0 0 0 0 0 {f.getlength(" ") / 4 + 1:.2f}')
    atlas.save('looks/font.png', optimize=True); open('looks/font.txt', 'w').write('\n'.join(rows) + '\n')

def metal():
    n = rng.normal(0, 1, (256, 256)); k = np.exp(-np.linspace(-2.5, 2.5, 61) ** 2); F = np.fft.fft(np.pad(k / k.sum(), (0, 195)))
    n = np.fft.ifft(np.fft.fft(n, axis=1) * F, axis=1).real; n = n / n.std()
    v = (176 + n * 9).clip(0, 255).astype('uint8'); Image.fromarray(np.dstack([v, v, (v * 1.03).clip(0, 255).astype('uint8')])).save('looks/chrome.png', optimize=True)

def icon():
    s = 256; m = Image.new('L', (s * 4, s * 4), 0); ImageDraw.Draw(m).rounded_rectangle([8, 8, s * 4 - 8, s * 4 - 8], 210, fill=255); m = m.resize((s, s), Image.LANCZOS)
    y = np.linspace(0, 1, s)[:, None, None]; g = np.array([104, 70, 214]) * (1 - y) + np.array([36, 14, 86]) * y
    im = Image.fromarray(np.broadcast_to(g, (s, s, 3)).astype('uint8')).convert('RGBA'); shadow(im, (30, 26), 196); im.alpha_composite(ball(196, '8', tilt=(.0, -.05)), (30, 28)); im.putalpha(m); im.save('icon.png', optimize=True)
    im.save('tools/windows/trickshot.ico', sizes=[(k, k) for k in (16, 24, 32, 48, 64, 128, 256)])
    open('src/assets/icon.rgba', 'wb').write(im.resize((64, 64), Image.LANCZOS).tobytes())

def banner():
    """The splash with its title and balls moved together, for the project's page."""
    im = splash(); b = Image.new('RGB', (1920, 660)); b.paste(im.crop((0, 60, 1920, 360)), (0, 0))
    low = im.crop((0, 930, 1920, 1350)); m = Image.linear_gradient('L').resize((1920, 60)); mask = Image.new('L', low.size, 255); mask.paste(m, (0, 0)); b.paste(low, (0, 240), mask)
    b.resize((1280, 440), Image.LANCZOS).save('slike/baner.png', optimize=True)

if __name__ == '__main__':
    splash().resize((1280, 960), Image.LANCZOS).save('looks/splash.png', optimize=True); letters(); metal(); icon(); banner()

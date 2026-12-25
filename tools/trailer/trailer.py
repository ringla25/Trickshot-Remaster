"""The trailer: trailer.py FILM_DIR WORK_DIR OUT.mp4 LANG(en|sr|none) [only SCENE...]

FILM_DIR holds old/ (the 2003 game, filmed at 800x600) and new/ (clips and sound lists from examples/film.rs).
Scenes are drawn side by side in their own processes, then joined; the sounds are the game's own, placed by frame."""
import json, sys, wave
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from kit import *

film, work, target, lang = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], sys.argv[4]
o, n = film / "old", film / "new"
SR = {
    "TRICKSHOT IS BACK": "TRICKSHOT SE VRATIO", "ORIGINAL 2003": "ORIGINAL 2003.", "ORIGINAL · 2003": "ORIGINAL · 2003.", "REMASTER": "REMASTER",
    "THE CLUB YOU REMEMBER": "KLUB KOJI PAMTIŠ", "IN FULL WIDESCREEN": "SADA PREKO CELOG EKRANA", "THE SAME BOUNCER": "ISTI IZBACIVAČ",
    "EVEN HARDER TO IGNORE": "JOŠ TEŽE GA JE IGNORISATI", "DOWN TO THE LAST BALL": "DO POSLEDNJE KUGLE",
    "SAME RULES. SAME RIVALS.": "ISTA PRAVILA. ISTI PROTIVNICI.", "PHYSICS REBUILT FROM THE ORIGINAL": "FIZIKA REKONSTRUISANA IZ ORIGINALA",
    "NEW: PLAY ONLINE": "NOVO: IGRAJ ONLINE", "OPEN A ROOM. SHARE THE CODE.": "OTVORI SOBU. PODELI KOD.", "HOST": "DOMAĆIN", "GUEST": "GOST",
    "PLAYER TO PLAYER. NO GAME SERVER.": "IGRAČ SA IGRAČEM. BEZ SERVERA.", "YOUR SCREEN, YOUR SHAPE": "TVOJ EKRAN, TVOJ OBLIK", "WIDESCREEN 16:9": "ŠIROKI EKRAN 16:9",
    "ORIGINAL 4:3": "ORIGINALNIH 4:3", "STRETCHED": "RAZVUČENO", "YOUR LOOK": "TVOJ STIL", "DISCO LIGHTS": "DISKO SVETLA", "NEON CLUB": "NEONSKI KLUB", "SEPIA": "SEPIJA",
    "TUBE MONITOR": "STARI MONITOR", "BIG PIXELS": "KRUPNI PIKSELI", "BLACK AND WHITE": "CRNO-BELO", "GLOW": "SJAJ", "8 CHAT ROOMS": "8 ČET-SOBA",
    "TOURNAMENTS": "TURNIRI", "SNOOKER": "SNUKER", "SLAM!": "SLAM!", "9-BALL": "9-BALL", "LINUX · WINDOWS": "LINUX · WINDOWS", "VULKAN · OPENGL": "VULKAN · OPENGL",
    "Unofficial remaster. Original game © 2003 Bulldog Interactive.": "Nezvanični remaster. Originalna igra © 2003 Bulldog Interactive.",
}


def T(s):
    return "" if lang == "none" else SR[s] if lang == "sr" else s


def title(f, t, text, y=905, size=92, dur=None, anchor="l", x=90):
    """Slides in, stays, and fades at the end of `dur`."""
    k = out(t / .35)
    if dur:
        k *= 1 - ease((t - dur + .25) / .25)
    write(f, T(text), (x - (1 - out(t / .35)) * 60, y), size, k, anchor)


def old_full(path, start=0):
    return Clip(path, start, (1440, 1080), (W, H))


BACK = None


def backdrop():
    global BACK
    if BACK is None:
        b = Image.open(n / "k_menu.png").convert("RGB").resize((240, 135)).filter(ImageFilter.GaussianBlur(14)).resize((W, H), Image.BICUBIC)
        BACK = (np.asarray(b, np.float32) * .5).astype(np.uint8)
    return BACK.copy()


def tags(f, x, k=1.0):
    if x > 260:
        chip(f, T("ORIGINAL 2003"), (14, 1010), OLD, 34, k)
    if x < W - 260:
        chip(f, T("REMASTER"), (W - 30, 1010), NEW, 34, k, "r")


# Each scene is a generator of frames; SOUND lists (seconds into the scene, sample, volume).
def s_intro():
    a = old_full(o / "o_login.mkv", 20)
    for i in range(78):
        f = np.zeros((H, W, 3), np.uint8)
        t = i / FPS
        write(f, "2003", (W / 2, 420), 220, out(t / .4) * (1 - ease((t - 1.05) / .25)), "c", OLD, (90, 60, 40))
        yield f
    m = old_full(o / "o_menu.mkv", 60)
    for i in range(120 + 108):
        f = a.next() if i < 108 else m.next()
        k = min(1, i / 14)
        f = (f * k).astype(np.uint8) if k < 1 else f
        chip(f, T("ORIGINAL · 2003"), (14, 1010), OLD, 34)
        yield f


def s_break():
    # Contact with the rack: frame 290 of the old film, 280 of the new one.
    lead, long = 84, 330
    a, b = old_full(o / "o_break.mkv", 290 - lead), Clip(n / "n_break.mp4", 280 - lead)
    for i in range(long):
        t = (i - lead) / FPS
        x = W * (1 - ease((t - .35) / .7))
        p, q = a.next(), b.next()
        f = p if x >= W else q if x <= 0 else slider(p, q, x)
        if x > 0:
            tags(f, x)
        title(f, t - .95, "TRICKSHOT IS BACK", 440, 170, 3.2, "c", W / 2)
        yield f


def s_menu():
    a, b = old_full(o / "o_menu.mkv"), Clip(n / "n_menu.mp4")
    for i in range(300):
        t = i / FPS
        x = W * (.86 - .72 * ease((t - .5) / 1.5) + .38 * ease((t - 2.5) / 1.2) - .7 * ease((t - 4.2) / .7))
        f = slider(a.next(), b.next(), x)
        tags(f, x)
        title(f, t - .2, "THE CLUB YOU REMEMBER", 850, 84, 2.2, "c", W / 2)
        title(f, t - 2.5, "IN FULL WIDESCREEN", 850, 84, 2.4, "c", W / 2)
        yield f


def s_fish():
    a, b = old_full(o / "o_chat.mkv", 505), Clip(n / "n_foyer.mp4", 10)
    for i in range(216):
        t = i / FPS
        x = 1720 - 760 * ease((t - .4) / 1.3) + 420 * ease((t - 1.9) / .7) - 1600 * ease((t - 2.8) / .7)
        f = slider(a.next(), b.next(), x)
        tags(f, x)
        title(f, t - .15, "THE SAME BOUNCER", 850, 84, 1.7)
        title(f, t - 1.9, "EVEN HARDER TO IGNORE", 850, 84, 1.7)
        yield f


def s_close():
    old = grab(o / "o_break.mkv", 250)
    new = Image.open(n / "k_rack.png").convert("RGB")
    for i in range(210):
        t = i / FPS
        z = 1.55 - .55 * out(t / 3.5)
        f = backdrop()
        cw, ch = 215 * z, 175 * z
        p = old.resize((860, 700), Image.NEAREST, (591.5 - cw / 2, 340.5 - ch / 2, 591.5 + cw / 2, 340.5 + ch / 2))
        cw, ch = 957 * z, 779 * z
        q = new.resize((860, 700), Image.BICUBIC, (2954.5 - cw / 2, 1075.5 - ch / 2, 2954.5 + cw / 2, 1075.5 + ch / 2), reducing_gap=2)
        d = int((1 - out(t / .5)) * 900)
        card(f, np.asarray(p)[:, min(d, 850):], (70, 200), OLD)
        q = np.asarray(q)[:, :max(860 - d, 10)]
        card(f, q, (1850 - q.shape[1], 200), NEW)
        chip(f, T("ORIGINAL 2003"), (500, 950), OLD, anchor="c")
        chip(f, T("REMASTER"), (1420, 950), NEW, anchor="c")
        title(f, t - .2, "DOWN TO THE LAST BALL", 50, 92, None, "c", W / 2)
        yield f


def s_snooker():
    a, b = Clip(o / "o_snooker.mkv", 187, (800, 600)), Clip(n / "n_snooker.mp4", 121, (1000, 562))
    for i in range(210):
        t = i / FPS
        f = backdrop()
        card(f, a.next(), (40, 240), OLD)
        card(f, b.next(), (880, 259), NEW)
        chip(f, T("ORIGINAL 2003"), (440, 875), OLD, anchor="c")
        chip(f, T("REMASTER"), (1380, 875), NEW, anchor="c")
        title(f, t - .1, "SAME RULES. SAME RIVALS.", 60, 92, None, "c", W / 2)
        title(f, t - .9, "PHYSICS REBUILT FROM THE ORIGINAL", 965, 56, None, "c", W / 2)
        yield f


def s_online():
    a = Clip(n / "r_open.mp4", 0)
    for i in range(132):
        t = i / FPS
        f = a.next()
        if t > .5:  # closer to the code
            z = 1 + .55 * ease((t - .5) / .9)
            w, h = W / z, H / z
            cx, cy = 960 - 90 * (z - 1), 540 - 330 * (z - 1)
            f = np.asarray(Image.fromarray(f).resize((W, H), Image.BICUBIC, (cx - w / 2, max(cy - h / 2, 0), cx + w / 2, max(cy - h / 2, 0) + h))).copy()
        title(f, t, "NEW: PLAY ONLINE", 780, 130, 1.1)
        title(f, t - 1.05, "OPEN A ROOM. SHARE THE CODE.", 850, 92, None)
        yield f
    # From the code being typed to the break; the slow middle runs faster.
    parts = [(0, 3.0, 66, True), (190, 3.0, 115, True), (PLAY - 130, 1.0, 250, False)]
    for start, speed, long, near in parts:
        # In the room only its middle is shown, large enough to read.
        a, b = (Clip(n / x, start, (900, 506), speed=speed, cut="1120:630:400:315" if near else None) for x in ("r_join.mp4", "r_join_b.mp4"))
        for i in range(long):
            f = backdrop()
            card(f, a.next(), (40, 300), NEW)
            card(f, b.next(), (980, 300), (255, 208, 64))
            chip(f, T("HOST"), (490, 840), NEW, anchor="c")
            chip(f, T("GUEST"), (1430, 840), (255, 208, 64), anchor="c")
            write(f, T("PLAYER TO PLAYER. NO GAME SERVER."), (W / 2, 110), 92, 1, "c")
            yield f
        a.close(); b.close()


PLAY = 0  # set below: the frame of the guest's break


def s_views():
    a = Clip(n / "n_views.mp4", 105)
    marks = [(0, "WIDESCREEN 16:9"), (VIEW, "ORIGINAL 4:3"), (VIEW + 96, "STRETCHED"), (VIEW + 192, "WIDESCREEN 16:9")]
    for i in range(330):
        f = a.next()
        at, name = [m for m in marks if m[0] <= i][-1]
        title(f, i / FPS, "YOUR SCREEN, YOUR SHAPE", 225, 84, 5.4, "c", W / 2)
        title(f, (i - at) / FPS + .1, name, 850, 110, None, "c", W / 2)
        yield f


VIEW = 192 - 105 + 2


def s_looks():
    a = Clip(n / "n_filters.mp4", 100)
    first = 18 + 2 + 114 - 100
    marks = [(0, "DISCO LIGHTS")] + [(first + 48 * k, x) for k, x in enumerate(["NEON CLUB", "SEPIA", "TUBE MONITOR", "BIG PIXELS", "BLACK AND WHITE", "GLOW"])]
    for i in range(first + 48 * 5 + 78):
        f = a.next()
        at, name = [m for m in marks if m[0] <= i][-1]
        title(f, (i - at) / FPS + .12, name, 850, 130, None, "c", W / 2)
        yield f


MONT = [("n_f3.mp4", 0, 30, "8 CHAT ROOMS"), ("n_f4.mp4", 0, 30, "8 CHAT ROOMS"), ("n_f7.mp4", 0, 30, "8 CHAT ROOMS"), ("n_f2.mp4", 0, 30, "8 CHAT ROOMS"), ("n_chat.mp4", 100, 54, "8 CHAT ROOMS"),
        ("n_cup.mp4", 0, 72, "TOURNAMENTS"), ("n_nine.mp4", 128, 90, "9-BALL"), ("n_slam.mp4", 14, 108, "SLAM!")]


def s_mix():
    was, since = None, 0
    for name, start, long, text in MONT:
        a = Clip(n / name, start)
        for i in range(long):
            f = a.next()
            k = 1 + .05 * i / long  # a slow push in
            w, h = W / k, H / k
            f = np.asarray(Image.fromarray(f).resize((W, H), Image.BILINEAR, ((W - w) / 2, (H - h) / 2, (W + w) / 2, (H + h) / 2))).copy()
            if text != was:
                was, since = text, 0
            title(f, since / FPS, text, 850, 130, None)
            since += 1
            yield f
        a.close()


def s_end():
    a = Clip(n / "n_filters.mp4", 395, speed=.35)
    logo = Image.open(n / "k_menu.png").convert("RGB")
    logo = logo.crop((900, 120, 2940, 380)).resize((1530, 195), Image.LANCZOS)
    art = np.asarray(logo, np.float32)
    # The logo without the purple around it: warm colours and its dark rim stay.
    warm = np.clip((art[..., 0] + art[..., 1] * .6 - art[..., 2] * 1.6 - 10) / 50, 0, 1)
    m = Image.fromarray((warm * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.GaussianBlur(1.6))
    cover = np.asarray(m, np.float32)[..., None] / 255
    for i in range(330):
        t = i / FPS
        f = np.asarray(Image.fromarray(a.next()).resize((480, 270)).filter(ImageFilter.GaussianBlur(5)).resize((W, H), Image.BILINEAR)).copy()
        f = (f * (.5 * min(1, t / .4))).astype(np.uint8)
        paste(f, art * cover, cover, (W - 1530) / 2, 300 - 30 * (1 - out(t / .6)), out(t / .5))
        title(f, t - .3, "REMASTER", 505, 120, None, "c", W / 2)
        title(f, t - .8, "LINUX · WINDOWS", 690, 72, None, "c", W / 2)
        title(f, t - 1.1, "VULKAN · OPENGL", 785, 52, None, "c", W / 2)
        write(f, T("Unofficial remaster. Original game © 2003 Bulldog Interactive."), (W / 2, 985), 34, ease((t - 1.4) / .4), "c", (200, 190, 215), heavy=False)
        k = 1 - ease((t - 4.8) / .65)
        yield f if k >= 1 else (f * k).astype(np.uint8)


SCENES = dict(intro=s_intro, brk=s_break, menu=s_menu, fish=s_fish, close=s_close, snooker=s_snooker, online=s_online, views=s_views, looks=s_looks, mix=s_mix, end=s_end)


def marks():
    """When the balls first move in the online break."""
    global PLAY
    p = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(n / "r_join.mp4"), "-vf", "scale=480:270", "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True).stdout
    a = np.frombuffer(p, np.uint8).reshape(-1, 270, 480)[:, 85:185, 330:410].astype(int)
    d = np.abs(np.diff(a, axis=0)).mean(axis=(1, 2))
    # The screen change to the table comes first and is far bigger.
    table = int(np.argmax(d))
    PLAY = table + 5 + int(np.argmax(d[table + 5:]))
    return PLAY


def draw(job):
    global PLAY
    name, PLAY = job
    to = work / f"{lang}-{name}.mp4"
    p = subprocess.Popen(["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-r", "60", "-s", f"{W}x{H}", "-i", "-",
                          "-vf", "scale=out_color_matrix=bt709:out_range=tv", "-c:v", "libx264", "-threads", "2", "-preset", "veryfast", "-crf", "11",
                          "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", str(to)], stdin=subprocess.PIPE)
    k = 0
    for f in SCENES[name]():
        # A short flash on the cut keeps the pace.
        if k < 7 and name not in ("intro", "end"):
            f = np.clip(f + np.float32((205, 170, 255)) * .5 * (1 - k / 7) ** 2, 0, 255).astype(np.uint8)
        p.stdin.write(np.ascontiguousarray(f).tobytes())
        k += 1
    p.stdin.close()
    assert p.wait() == 0
    return name, k


def heard(clip, start, long, at, gain=1.0):
    """Sounds of a filmed clip between two of its frames, moved to where they play in the trailer."""
    r = []
    for l in open(n / f"{clip}.txt"):
        k, name, v = l.split()
        if start <= int(k) < start + long:
            r.append((at + (int(k) - start) / FPS, name, float(v) * gain))
    return r


def sound(lengths):
    at, t = {}, 0
    for name in SCENES:
        at[name] = t
        t += lengths[name] / FPS
    ev = []
    ev += [(at["intro"] + .05, "strikeball", .5), (at["intro"] + 1.3, "poolstop", .35), (at["intro"] + 78 / FPS + 1.8, "click", .5)]
    ev += heard("n_break", 196, 330, at["brk"])
    for s, x in (("menu", 0), ("fish", 0), ("close", 0), ("snooker", 0), ("online", 0), ("views", 0), ("looks", 0), ("mix", 0), ("end", 0)):
        ev += [(at[s], "poolwhack", .55), (at[s], "strikeball", .45)]
    ev += [(at["menu"] + 2.5, "ball2ball", .5), (at["fish"] + 1.9, "ball2ball", .5), (at["close"] + .3, "ball2ball", .4)]
    ev += heard("n_menu", 0, 300, at["menu"])
    ev += heard("n_snooker", 121, 210, at["snooker"])
    ev += heard("r_open", 0, 132, at["online"])
    q = at["online"] + 132 / FPS
    ev += [(q, "ball2ball", .6), (q + 66 / FPS, "tick", .6)]
    ev += heard("r_join", PLAY - 130, 250, q + 181 / FPS)
    ev += heard("n_views", 105, 330, at["views"])
    ev += [(at["views"] + (VIEW + 96 * k) / FPS, "click", .7) for k in range(3)]
    ev += heard("n_filters", 100, 400, at["looks"], .9)
    ev += [(at["looks"] + (34 + 48 * k) / FPS, "click", .7) for k in range(6)]
    q = at["mix"]
    for name, start, long, _ in MONT:
        if q > at["mix"]:
            ev.append((q, "ball2ball", .8))
        if name in ("n_nine.mp4", "n_slam.mp4"):
            ev += heard(name[:-4], start, long, q)
        q += long / FPS
    ev += [(at["end"] + .3, "poolpot", .7), (at["end"] + .5, "explo", .45), (at["end"] + 1.6, "firework", .35), (at["end"] + 2.7, "explo", .3), (at["end"] + 3.6, "firework", .25)]
    rate = 48000
    mix = np.zeros((int(t * rate) + rate, 2), np.float32)
    clips = {}
    rng = np.random.default_rng(3)
    for when, name, v in ev:
        if name not in clips:
            with wave.open(f"data/sound/{name}.wav") as w:
                d = np.frombuffer(w.readframes(w.getnframes()), np.int16).reshape(-1, w.getnchannels()).astype(np.float32).mean(1) / 32768
                m = int(len(d) * rate / w.getframerate())
                clips[name] = np.interp(np.arange(m) * w.getframerate() / rate, np.arange(len(d)), d)
        d = clips[name]
        i = int(when * rate)
        d = d[:max(len(mix) - i, 0)]
        side = rng.uniform(-.25, .25)
        mix[i:i + len(d), 0] += d * v * (1 - max(side, 0))
        mix[i:i + len(d), 1] += d * v * (1 + min(side, 0))
    # A small room around the dry samples.
    room = np.zeros_like(mix)
    for ms, g in ((23, .22), (41, .17), (67, .13), (101, .09), (149, .06), (211, .04)):
        k = rate * ms // 1000
        room[k:] += mix[:-k, ::-1] * g
    mix = (mix + room)[:int(t * rate)]
    fade = np.minimum(1, np.arange(len(mix))[::-1] / (rate * .7))[:, None]
    # Quiet clicks come up, the big breaks stay whole.
    level = np.abs(mix).max(1)
    k = rate // 100
    held = np.repeat(level[:len(level) // k * k].reshape(-1, k).max(1), k)
    held = np.pad(held, (0, len(mix) - len(held)))
    held = np.convolve(held, np.ones(k * 4) / (k * 4), 'same')
    mix = np.tanh(mix * (np.maximum(held, .03) ** -.45)[:, None] * fade * .9)
    mix *= .74 / max(np.abs(mix).max(), 1e-6)
    with wave.open(str(work / f"{lang}.wav"), "wb") as w:
        w.setnchannels(2); w.setsampwidth(2); w.setframerate(rate)
        w.writeframes((mix * 32767).astype(np.int16).tobytes())
    return t


if __name__ == "__main__":
    work.mkdir(parents=True, exist_ok=True)
    only = sys.argv[5:] or list(SCENES)
    marks()
    print("online break at", PLAY)
    with ProcessPoolExecutor(4) as pool:
        done = dict(pool.map(draw, [(x, PLAY) for x in only]))
    print(done)
    # Scenes drawn earlier are kept, so one can be drawn again by itself.
    book = work / f"{lang}.json"
    done = (json.loads(book.read_text()) if book.exists() else {}) | done
    book.write_text(json.dumps(done))
    if len(done) == len(SCENES):
        t = sound(done)
        (work / f"{lang}.txt").write_text("".join(f"file '{work.resolve()}/{lang}-{x}.mp4'\n" for x in SCENES))
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", str(work / f"{lang}.txt"), "-i", str(work / f"{lang}.wav"),
                        "-c:v", "libx264", "-preset", "medium", "-crf", "17", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
                        "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart", "-shortest", target], check=True)
        print(f"{t:.1f} s -> {target}")

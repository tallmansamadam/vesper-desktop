"""
gen_scene_tiles.py - Draw the Halloween, Christmas and Survival Horror tiles,
and one for each two-wall scene.

Original artwork, drawn here rather than fetched (compare fetch_photos.py), so
it can be redistributed with the app. Each is painted large and scaled down
for clean edges, and darkened along the bottom so the name stays legible.

Run:   python gen_scene_tiles.py        (needs Pillow)
"""

import math
import os
import random

from PIL import Image, ImageChops, ImageDraw, ImageFilter

from scenes import SCENES, wall_light

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "images")
W, H = 1216, 672          # painted size
TW, TH = 304, 168         # tile size (2x the grid tile, for sharp displays)


def vgrad(stops):
    im = Image.new("RGB", (1, H))
    for y in range(H):
        f = y / (H - 1) * (len(stops) - 1)
        i = min(int(f), len(stops) - 2)
        t = f - i
        im.putpixel((0, y), tuple(int(a + (b - a) * t) for a, b in zip(stops[i], stops[i + 1])))
    return im.resize((W, H))


def glow(im, draw_fn, blur, strength=1.0):
    """Add light: whatever draw_fn paints, blurred, screened over the image."""
    layer = Image.new("RGB", (W, H))
    draw_fn(ImageDraw.Draw(layer))
    layer = layer.filter(ImageFilter.GaussianBlur(blur))
    if strength != 1.0:
        layer = layer.point(lambda v: min(255, int(v * strength)))
    return ImageChops.screen(im, layer)


def disc(d, x, y, r, c):
    d.ellipse((x - r, y - r, x + r, y + r), fill=c)


def finish(im, name):
    shade = Image.new("L", (1, H))
    for y in range(H):
        shade.putpixel((0, y), int(255 * (1 - 0.6 * max(0.0, (y / H - 0.62) / 0.38))))
    shade = shade.resize((W, H))
    im = ImageChops.multiply(im, Image.merge("RGB", (shade,) * 3))
    im.resize((TW, TH), Image.LANCZOS).save(os.path.join(OUT, name + ".png"))


def bat(d, x, y, s, c):
    pts = [(-10, -2), (-7, -6), (-4, -2), (-1.5, -2), (-1, -5), (0, -3.5), (1, -5), (1.5, -2),
           (4, -2), (7, -6), (10, -2), (7, -1), (5, 2), (2.5, 1), (0, 5), (-2.5, 1), (-5, 2), (-7, -1)]
    d.polygon([(x + a * s, y + b * s) for a, b in pts], fill=c)


def halloween():
    im = vgrad([(22, 6, 48), (74, 18, 98), (196, 70, 30), (255, 140, 30)])
    im = glow(im, lambda d: disc(d, 840, 230, 190, (255, 150, 50)), 70)
    d = ImageDraw.Draw(im)
    disc(d, 840, 230, 150, (255, 214, 130))
    for x, y, r in [(790, 190, 26), (880, 270, 34), (850, 160, 16), (780, 285, 14)]:
        disc(d, x, y, r, (244, 192, 102))
    ink = (16, 5, 26)
    # hill and haunted house against the moon
    d.ellipse((430, 400, 1380, 1100), fill=ink)
    d.rectangle((760, 300, 900, 450), fill=ink)
    d.polygon([(738, 304), (830, 208), (922, 304)], fill=ink)
    d.rectangle((890, 250, 955, 450), fill=ink)
    d.polygon([(876, 256), (922, 130), (969, 256)], fill=ink)
    d.rectangle((785, 225, 805, 275), fill=ink)
    windows = [(790, 335, 818, 378), (845, 335, 873, 378), (911, 285, 934, 322)]
    for w in windows:
        d.rectangle(w, fill=(255, 190, 60))
        mx = (w[0] + w[2]) // 2
        d.line((mx, w[1], mx, w[3]), fill=ink, width=4)
    im = glow(im, lambda g: [g.rectangle(w, fill=(255, 150, 30)) for w in windows], 12)
    d = ImageDraw.Draw(im)
    # bare tree
    def branch(x, y, a, l, w):
        if l < 16:
            return
        x2, y2 = x + math.cos(a) * l, y + math.sin(a) * l
        d.line((x, y, x2, y2), fill=ink, width=max(2, int(w)))
        branch(x2, y2, a - 0.48, l * 0.72, w * 0.62)
        branch(x2, y2, a + 0.40, l * 0.70, w * 0.62)
    branch(1110, 500, -1.65, 120, 26)
    for x, y, s in [(560, 130, 6), (650, 210, 4), (470, 235, 3.5), (1030, 95, 4.5)]:
        bat(d, x, y, s, ink)
    d.rectangle((0, 560, W, H), fill=ink)
    # jack-o'-lantern
    cx, cy = 260, 420
    im = glow(im, lambda g: disc(g, cx, cy, 230, (200, 80, 0)), 70, 0.8)
    d = ImageDraw.Draw(im)
    for dx, rx, c in [(-112, 88, (190, 70, 6)), (112, 88, (190, 70, 6)),
                      (-62, 92, (222, 92, 10)), (62, 92, (222, 92, 10)), (0, 84, (246, 116, 18))]:
        d.ellipse((cx + dx - rx, cy - 150, cx + dx + rx, cy + 150), fill=c)
    d.polygon([(cx - 22, cy - 138), (cx - 14, cy - 205), (cx + 34, cy - 222), (cx + 22, cy - 138)],
              fill=(62, 84, 24))
    def face(g, c):
        g.polygon([(cx - 120, cy - 22), (cx - 74, cy - 88), (cx - 34, cy - 18)], fill=c)
        g.polygon([(cx + 120, cy - 22), (cx + 74, cy - 88), (cx + 34, cy - 18)], fill=c)
        g.polygon([(cx - 18, cy + 20), (cx, cy - 14), (cx + 18, cy + 20)], fill=c)
        g.polygon([(cx - 130, cy + 32), (cx - 84, cy + 62), (cx - 62, cy + 40), (cx - 34, cy + 72),
                   (cx, cy + 50), (cx + 34, cy + 72), (cx + 62, cy + 40), (cx + 84, cy + 62),
                   (cx + 130, cy + 32), (cx + 92, cy + 98), (cx + 40, cy + 92), (cx + 18, cy + 118),
                   (cx - 18, cy + 118), (cx - 40, cy + 92), (cx - 92, cy + 98)], fill=c)
    face(d, (255, 232, 120))
    im = glow(im, lambda g: face(g, (255, 170, 30)), 16)
    finish(im, "halloween")


def christmas():
    rng = random.Random(12)
    im = vgrad([(6, 14, 44), (16, 40, 92), (44, 84, 140), (120, 150, 190)])
    d = ImageDraw.Draw(im)
    for _ in range(90):
        disc(d, rng.randrange(W), rng.randrange(330), rng.choice([2, 2, 3, 4]), (220, 230, 255))
    for x, h in [(40, 190), (150, 240), (980, 250), (1090, 200), (1180, 260), (560, 170), (470, 130)]:
        for k in range(3):
            y = 470 - h + k * h * 0.24
            w = 34 + k * 24
            d.polygon([(x, y), (x - w, y + h * 0.42), (x + w, y + h * 0.42)], fill=(14, 38, 62))
    d.ellipse((-300, 430, 820, 900), fill=(206, 222, 245))
    d.ellipse((480, 450, 1600, 900), fill=(226, 236, 252))
    # cabin
    d.rectangle((760, 372, 1010, 520), fill=(78, 42, 28))
    for y in range(392, 520, 22):
        d.line((760, y, 1010, y), fill=(58, 30, 20), width=5)
    d.polygon([(726, 380), (885, 262), (1044, 380)], fill=(240, 246, 255))
    d.polygon([(770, 380), (885, 296), (1000, 380)], fill=(96, 54, 36))
    d.rectangle((938, 262, 972, 330), fill=(88, 48, 36))
    d.rectangle((932, 252, 978, 268), fill=(240, 246, 255))
    win = [(790, 412, 846, 466), (924, 412, 980, 466)]
    for w in win:
        d.rectangle(w, fill=(255, 206, 104))
        d.line(((w[0] + w[2]) // 2, w[1], (w[0] + w[2]) // 2, w[3]), fill=(78, 42, 28), width=5)
        d.line((w[0], (w[1] + w[3]) // 2, w[2], (w[1] + w[3]) // 2), fill=(78, 42, 28), width=5)
    d.rectangle((862, 424, 908, 520), fill=(150, 30, 32))
    im = glow(im, lambda g: [g.rectangle(w, fill=(255, 160, 50)) for w in win], 22)
    d = ImageDraw.Draw(im)
    # the tree
    cx, top = 330, 88
    d.rectangle((cx - 24, 540, cx + 24, 600), fill=(74, 44, 28))
    tiers = [(top, 210, 112), (top + 100, 330, 158), (top + 210, 462, 206)]
    for i, (a, b, w) in enumerate(reversed(tiers)):
        shade = (16 + i * 6, 88 + i * 14, 50 + i * 8)
        d.polygon([(cx, a), (cx - w, b + 70), (cx - w * 0.5, b + 52), (cx, b + 78),
                   (cx + w * 0.5, b + 52), (cx + w, b + 70)], fill=shade)
        for side in (-1, 1):
            d.line([(cx + side * w * 0.12, a + 52), (cx + side * w * 0.98, b + 66)],
                   fill=(232, 242, 255), width=9)
    cols = [(255, 40, 40), (255, 205, 80), (60, 255, 110), (255, 120, 40), (90, 170, 255)]
    bulbs = []
    for row, (y, half) in enumerate([(205, 52), (262, 84), (330, 98), (390, 136), (455, 140), (508, 172)]):
        n = 3 + row
        for j in range(n):
            t = j / (n - 1)
            bulbs.append((cx - half + 2 * half * t, y + 20 * math.sin(math.pi * t), cols[(row * 2 + j) % 5]))
    im = glow(im, lambda g: [disc(g, x, y, 22, c) for x, y, c in bulbs], 15, 1.25)
    d = ImageDraw.Draw(im)
    for x, y, c in bulbs:
        disc(d, x, y, 10, tuple(min(255, v + 90) for v in c))
    star = []
    for i in range(10):
        r = 50 if i % 2 == 0 else 21
        a = -math.pi / 2 + i * math.pi / 5
        star.append((cx + r * math.cos(a), top + r * math.sin(a)))
    im = glow(im, lambda g: disc(g, cx, top, 70, (255, 190, 60)), 34)
    ImageDraw.Draw(im).polygon(star, fill=(255, 236, 150))
    d = ImageDraw.Draw(im)
    for _ in range(130):
        disc(d, rng.randrange(W), rng.randrange(H), rng.choice([3, 4, 5, 7]), (244, 248, 255))
    finish(im, "christmas")


def survival_horror():
    rng = random.Random(7)
    im = Image.new("RGB", (W, H), (6, 8, 9))
    d = ImageDraw.Draw(im)
    vx, vy = 640, 300
    # a corridor: nested frames, dimmer and greener toward the viewer
    n = 9
    for i in range(n):
        f = (1 - i / n) ** 1.7
        hw, hh = 60 + 760 * f, 78 + 520 * f
        box = (vx - hw, vy - hh, vx + hw, vy + hh * 0.92)
        k = i / (n - 1)
        wall = (int(14 + 70 * k ** 2), int(22 + 16 * k), int(20 + 8 * k))
        d.rectangle(box, fill=wall)
        d.polygon([(vx - hw, box[3]), (vx + hw, box[3]), (vx + hw * 0.7, box[3] - hh * 0.28),
                   (vx - hw * 0.7, box[3] - hh * 0.28)], fill=tuple(int(v * 0.62) for v in wall))
        d.rectangle(box, outline=(5, 8, 8), width=int(3 + 9 * f))
    # doors down the walls
    for side in (-1, 1):
        for a, b in [(0.62, 0.44), (0.30, 0.21)]:
            xa, xb = vx + side * (60 + 760 * a), vx + side * (60 + 760 * b)
            ya, yb = 78 + 520 * a, 78 + 520 * b
            d.polygon([(xa, vy - ya * 0.45), (xb, vy - yb * 0.45), (xb, vy + yb * 0.88), (xa, vy + ya * 0.88)],
                      fill=(4, 7, 7))
    # the far doorway, lit red
    door = (vx - 62, vy - 92, vx + 62, vy + 76)
    im = glow(im, lambda g: g.rectangle((vx - 150, vy - 170, vx + 150, vy + 130), fill=(190, 6, 6)), 95, 1.15)
    im = glow(im, lambda g: g.polygon([(vx - 60, vy + 70), (vx + 60, vy + 70), (vx + 330, H), (vx - 330, H)],
                                      fill=(130, 6, 4)), 42)
    d = ImageDraw.Draw(im)
    d.rectangle(door, fill=(226, 26, 16))
    im = glow(im, lambda g: g.rectangle(door, fill=(255, 30, 10)), 24)
    d = ImageDraw.Draw(im)
    # someone is standing in it
    ink = (5, 2, 3)
    d.ellipse((vx - 15, vy - 62, vx + 15, vy - 26), fill=ink)
    d.polygon([(vx - 11, vy - 32), (vx + 11, vy - 32), (vx + 32, vy - 14), (vx + 36, vy + 50), (vx + 27, vy + 50),
               (vx + 19, vy + 6), (vx + 17, vy + 78), (vx + 3, vy + 78), (vx, vy + 34), (vx - 3, vy + 78),
               (vx - 17, vy + 78), (vx - 19, vy + 6), (vx - 27, vy + 56), (vx - 36, vy + 56), (vx - 32, vy - 14)],
              fill=ink)
    im = glow(im, lambda g: g.polygon([(vx - 30, vy + 80), (vx + 30, vy + 80), (vx + 90, H), (vx - 90, H)],
                                      fill=(0, 0, 0)), 8)
    # one dying tube overhead, sickly green
    tube = [(420, 40), (560, 112), (554, 124), (404, 56)]
    im = glow(im, lambda g: g.polygon(tube, fill=(150, 255, 150)), 55, 1.6)
    im = glow(im, lambda g: g.polygon(tube, fill=(170, 255, 170)), 12)
    ImageDraw.Draw(im).polygon(tube, fill=(226, 255, 220))
    # grain, like a bad camera
    noise = Image.new("L", (W // 4, H // 4))
    noise.putdata([rng.randrange(26) for _ in range((W // 4) * (H // 4))])
    noise = noise.resize((W, H), Image.BILINEAR)
    im = ImageChops.screen(im, Image.merge("RGB", (noise,) * 3))
    finish(im, "survival_horror")


def two_walls(scene):
    """The room itself, seen from one end: each sconce throws its real colour."""
    far_l, far_r, top, bottom = 440, 776, 210, 400     # the end wall
    im = Image.new("RGB", (W, H), (9, 9, 13))
    d = ImageDraw.Draw(im)
    left = [(0, -60), (far_l, top), (far_l, bottom), (0, 640)]
    right = [(W - x, y) for x, y in left]
    floor = [(0, 640), (far_l, bottom), (far_r, bottom), (W, 640), (W, H), (0, H)]
    d.polygon(left, fill=(30, 29, 35))
    d.polygon(right, fill=(30, 29, 35))
    d.rectangle((far_l, top, far_r, bottom), fill=(20, 20, 26))
    d.polygon(floor, fill=(16, 14, 17))

    sconces = []
    for slot in range(8):
        rgb, pct = wall_light(scene, slot)
        # Relative levels only: a dim scene should still have a readable tile.
        level = 0.35 + 0.65 * pct / scene["pct"]
        x, s = [(80, 1.0), (215, 0.74), (322, 0.54), (402, 0.40)][slot % 4]
        hue = tuple(int(v * 255 / max(rgb) * level) for v in rgb)
        sconces.append((x if slot < 4 else W - x, s, hue))

    light = Image.new("RGB", (W, H))
    for x, s, c in sconces:
        def beams(g):
            g.polygon([(x, 290), (x - 95 * s, 290 - 330 * s), (x + 95 * s, 290 - 330 * s)], fill=c)
            g.polygon([(x, 290), (x - 95 * s, 290 + 330 * s), (x + 95 * s, 290 + 330 * s)], fill=c)
        light = glow(light, beams, 26 * s, 1.1)
        light = glow(light, lambda g: disc(g, x, 290, 105 * s, c), 48 * s, 0.9)
    im = ImageChops.screen(im, light)
    # a soft reflection down the floorboards
    im = glow(im, lambda g: [g.ellipse((x - 150 * s, 290 + 330 * s, x + 150 * s, 290 + 410 * s),
                                       fill=tuple(v // 2 for v in c)) for x, s, c in sconces], 34)
    d = ImageDraw.Draw(im)
    for x, s, c in sconces:
        d.rounded_rectangle((x - 13 * s, 290 - 38 * s, x + 13 * s, 290 + 38 * s), 8 * s,
                            fill=tuple(int(v + (255 - v) * 0.6) for v in c))
    finish(im, scene["name"].lower().replace(" ", "_"))


if __name__ == "__main__":
    halloween()
    christmas()
    survival_horror()
    for sc in SCENES:
        if sc["kind"] == "walls":
            two_walls(sc)

"""
gen_anime_tiles.py - Draw the anime-style tiles for the two-wall and holiday scenes.

Original artwork, drawn here rather than fetched (compare fetch_photos.py), so
it can be redistributed with the app. The two-wall tiles are lit in the colours
their scene puts on the walls: the first wall from the left, the second from
the right.

Run:   python gen_anime_tiles.py [scene name ...]        (needs Pillow, numpy)
"""

import math
import random
import sys

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageEnhance, ImageFilter

import gen_scene_tiles
from gen_scene_tiles import H, W, disc, finish, glow, vgrad


# --- drawing helpers --------------------------------------------------------

def curve(pts, closed=True, steps=10):
    """Smooth line through pts. Give a point a third item to make it a sharp tip."""
    p = []
    for q in pts:
        p += [q[:2]] * (2 if len(q) > 2 else 1)
    n, out = len(p), []
    for i in range(n if closed else n - 1):
        a, b, c, d = ((p[(i + k) % n] if closed else p[min(max(i + k, 0), n - 1)]) for k in (-1, 0, 1, 2))
        if b == c:
            continue
        for s in range(steps):
            t = s / steps
            out.append(tuple(0.5 * (2 * b[j] + (c[j] - a[j]) * t + (2 * a[j] - 5 * b[j] + 4 * c[j] - d[j]) * t * t
                                    + (3 * b[j] - a[j] - 3 * c[j] + d[j]) * t ** 3) for j in (0, 1)))
    if not closed:
        out.append(p[-1])
    return out


def mix(a, b, t):
    return tuple(int(x + (y - x) * t) for x, y in zip(a, b))


def hgrad(a, b):
    im = Image.new("RGB", (W, 1))
    for x in range(W):
        im.putpixel((x, 0), mix(a, b, x / (W - 1)))
    return im.resize((W, H))


def cloud(im, x, y, s, light, dark, rng):
    """A piled-up summer cumulus: shaded puffs, then lit ones up and to the left."""
    puffs = [(rng.uniform(-1, 1), rng.random()) for _ in range(26)]
    d = ImageDraw.Draw(im)
    for shade, dx, dy, k in ((dark, 0, 0, 1.0), (mix(dark, light, 0.55), -10, -12, 0.86), (light, -20, -26, 0.62)):
        for u, v in puffs:
            r = s * (0.20 + 0.20 * (1 - abs(u))) * k
            disc(d, x + u * s + dx * s / 160, y - v * s * 0.75 * (1 - abs(u)) + dy * s / 160, r, shade)


def sparkle(im, pts, c):
    def star(g):
        for x, y, r in pts:
            g.polygon([(x, y - r), (x + r * .16, y - r * .16), (x + r, y), (x + r * .16, y + r * .16),
                       (x, y + r), (x - r * .16, y + r * .16), (x - r, y), (x - r * .16, y - r * .16)], fill=c)
    im = glow(im, star, 7, 1.6)
    star(ImageDraw.Draw(im))
    return im


def bokeh(im, rng, colours, n, box, r=(8, 30), blur=5):
    def dots(g):
        for _ in range(n):
            c = rng.choice(colours)
            disc(g, rng.uniform(box[0], box[2]), rng.uniform(box[1], box[3]), rng.uniform(*r),
                 mix((0, 0, 0), c, rng.uniform(.25, .7)))
    return glow(im, dots, blur)


def paint(im, brushes=(44, 24, 11), seed=1):
    """Repaint the picture in brush strokes: broad ones first, then finer ones
    only where the broad ones lost something. Strokes follow the contours."""
    rng = np.random.default_rng(seed)
    out = im.filter(ImageFilter.GaussianBlur(brushes[0] / 2))
    for w in brushes:
        ref = im.filter(ImageFilter.GaussianBlur(w / 4))
        src = np.asarray(ref).astype(float)
        lum = np.asarray(ref.convert("L").filter(ImageFilter.GaussianBlur(w / 2))).astype(float)
        gy, gx = np.gradient(lum)
        err = np.abs(src - np.asarray(out)).sum(2)
        step = max(3, int(w * .55))
        ys, xs = np.mgrid[0:H:step, 0:W:step]
        pts = np.stack([xs.ravel(), ys.ravel()], 1) + rng.integers(-step // 2, step // 2 + 1, (xs.size, 2))
        pts = np.clip(pts, 0, (W - 1, H - 1))
        rng.shuffle(pts)
        d = ImageDraw.Draw(out)
        for x, y in pts:
            if w != brushes[0] and err[y, x] < 26:
                continue
            u, v = -gy[y, x], gx[y, x]
            m = math.hypot(u, v)
            a = math.atan2(v, u) if m > .15 else .5 + rng.normal(0, .5)
            a += rng.normal(0, .16)
            n = w * rng.uniform(.8, 1.9)
            c = tuple(int(q) for q in np.clip(src[y, x] * rng.normal(1, .055) + rng.normal(0, 3.5, 3), 0, 255))
            dx, dy, r = math.cos(a) * n, math.sin(a) * n, w * .3
            d.line((x - dx, y - dy, x + dx, y + dy), fill=c, width=max(2, int(w * .6)))
            disc(d, x - dx, y - dy, r, c)
            disc(d, x + dx, y + dy, r, c)
    return out


def backdrop(im):
    """The scenery: lightly brushed and a touch out of focus behind the figure."""
    return Image.blend(im, paint(im, (18, 9)), .5).filter(ImageFilter.GaussianBlur(2))


def grade(im):
    """The finish the fetched tiles share: bloom, deep shadows, rich colour."""
    im = Image.blend(im, paint(im, (9, 5), 9), .3)
    hot = im.point(lambda v: max(0, v - 120) * 2)
    im = ImageChops.screen(im, hot.filter(ImageFilter.GaussianBlur(34)).point(lambda v: int(v * .38)))
    a = np.asarray(im).astype(float) / 255
    a = a * .62 + .38 * a * a * (3 - 2 * a)              # a gentle S-curve
    yy, xx = np.mgrid[0:H, 0:W]
    a *= (1 - .42 * np.clip(np.hypot((xx - W / 2) / W, (yy - H * .45) / H) * 1.5 - .28, 0, 1))[..., None]
    a *= (1 - .34 * np.clip((yy / H - .45) / .55, 0, 1))[..., None]
    im = Image.fromarray((np.clip(a, 0, 1) * 255).astype("uint8"))
    return ImageEnhance.Color(im).enhance(1.14)


def place(im, layer, left, right, ink=(18, 12, 26), edge=3):
    """Put a character on the picture, modelled by coloured light from each
    side: airbrushed volume, a glow on the lit edges, a soft dark contour."""
    a = layer.getchannel("A")
    im.paste(mix(ink, right, .12), (0, 0), a.filter(ImageFilter.MaxFilter(edge)).filter(ImageFilter.GaussianBlur(2)))
    body = np.asarray(layer.convert("RGB")).astype(float) / 255
    al = np.asarray(a).astype(float) / 255
    form = np.zeros((H, W))
    side = np.zeros((H, W))
    for r, k in ((14, .4), (40, .6)):
        b = np.asarray(a.filter(ImageFilter.GaussianBlur(r))).astype(float) / 255
        form += k * np.clip(b * 2 - 1, 0, 1)
        side += k * np.gradient(b, axis=1) * r * 2.2
    lc, rc = np.array(left) / 255, np.array(right) / 255
    yy = np.mgrid[0:H, 0:W][0] / H
    shade = (.50 + .44 * form) * (1.08 - .34 * yy)
    lit = body * shade[..., None]
    lit *= 1 - .20 * (1 - (lc + rc) / 2)                       # ambient tint
    for c, s in ((lc, np.clip(side, 0, 1)), (rc, np.clip(-side, 0, 1))):
        lit += s[..., None] * c * (.10 + .62 * body)
    for c, dx in ((lc, 9), (rc, -9)):
        rim = ImageChops.subtract(a, ImageChops.offset(a, dx, 5)).filter(ImageFilter.GaussianBlur(4))
        lit += (np.asarray(rim).astype(float) / 255 * .75)[..., None] * c * (.18 + .82 * body)
    out = Image.fromarray((np.clip(lit * al[..., None], 0, 1) * 255).astype("uint8"))
    im.paste(out, (0, 0), a)
    return im


# --- the character ----------------------------------------------------------

SKIN, SKIN_SH = (255, 226, 208), (246, 194, 178)


def profile(x, y, s, facing, hair, eye, top, style="bob", mood="calm", reach=None, extra=None):
    """Someone seen from the side, absorbed in the scene. Head centred on
    (x, y), s roughly its half-height, facing -1 for left and 1 for right.
    reach is where the near hand goes, in the same units. Transparent layer."""
    im = Image.new("RGBA", (W, H))
    d = ImageDraw.Draw(im)
    k = s / 100

    def T(pts):          # drawn facing left, mirrored for right
        return [(x - q[0] * k * facing, y + q[1] * k) + tuple(q[2:]) for q in pts]

    def shape(pts, c):
        d.polygon(curve(T(pts)), fill=c)

    def line(pts, c, w):
        d.line(curve(T(pts), False), fill=c, width=max(1, int(w * k)), joint="curve")

    def soft(pts, c, blur, strength, inside):
        m = Image.new("L", (W, H))
        ImageDraw.Draw(m).polygon(curve(T(pts)), fill=int(255 * strength))
        im.paste(c + (255,), (0, 0), ImageChops.multiply(m.filter(ImageFilter.GaussianBlur(blur * k)), inside))

    dark, lite = mix(hair, (24, 8, 44), .5), mix(hair, (255, 255, 255), .4)
    ink = mix(hair, (20, 8, 28), .8)
    # hair hanging behind
    if style == "long":
        shape([(40, -90), (112, -30), (124, 90), (150, 220), (196, 380, 1), (120, 330), (96, 390, 1), (50, 260), (20, 90)], dark)
    elif style == "blown":
        shape([(30, -110), (130, -96), (220, -40), (330, -60), (430, -10, 1), (320, -10), (400, 60, 1), (270, 40), (330, 130, 1),
               (190, 90), (110, 110), (20, 80)], dark)
    elif style == "float":
        for a, b, c in ((-90, -190, 210), (-30, -90, 290), (40, 10, 320), (90, 120, 260), (120, 220, 170)):
            shape([(40, a - 40), (c * .5, b - 10), (c * .8, b + 24), (c, b - 34, 1), (c * .84, b + 62), (c * .45, b + 50), (30, a + 50)],
                  dark if a in (-30, 90) else hair)
    elif style == "tail":
        shape([(70, -90), (130, -120), (196, -60), (214, 60), (180, 170), (214, 270, 1), (140, 190), (142, 60), (110, -20)], dark)
    # neck, body
    shape([(-34, 84), (-30, 130), (-46, 180), (44, 190), (22, 140), (26, 50)], SKIN_SH)
    shape([(-40, 158), (-82, 206), (-104, 300), (-92, 420), (-104, 720), (170, 720), (172, 340), (140, 226), (88, 168), (44, 134),
           (0, 176)], top)
    shape([(60, 200), (140, 226), (172, 340), (170, 720), (80, 720), (96, 420)], mix(top, (16, 6, 36), .4))
    for u, v in ((-60, 380), (-20, 430), (30, 470)):
        line([(u, v), (u + 40, v + 60), (u + 52, v + 160)], mix(top, (16, 6, 36), .3), 7)
    line([(-42, 160), (-2, 178), (44, 138)], mix(top, (255, 255, 255), .5), 11)

    # face
    face = [(-70, -54), (-78, -20), (-76, 4), (-80, 20), (-97, 41, 1), (-82, 48), (-86, 57), (-79, 62), (-83, 69), (-74, 77),
            (-74, 92), (-58, 104), (-24, 92), (14, 66), (40, 30), (40, -60), (-20, -100)]
    shape(face, SKIN)
    fm = Image.new("L", (W, H))
    ImageDraw.Draw(fm).polygon(curve(T(face)), fill=255)
    soft([(-90, -70), (-84, -8), (-50, 8), (-20, 34), (0, 80), (60, 80), (50, -110)], (206, 126, 130), 9, .8, fm)
    soft([(-60, 112), (-30, 88), (20, 60), (40, 90), (0, 120)], (200, 120, 132), 8, .8, fm)
    soft([(-70, 42), (-52, 36), (-36, 44), (-50, 56)], (255, 104, 104), 6, .7, fm)
    if mood == "closed":
        line([(-76, 20), (-60, 27), (-42, 18)], ink, 7)
    else:
        shape([(-72, 8), (-62, -8), (-40, 4), (-46, 28), (-62, 34)], (244, 226, 226))
        shape([(-72, 14), (-62, -7), (-46, 12), (-52, 36), (-64, 36)], mix(eye, (10, 4, 30), .62))
        shape([(-68, 24), (-60, 14), (-50, 24), (-58, 35)], mix(eye, (255, 255, 255), .15))
        disc(d, *T([(-63, 6)])[0], 4.5 * k, (255, 255, 255))
        shape([(-82, 6, 1), (-68, -14), (-46, -13), (-22, 10, 1), (-42, -2), (-64, -4)], ink)
    line([(-79, -20), (-62, -27), (-42, -20)], mix(hair, (30, 8, 40), .6), 5)
    if mood == "sing":
        shape([(-88, 55), (-70, 56), (-62, 66), (-72, 78), (-84, 74)], (120, 20, 40))
    else:
        line([(-82, 62), (-68, 62)], (170, 70, 78), 4)

    # hair over the head
    back = {"bob": [(104, 40), (100, 104), (70, 122, 1), (30, 96), (14, 118, 1)], "short": [(100, 20), (84, 66, 1), (56, 50), (40, 78, 1)],
            "tail": [(92, 0), (70, 40, 1), (44, 30), (30, 62, 1)], "bun": [(92, 0), (70, 40, 1), (44, 30), (30, 62, 1)]}.get(
                style, [(112, 60), (100, 150), (60, 170, 1), (30, 120), (18, 140, 1)])
    shape([(-80, -30, 1), (-84, -84), (-40, -128), (30, -132), (88, -92)] + back +
          [(4, 50), (0, 10), (-16, 44, 1), (-28, -6), (-46, 14, 1), (-54, -26), (-72, 4, 1), (-74, -30)], hair)
    if style == "bun":
        shape([(56, -120), (76, -176), (128, -170), (138, -118), (96, -92)], hair)
    if style == "tail":
        shape([(66, -110), (90, -120), (104, -88), (84, -74)], (226, 60, 84))

    # strands, kept to where there is hair
    px = np.asarray(im)
    hm = np.zeros((H, W), bool)
    for c in (hair, dark):
        hm |= (px[..., :3] == np.array(c)).all(2) & (px[..., 3] > 0)
    hm = Image.fromarray((hm * 255).astype("uint8"))
    rng = random.Random(int(x + s))
    strands = im.copy()
    g = ImageDraw.Draw(strands)
    for i in range(260):
        u, w = rng.uniform(-1, 1), rng.uniform(-90, 130)
        if i % 3:
            p = [(24, -132), (24 + u * 62, -104), (24 + u * 88, -40), (22 + u * 88, 30), (26 + u * 92, 120)]
        elif style in ("blown", "float"):
            p = [(60, w * .7), (150, w * .8), (260, w * .6), (420, w * .5)]
        else:
            p = [(60 + u * 30, -80), (104 + u * 34, 40), (116 + u * 40, 190), (150 + u * 50, 390)]
        q = rng.random()
        c = mix(dark, (12, 4, 24), .5 * q) if q < .55 else mix(hair, lite, (q - .55) * 1.4)
        g.line(curve(T(p), False), fill=c, width=max(1, int(rng.uniform(1.5, 6) * k)))
    im.paste(Image.blend(im, strands, .55), (0, 0), hm)
    soft([(-70, -70), (-30, -100), (30, -104), (84, -70), (70, -58), (24, -84), (-26, -80), (-62, -54)], lite, 7, .6, hm)
    soft([(20, 60), (60, 20), (130, 40), (240, 400), (0, 400)], mix(dark, (8, 2, 20), .5), 24, .6, hm)
    if reach:
        hx, hy = reach
        ex, ey = (hx + 60) / 2 + 24, max(hy, 300) + 60
        sl = mix(top, (255, 255, 255), .08)
        line([(70, 230), (ex + 14, ey), (hx + 34, hy + 8)], mix(top, (16, 6, 36), .55), 74)
        line([(66, 226), (ex + 10, ey - 6), (hx + 34, hy + 4)], sl, 60)
        shape([(hx + 34, hy - 18), (hx + 4, hy - 20), (hx - 22, hy - 6), (hx - 18, hy + 14), (hx + 10, hy + 22), (hx + 36, hy + 20)], SKIN)
    if extra:
        extra(shape, line)
    return im


def from_behind(x, y, s, hair, top, flow=1):
    """A small standing figure with their back to us, hair and coat in the wind."""
    im = Image.new("RGBA", (W, H))
    d = ImageDraw.Draw(im)

    def shape(pts, c):
        d.polygon(curve([(x + u * s * flow, y + v * s) + tuple(r) for u, v, *r in pts]), fill=c)
    dk, hd = mix(top, (30, 10, 60), .38), mix(hair, (10, 4, 30), .4)
    for u in (-15, 4):
        shape([(u, -90), (u + 12, -90), (u + 10, -30), (u + 1, -30)], SKIN_SH)
        shape([(u - 1, -38), (u + 12, -38), (u + 12, 0), (u - 2, 0)], (44, 26, 48))
    shape([(-7, -222), (7, -222), (8, -196), (-8, -196)], SKIN_SH)
    # sleeves, then a coat nipped at the waist and flaring out
    shape([(-24, -200), (-38, -160), (-42, -112), (-31, -110), (-22, -160)], dk)
    shape([(24, -200), (40, -160), (46, -114), (34, -110), (22, -160)], dk)
    shape([(-12, -208), (12, -208), (27, -198), (24, -150), (40, -100), (78, -74, 1), (34, -76), (4, -66), (-34, -74, 1),
           (-30, -110), (-22, -150), (-27, -198)], top)
    shape([(10, -148), (24, -150), (40, -100), (78, -74, 1), (34, -76), (18, -70)], dk)
    shape([(-23, -156), (23, -156), (24, -147), (-23, -147)], dk)
    # head, then the ponytail over it
    shape([(-27, -246), (-20, -276), (0, -287), (20, -276), (27, -246), (18, -218), (6, -210, 1), (0, -218), (-8, -209, 1),
           (-19, -218)], hair)
    shape([(4, -272), (30, -282), (58, -262), (92, -262), (130, -238, 1), (94, -240), (112, -212, 1), (66, -234), (30, -248)], hd)
    shape([(4, -272), (30, -282), (58, -262), (92, -262), (130, -238, 1), (80, -250), (40, -262)], hair)
    shape([(4, -278), (15, -282), (17, -262), (7, -260)], (226, 70, 90))
    d.line(curve([(x + u * s * flow, y + v * s) for u, v in ((-18, -262), (-6, -270), (6, -266))], False),
           fill=mix(hair, (255, 255, 255), .55), width=max(2, int(6 * s)))
    return im


# --- the scenes -------------------------------------------------------------

def horizon():
    rng = random.Random(4)
    im = ImageChops.screen(vgrad([(24, 14, 74), (92, 40, 120), (226, 92, 88), (255, 190, 104)]),
                           hgrad((96, 26, 0), (0, 0, 34)))
    d = ImageDraw.Draw(im)
    for _ in range(80):
        disc(d, rng.uniform(560, W), rng.uniform(0, 210), rng.choice([2, 2, 3]), (226, 214, 255))
    cloud(im, 960, 390, 250, (255, 176, 168), (112, 62, 142), rng)
    cloud(im, 620, 400, 130, (255, 206, 160), (186, 90, 128), rng)
    cloud(im, 90, 390, 150, (255, 222, 160), (226, 104, 92), rng)
    im = glow(im, lambda g: disc(g, 330, 385, 170, (255, 150, 60)), 70, 1.1)
    disc(ImageDraw.Draw(im), 330, 385, 74, (255, 246, 206))
    sea = ImageChops.multiply(vgrad([(255, 150, 110)] * 3 + [(255, 170, 110), (90, 60, 130), (30, 22, 70)]),
                              hgrad((255, 214, 190), (110, 110, 240)))
    im.paste(sea.crop((0, 400, W, H)), (0, 400))
    d = ImageDraw.Draw(im)
    for i in range(80):
        f = rng.random() ** 1.6
        y, w = 404 + f * 240, 18 + f * 90
        x = 330 + rng.gauss(0, 30 + f * 130)
        d.ellipse((x - w, y, x + w, y + 2 + f * 7), fill=(255, 232, 170))
    d.polygon(curve([(420, 700, 1), (560, 580), (760, 566), (980, 548), (1300, 520, 1), (1300, 720, 1)]), fill=(26, 14, 44))
    return place(backdrop(im), from_behind(800, 572, 1.55, (52, 28, 62), (236, 226, 240)), (255, 150, 90), (120, 90, 230))


def fire_and_ice():
    rng = random.Random(2)
    im = Image.new("RGB", (W, H), (10, 6, 18))
    im = glow(im, lambda g: g.rectangle((-100, 0, 540, H), fill=(200, 40, 0)), 90)
    im = glow(im, lambda g: g.rectangle((680, 0, W + 100, H), fill=(0, 80, 210)), 90)
    for c, h, seed in (((255, 80, 0), 560, 1), ((255, 150, 20), 420, 2), ((255, 226, 110), 270, 3)):
        r = random.Random(seed)
        pts = [(-60, 720, 1)]
        for i in range(7):
            u = i * 92
            pts += [(u, 660 - h * .35), (u + 46 + r.uniform(-16, 16), 672 - h * r.uniform(.7, 1.1), 1)]
        pts += [(620, 700, 1)]
        im = glow(im, lambda g: g.polygon(curve(pts), fill=c), 9, .8)
    d = ImageDraw.Draw(im)
    for x, w, h, a in ((900, 60, 640, .02), (740, 58, 590, -.06), (1010, 56, 600, .07), (668, 40, 400, -.1), (1200, 80, 630, -.04),
                       (1100, 56, 500, .1)):
        tip = (x + a * h, H - h - 30)
        d.polygon([(x - w, H), (x - w * .8, H - h * .75), tip, (x, H)], fill=(150, 222, 255))
        d.polygon([(x + w, H), (x + w * .8, H - h * .68), tip, (x, H)], fill=(48, 124, 226))
    im = place(backdrop(im), profile(330, 300, 122, 1, (216, 44, 24), (255, 160, 20), (112, 18, 24), "long"), (255, 120, 30), (255, 190, 90))
    im = place(im, profile(888, 300, 122, -1, (150, 206, 250), (40, 120, 255), (34, 62, 140), "bob"), (150, 210, 255), (60, 150, 255))
    im = bokeh(im, rng, [(255, 170, 40), (255, 90, 0)], 40, (0, 40, 560, H), (4, 10), 3)
    return sparkle(im, [(rng.uniform(660, W), rng.uniform(20, 560), rng.uniform(10, 26)) for _ in range(22)], (226, 246, 255))


def hearth():
    rng = random.Random(3)
    im = ImageChops.multiply(vgrad([(66, 34, 28), (104, 54, 34), (74, 36, 24)]), hgrad((255, 230, 200), (150, 110, 110)))
    d = ImageDraw.Draw(im)
    for y in range(0, 560, 62):
        for x in range(-60 + (y // 62 % 2) * 60, 560, 120):
            d.rounded_rectangle((x + 4, y + 4, x + 116, y + 58), 10, fill=mix((126, 66, 48), (92, 44, 36), rng.random()))
    d.rectangle((0, 100, 590, 142), fill=(70, 34, 22))
    d.rectangle((0, 100, 590, 112), fill=(142, 78, 44))
    for x, c in ((60, (190, 60, 50)), (110, (236, 190, 120)), (420, (120, 150, 110))):
        d.rounded_rectangle((x, 44, x + 38, 100), 6, fill=c)
    d.polygon(curve([(70, 700, 1), (70, 330), (150, 212), (290, 180), (430, 212), (510, 330), (510, 700, 1)]), fill=(20, 8, 8))
    im = glow(im, lambda g: disc(g, 290, 480, 250, (255, 100, 10)), 90, .9)
    for c, k in (((255, 80, 10), 1), ((255, 150, 30), .74), ((255, 236, 150), .42)):
        pts = [(290 + u * k, 600 - v * k) + tuple(r) for u, v, *r in
               ((-150, 0), (-130, 120), (-150, 210, 1), (-70, 170), (-50, 330, 1), (10, 200), (60, 290, 1), (80, 160), (145, 200, 1), (150, 0))]
        im = glow(im, lambda g: g.polygon(curve(pts), fill=c), 5)
    d = ImageDraw.Draw(im)
    d.line((150, 606, 430, 580), fill=(66, 30, 20), width=40)
    d.line((160, 578, 420, 612), fill=(92, 44, 26), width=36)

    def mug(shape, line):
        shape([(-196, 292), (-132, 292), (-138, 372), (-190, 372)], (244, 230, 212))
        shape([(-196, 292), (-164, 284), (-132, 292), (-164, 302)], (92, 46, 30))
        shape([(-150, 320), (-120, 318), (-112, 340), (-146, 352)], SKIN)
    im = place(backdrop(im), profile(860, 276, 88, -1, (112, 62, 44), (200, 110, 40), (168, 52, 48), "bob", "closed", (-130, 340), mug),
               (255, 150, 50), (110, 60, 50))
    cat = Image.new("RGBA", (W, H))
    c = ImageDraw.Draw(cat)
    c.polygon(curve([(500, 700, 1), (496, 560), (530, 490), (520, 440), (526, 392, 1), (558, 420), (590, 420), (620, 392, 1),
                     (628, 440), (618, 490), (650, 560), (656, 700, 1)]), fill=(58, 44, 60))
    for ex in (552, 594):
        c.line(curve([(ex - 11, 456), (ex, 464), (ex + 11, 456)], False), fill=(250, 200, 110), width=6)
    im = place(im, cat, (255, 150, 50), (120, 70, 60))
    im = glow(im, lambda g: g.line(curve([(716, 516), (700, 480), (730, 450), (714, 410)], False), fill=(150, 130, 120), width=14), 9)
    return bokeh(im, rng, [(255, 160, 40)], 34, (120, 120, 760, 520), (3, 7), 2)


def movie_night():
    rng = random.Random(5)
    im = vgrad([(20, 12, 24), (34, 18, 28), (16, 8, 16)])
    for x in (70, W - 70):
        im = glow(im, lambda g: g.polygon([(x, 250), (x - 110, 0), (x + 110, 0)], fill=(255, 120, 36)), 32)
        im = glow(im, lambda g: g.polygon([(x, 250), (x - 110, 500), (x + 110, 500)], fill=(255, 110, 36)), 32, .8)
        ImageDraw.Draw(im).rounded_rectangle((x - 14, 210, x + 14, 290), 9, fill=(255, 224, 170))
    # the film: a giant robot against a sunset
    scr = (236, 44, 980, 430)
    im = glow(im, lambda g: g.rectangle(scr, fill=(120, 150, 210)), 70)
    film = vgrad([(40, 60, 150), (150, 100, 190), (255, 160, 130), (255, 220, 150)]).resize((744, 386))
    f = ImageDraw.Draw(film)
    disc(f, 540, 250, 92, (255, 246, 210))
    for i in range(12):
        h = rng.randrange(50, 150)
        f.rectangle((i * 64, 386 - h, i * 64 + 56, 386), fill=(70, 46, 110))
    bot, eye = (34, 26, 66), (110, 255, 240)
    f.polygon([(250, 386), (236, 230), (150, 250), (128, 180), (240, 140), (310, 140), (322, 96), (290, 20), (346, 74),
               (402, 74), (458, 20), (426, 96), (438, 140), (508, 140), (620, 180), (598, 250), (512, 230), (498, 386)], fill=bot)
    f.polygon([(330, 98), (366, 110), (366, 122), (336, 116)], fill=eye)
    f.polygon([(418, 98), (382, 110), (382, 122), (412, 116)], fill=eye)
    f.polygon([(340, 190), (408, 190), (374, 240)], fill=(255, 90, 90))
    im.paste(film, scr[:2])
    d = ImageDraw.Draw(im)
    d.rectangle(scr, outline=(10, 6, 14), width=9)
    # two friends on the sofa, from behind
    lay = Image.new("RGBA", (W, H))
    c = ImageDraw.Draw(lay)
    for x, hair, jac, m in ((470, (112, 58, 96), (210, 92, 90), 1), (740, (52, 66, 118), (70, 130, 160), -1)):
        c.polygon(curve([(x - 150, 700, 1), (x - 140, 540), (x - 50, 486), (x + 50, 486), (x + 140, 540), (x + 150, 700, 1)]), fill=jac)
        c.polygon(curve([(x - 82, 400), (x - 60, 314), (x, 290), (x + 60, 314), (x + 82, 400), (x + 88, 500), (x + 50, 530, 1),
                         (x + 20, 500), (x, 540, 1), (x - 22, 500), (x - 50, 530, 1), (x - 88, 500)]), fill=hair)
        c.polygon(curve([(x - 54, 350), (x, 322), (x + 54, 350), (x + 30, 350), (x + 10, 368, 1), (x - 12, 346), (x - 34, 366, 1)]),
                  fill=mix(hair, (255, 255, 255), .4))
        for e in (-1, 1):
            c.polygon(curve([(x + e * 72, 366), (x + e * 74, 268, 1), (x + e * 24, 306)]), fill=hair) if m > 0 else None
    c.polygon([(556, 500), (654, 500), (640, 640), (570, 640)], fill=(250, 240, 230))
    for u in (566, 594, 622):
        c.polygon([(u, 500), (u + 16, 500), (u + 13, 640), (u + 1, 640)], fill=(224, 50, 50))
    for _ in range(26):
        disc(c, rng.uniform(560, 650), rng.uniform(472, 506), 15, rng.choice([(255, 240, 190), (255, 224, 150)]))
    im = place(backdrop(im), lay, (255, 150, 90), (255, 150, 90))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((120, 590, 1096, 760), 50, fill=(74, 26, 40))
    d.rounded_rectangle((120, 590, 1096, 606), 8, fill=(150, 60, 70))
    return im


def dinner_party():
    rng = random.Random(6)
    im = ImageChops.multiply(vgrad([(80, 34, 40), (150, 70, 50), (120, 52, 40)]), vgrad([(180, 170, 200), (255, 255, 255)]))
    d = ImageDraw.Draw(im)
    d.rectangle((380, 0, 836, 420), fill=(24, 20, 62))
    for _ in range(40):
        disc(d, rng.uniform(385, 830), rng.uniform(0, 260), rng.choice([2, 3]), (240, 226, 255))
    for i in range(9):
        h = rng.randrange(60, 170)
        d.rectangle((384 + i * 51, 420 - h, 430 + i * 51, 420), fill=(40, 30, 84))
        for y in range(430 - h, 400, 26):
            if rng.random() < .6:
                d.rectangle((394 + i * 51, y, 406 + i * 51, y + 11), fill=(255, 200, 110))
    for x in (380, 608, 836):
        d.rectangle((x - 9, 0, x + 9, 420), fill=(84, 40, 34))
    for x, y in ((130, 96), (330, 60), (608, 88), (886, 60), (1090, 96)):
        d.line((x, 0, x, y), fill=(40, 20, 24), width=5)
        im = glow(im, lambda g: disc(g, x, y + 44, 100, (255, 130, 50)), 42)
        d = ImageDraw.Draw(im)
        d.ellipse((x - 48, y, x + 48, y + 88), fill=(255, 208, 130))
        for u in (-26, 0, 26):
            d.arc((x - abs(u) - 2, y, x + abs(u) + 2, y + 88), 0, 360, fill=(232, 150, 80), width=3)
    im = place(backdrop(im), profile(250, 288, 88, 1, (72, 42, 52), (150, 80, 50), (226, 180, 136), "bun", "closed", (-170, 300)), (150, 70, 60), (255, 190, 110))
    im = place(im, profile(966, 288, 88, -1, (62, 74, 110), (90, 130, 220), (92, 122, 120), "short", reach=(-170, 300)), (255, 190, 110), (150, 70, 60))
    d = ImageDraw.Draw(im)
    d.rectangle((0, 546, W, H), fill=(140, 66, 44))
    d.rectangle((0, 546, W, 560), fill=(226, 134, 84))
    for x, c in ((400, (190, 40, 40)), (816, (40, 80, 130))):
        d.pieslice((x - 98, 430, x + 98, 610), 0, 180, fill=c)
        d.ellipse((x - 98, 492, x + 98, 546), fill=(255, 206, 120))
        for u in (-44, 6, 48):
            d.ellipse((x + u - 24, 500, x + u + 20, 530), fill=(255, 250, 236) if u < 40 else (90, 150, 70))
        disc(d, x - 24, 515, 9, (255, 150, 30))
        im = glow(im, lambda g: g.line(curve([(x, 490), (x - 18, 440), (x + 16, 410), (x, 370)], False), fill=(120, 100, 90), width=20), 14)
        d = ImageDraw.Draw(im)
    for x in (562, 654):
        d.rectangle((x - 13, 470, x + 13, 560), fill=(255, 242, 220))
        im = glow(im, lambda g: disc(g, x, 440, 60, (255, 150, 40)), 26)
        d = ImageDraw.Draw(im)
        d.polygon(curve([(x, 404, 1), (x + 14, 446), (x, 468), (x - 14, 446)]), fill=(255, 246, 180))
    return im


def speakeasy():
    rng = random.Random(8)
    im = ImageChops.multiply(vgrad([(24, 66, 50), (30, 84, 62), (20, 40, 34)]), vgrad([(255, 255, 255), (190, 190, 190)]))
    d = ImageDraw.Draw(im)
    for y in (150, 320, 490):
        d.rectangle((0, y, W, y + 18), fill=(98, 56, 30))
        im = glow(im, lambda g: g.rectangle((0, y - 12, W, y), fill=(200, 110, 30)), 26, .9)
        d = ImageDraw.Draw(im)
        x = 10
        while x < W:
            w, h = rng.randrange(34, 54), rng.randrange(78, 122)
            c = rng.choice([(30, 150, 90), (200, 120, 30), (150, 50, 30), (60, 170, 150), (226, 180, 80), (24, 96, 70)])
            d.rounded_rectangle((x, y - h * .66, x + w, y), 7, fill=c)
            d.rectangle((x + w * .34, y - h, x + w * .66, y - h * .5), fill=c)
            d.rectangle((x + 5, y - h * .56, x + 10, y - 8), fill=mix(c, (255, 255, 255), .55))
            d.rectangle((x + 4, y - h * .38, x + w - 4, y - h * .16), fill=(244, 226, 180))
            x += w + rng.randrange(8, 24)
    im = ImageChops.multiply(im, Image.new("RGB", (W, H), (178, 178, 178)))
    for x in (150, W - 150):
        im = glow(im, lambda g: g.polygon([(x, 90), (x - 230, H), (x + 230, H)], fill=(150, 76, 16)), 44)
        d = ImageDraw.Draw(im)
        d.line((x, 0, x, 60), fill=(14, 20, 16), width=6)
        d.polygon([(x - 26, 56), (x + 26, 56), (x + 78, 116), (x - 78, 116)], fill=(10, 110, 70))
        d.ellipse((x - 40, 100, x + 40, 132), fill=(255, 240, 180))

    def waistcoat(shape, line):
        shape([(-50, 168), (-84, 240), (-92, 420), (-100, 720), (60, 720), (44, 400), (30, 180), (-10, 230)], (30, 36, 46))
        shape([(-60, 160), (-34, 172), (-62, 200), (-70, 178)], (20, 150, 92))
    im = place(backdrop(im), profile(742, 268, 88, -1, (70, 46, 40), (40, 190, 120), (236, 230, 220), "short", "calm", (-170, 300), waistcoat),
               (60, 220, 140), (255, 160, 60))
    d = ImageDraw.Draw(im)
    d.rectangle((0, 566, W, H), fill=(92, 46, 24))
    d.rectangle((0, 566, W, 582), fill=(236, 156, 80))
    for x, c in ((470, (255, 160, 30)), (980, (60, 230, 140))):
        im = glow(im, lambda g: disc(g, x, 440, 90, c), 40, .7)
        d = ImageDraw.Draw(im)
        d.polygon([(x - 78, 390), (x + 78, 390), (x, 490)], fill=mix(c, (255, 255, 255), .15))
        d.polygon([(x - 78, 390), (x - 56, 390), (x + 4, 482), (x, 490)], fill=mix(c, (255, 255, 255), .7))
        d.line((x, 486, x, 564), fill=(232, 240, 236), width=8)
        d.ellipse((x - 46, 556, x + 46, 574), fill=(232, 240, 236))
        disc(d, x + 40, 380, 17, (214, 40, 50))
    return im


def velvet_lounge():
    rng = random.Random(9)
    im = Image.new("RGB", (W, H))
    d = ImageDraw.Draw(im)
    for x in range(W):
        f = .5 + .5 * math.sin(x / 21 + 1.3 * math.sin(x / 90))
        d.line((x, 0, x, H), fill=mix((44, 0, 26), mix((196, 16, 50), (140, 10, 120), x / W), f ** 1.5))
    im = ImageChops.multiply(im, vgrad([(130, 130, 150), (255, 255, 255), (150, 150, 170)]))
    im = glow(im, lambda g: g.polygon([(700, -60), (760, -60), (1010, H), (250, H)], fill=(120, 56, 76)), 34)
    im = bokeh(im, rng, [(255, 90, 120), (200, 60, 255), (255, 190, 120)], 26, (0, 30, W, 560), (10, 34), 4)

    def jewels(shape, line):
        shape([(20, -60), (40, -104), (74, -84), (106, -76), (82, -46), (68, -14), (42, -34), (8, -38)], (232, 20, 62))
        shape([(36, -58), (54, -74), (70, -56), (52, -36)], (130, 0, 40))
        shape([(20, 58), (28, 84), (18, 98), (10, 84)], (255, 226, 150))
        line([(-42, 156), (-4, 174), (42, 140)], (255, 220, 140), 7)
    im = place(backdrop(im), profile(770, 270, 100, -1, (50, 28, 62), (214, 60, 130), (156, 12, 64), "long", "sing", (-196, 230), jewels),
               (255, 80, 120), (170, 60, 255))
    lay = Image.new("RGBA", (W, H))
    c = ImageDraw.Draw(lay)
    c.line((440, 480, 440, 700), fill=(150, 140, 160), width=17)
    c.rounded_rectangle((372, 290, 508, 490), 62, fill=(206, 200, 216))
    for y in range(318, 470, 24):
        c.rounded_rectangle((388, y, 492, y + 12), 6, fill=(84, 74, 100))
    c.rectangle((431, 292, 449, 488), fill=(236, 232, 244))
    im = place(im, ImageChops.offset(lay, 118, 0), (255, 120, 150), (220, 130, 255))
    return sparkle(im, [(580, 312, 22), (850, 150, 22), (250, 160, 18), (1040, 300, 20)], (255, 236, 240))


def cathedral():
    rng = random.Random(10)
    im = vgrad([(16, 12, 30), (28, 20, 46), (18, 12, 28)])
    panes = {"r": [(200, 10, 50), (240, 60, 70), (255, 150, 60)], "g": [(255, 180, 60), (255, 220, 120), (230, 130, 30)],
             "b": [(30, 60, 220), (60, 130, 255), (110, 210, 255)]}

    def window(im, x, w, y0, y1, keys, seed):
        r = random.Random(seed)
        mask = Image.new("L", (W, H))
        m = ImageDraw.Draw(mask)
        m.polygon(curve([(x - w, y1, 1), (x - w, y0 + w * 1.1), (x - w * .6, y0 + w * .4), (x, y0, 1), (x + w * .6, y0 + w * .4),
                         (x + w, y0 + w * 1.1), (x + w, y1, 1)]), fill=255)
        glass = Image.new("RGB", (W, H))
        g = ImageDraw.Draw(glass)
        step = w * 2 / 5
        y = y0
        while y < y1:
            for i in range(5):
                a = x - w + i * step
                for tri in ([(a, y), (a + step, y), (a, y + step)], [(a + step, y), (a + step, y + step), (a, y + step)]):
                    g.polygon(tri, fill=r.choice(panes[r.choice(keys)]), outline=(14, 8, 20))
                    g.line(tri + [tri[0]], fill=(14, 8, 20), width=5)
            y += step
        cy = y0 + w * 1.35
        for rad, key in ((.72, "g"), (.52, keys[0]), (.3, "g")):
            for i in range(8):
                g.pieslice((x - w * rad, cy - w * rad, x + w * rad, cy + w * rad), i * 45, i * 45 + 45, fill=r.choice(panes[key]),
                           outline=(14, 8, 20), width=4)
        black = Image.new("RGB", (W, H))
        lit = Image.composite(glass, black, mask)
        im = ImageChops.screen(im, lit.filter(ImageFilter.GaussianBlur(38)))
        im.paste(glass, (0, 0), mask)
        return im
    im = window(im, 180, 118, 40, 500, "rrg", 1)
    im = window(im, W - 180, 118, 40, 500, "bbg", 2)
    im = window(im, 608, 168, 6, 520, "gggrb", 3)
    d = ImageDraw.Draw(im)
    for x in (372, W - 372):
        d.rectangle((x - 30, 0, x + 30, 560), fill=(48, 38, 66))
        d.rectangle((x - 30, 0, x - 14, 560), fill=(84, 68, 104))
        d.rectangle((x - 44, 540, x + 44, 566), fill=(64, 52, 84))
    d.rectangle((0, 560, W, H), fill=(36, 26, 48))
    for a, b, c in (((62, 298), (330, 640), (150, 10, 40)), ((440, 776), (430, 786), (190, 120, 40)), ((918, 1154), (586, 886), (20, 50, 170))):
        im = glow(im, lambda g: g.polygon([(a[0], 200), (a[1], 200), (b[1], H), (b[0], H)], fill=tuple(v // 2 for v in c)), 22)
        im = glow(im, lambda g: g.ellipse((b[0], 572, b[1], 668), fill=c), 18)
    im = place(backdrop(im), from_behind(608, 652, 1.42, (236, 226, 246), (30, 24, 60)), (255, 70, 80), (90, 130, 255))
    return bokeh(im, rng, [(255, 220, 140)], 40, (300, 60, 920, 560), (3, 7), 2)


def coral_reef():
    rng = random.Random(11)
    im = vgrad([(90, 220, 240), (0, 140, 214), (0, 70, 160), (0, 30, 90)])
    for x in (180, 420, 640, 930):
        im = glow(im, lambda g: g.polygon([(x, -40), (x + 80, -40), (x + 10, H), (x - 170, H)], fill=(46, 100, 100)), 22)
    d = ImageDraw.Draw(im)

    def branch(x, y, a, l, w, c):
        if l < 16:
            disc(d, x, y, w * .9, mix(c, (255, 255, 255), .4))
            return
        x2, y2 = x + math.cos(a) * l, y + math.sin(a) * l
        d.line((x, y, x2, y2), fill=c, width=int(w))
        disc(d, x2, y2, w / 2, c)
        branch(x2, y2, a - .42, l * .74, w * .76, c)
        branch(x2, y2, a + .46, l * .72, w * .76, c)
    for x, l, c in ((60, 90, (0, 130, 150)), (330, 70, (30, 90, 170)), (820, 80, (150, 60, 130)), (1010, 74, (30, 90, 170))):
        branch(x, 690, -1.55, l, 22, c)
    im = place(backdrop(im), profile(690, 340, 92, -1, (28, 176, 172), (255, 110, 90), (240, 236, 230), "float"),
               (90, 240, 240), (255, 130, 110))
    d = ImageDraw.Draw(im)
    for x, l, c in ((130, 124, (255, 104, 90)), (1100, 134, (255, 120, 84)), (960, 84, (255, 90, 140)), (290, 76, (255, 170, 90))):
        branch(x, 700, -1.57, l, 36, c)

    def fish(x, y, s, c, stripe):
        d.polygon([(x - 48 * s, y), (x - 94 * s, y - 36 * s), (x - 84 * s, y), (x - 94 * s, y + 36 * s)], fill=stripe)
        d.polygon(curve([(x - 58 * s, y), (x - 10 * s, y - 38 * s), (x + 58 * s, y), (x - 10 * s, y + 38 * s)]), fill=c)
        d.polygon(curve([(x - 6 * s, y - 38 * s), (x + 14 * s, y - 34 * s), (x + 16 * s, y + 34 * s), (x - 6 * s, y + 38 * s)]), fill=(255, 250, 240))
        disc(d, x + 36 * s, y - 6 * abs(s), 9 * abs(s), (20, 14, 30))
        disc(d, x + 38 * s, y - 9 * abs(s), 3 * abs(s), (255, 255, 255))
    for x, y, s in ((190, 190, 1.15), (330, 90, .7), (1010, 130, 1.0), (1120, 260, -.8), (890, 420, -.9), (100, 350, .8)):
        fish(x, y, s, (255, 128, 40), (255, 210, 70))
    for _ in range(34):
        x, y, r = rng.uniform(0, W), rng.uniform(0, 600), rng.uniform(5, 19)
        d.ellipse((x - r, y - r, x + r, y + r), outline=(206, 246, 255), width=3)
        disc(d, x - r * .35, y - r * .35, r * .22, (255, 255, 255))
    return im


def wisteria():
    rng = random.Random(12)
    im = vgrad([(232, 214, 255), (206, 190, 250), (170, 190, 214), (96, 146, 122)])
    cloud(im, 300, 320, 200, (255, 246, 255), (206, 184, 240), rng)
    d = ImageDraw.Draw(im)
    d.polygon(curve([(-20, 440, 1), (200, 380), (460, 430), (760, 372), (1040, 420), (1240, 380, 1), (1240, 700, 1), (-20, 700, 1)]), fill=(112, 164, 132))
    d.polygon(curve([(-20, 520, 1), (300, 480), (700, 520), (1240, 470, 1), (1240, 700, 1), (-20, 700, 1)]), fill=(64, 118, 88))
    # an arched garden bridge
    red, dk = (206, 60, 74), (138, 30, 56)
    arch = [(u, 600 - 74 * math.sin(math.pi * (u - 260) / 760)) for u in range(260, 1021, 20)]
    d.line(arch, fill=dk, width=44)
    for u, v in arch[1::4]:
        d.rectangle((u - 8, v - 104, u + 8, v), fill=red)
    d.line([(u, v - 98) for u, v in arch], fill=red, width=16)
    d.line([(u, v - 58) for u, v in arch], fill=red, width=9)
    im = place(backdrop(im), from_behind(650, 526, 1.24, (58, 34, 78), (112, 78, 206)), (170, 230, 150), (190, 140, 255))
    # her parasol, seen from behind
    lay = Image.new("RGBA", (W, H))
    c = ImageDraw.Draw(lay)
    c.line((706, 116, 672, 300), fill=(96, 50, 40), width=8)
    c.polygon(curve([(500, 206, 1), (560, 108), (700, 62), (840, 118), (884, 232, 1), (836, 214), (790, 228, 1), (740, 204),
                     (688, 218, 1), (640, 194), (594, 208, 1), (548, 194)]), fill=(255, 246, 250))
    for u, v in ((594, 208), (688, 218), (790, 228)):
        c.line((702, 64, u, v), fill=(222, 170, 226), width=5)
    im = place(im, lay, (200, 240, 180), (206, 160, 255))

    # curtains of flowers, the near ones larger
    for near, n in ((0, 26), (1, 17)):
        lay = Image.new("RGBA", (W, H))
        c = ImageDraw.Draw(lay)
        for i in range(n):
            x = (i + rng.uniform(.1, .9)) * W / n
            mid = 1 - abs(x / W - .54) * 2
            length = rng.uniform(.75, 1.1) * ((300, 420)[near] - (150, 300)[near] * max(0, mid))
            y = -10
            while y < length:
                f = 1 - y / length
                for _ in range(3):
                    col = mix((112, 70, 206), (240, 214, 255), min(1, .25 + .6 * (1 - f) * rng.random() + .45 * rng.random()))
                    disc(c, x + rng.gauss(0, 1) * (9 + 13 * near) * f, y, (5 + 9 * f) * (1 + .5 * near), col)
                y += 11 + 4 * near
        im.paste(lay.convert("RGB"), (0, 0), lay.getchannel("A"))
    d = ImageDraw.Draw(im)
    for _ in range(40):
        x, y, r = rng.uniform(0, W), rng.uniform(200, 640), rng.uniform(4, 9)
        d.ellipse((x - r, y - r * .6, x + r, y + r * .6), fill=(236, 206, 255))
    return im


def vaporwave():
    rng = random.Random(13)
    im = vgrad([(36, 10, 96), (120, 30, 170), (255, 80, 180), (255, 150, 190)])
    d = ImageDraw.Draw(im)
    for _ in range(60):
        disc(d, rng.uniform(0, W), rng.uniform(0, 240), rng.choice([2, 3, 4]), (255, 226, 255))
    im = glow(im, lambda g: disc(g, 608, 270, 260, (255, 70, 140)), 60, .8)
    sun = vgrad([(255, 236, 110), (255, 236, 110), (255, 130, 110), (255, 50, 160)])
    mask = Image.new("L", (W, H))
    m = ImageDraw.Draw(mask)
    disc(m, 608, 270, 236, 255)
    for i in range(7):
        m.rectangle((0, 262 + i * 32, W, 266 + i * 35), fill=0)
    im.paste(sun, (0, 0), mask)
    im.paste(vgrad([(40, 6, 90), (22, 4, 60)]).crop((0, 430, W, H)), (0, 430))

    def grid(g):
        for i in range(-16, 17):
            g.line((608 + i * 40, 430, 608 + i * 230, H), fill=(0, 214, 255), width=4)
        for i in range(9):
            y = 430 + 242 * (i / 8) ** 2
            g.line((0, y, W, y), fill=(0, 214, 255), width=4)
    im = glow(im, grid, 7)
    grid(ImageDraw.Draw(im))
    d = ImageDraw.Draw(im)
    for x, y, s, m in ((120, 170, 1.15, 1), (1096, 170, 1.15, -1)):
        d.line(curve([(x - 40 * m, 640), (x - 26 * m, 420), (x, y)], False), fill=(28, 6, 62), width=int(26 * s))
        for a in (-2.95, -2.4, -1.75, -1.1, -.5, .1, 3.35):
            ex, ey = x + math.cos(a) * 170 * s, y + math.sin(a) * 110 * s + 56
            mx, my = x + math.cos(a) * 92 * s, y + math.sin(a) * 110 * s - 14
            d.polygon(curve([(x, y - 9, 1), (mx, my - 20), (ex, ey, 1), (mx, my + 20), (x, y + 9, 1)]), fill=(28, 6, 62))

    def shades(shape, line):
        shape([(-92, -4), (-46, -6), (-44, 22), (-62, 36), (-84, 28)], (26, 8, 52))
        shape([(-86, 2), (-52, 0), (-51, 18), (-64, 28), (-80, 22)], (255, 80, 180))
        shape([(-84, 2), (-54, 0), (-54, 10), (-82, 12)], (90, 210, 255))
        line([(-46, 0), (20, 6)], (26, 8, 52), 8)
    return place(backdrop(im), profile(690, 292, 104, -1, (90, 220, 230), (255, 80, 180), (240, 232, 250), "blown", extra=shades),
                 (255, 70, 170), (60, 190, 255))


def arcade():
    rng = random.Random(14)
    im = vgrad([(14, 6, 36), (34, 10, 66), (12, 6, 30)])
    d = ImageDraw.Draw(im)
    for i in range(9):
        d.line((608 + (i - 4) * 60, 520, 608 + (i - 4) * 300, H), fill=(70, 24, 120), width=5)
    pink, cyan = (255, 0, 110), (0, 224, 255)
    for x, w, y0, c, c2, seed in ((110, 116, 60, pink, cyan, 1), (338, 90, 120, cyan, pink, 2), (878, 90, 120, pink, cyan, 3), (1106, 116, 60, cyan, pink, 4)):
        d.polygon([(x - w, H), (x - w, y0), (x + w, y0), (x + w, H)], fill=(26, 16, 54))
        im = glow(im, lambda g: g.rectangle((x - w, y0, x + w, y0 + 78), fill=c), 26, .8)
        im = glow(im, lambda g: g.rectangle((x - w + 14, y0 + 100, x + w - 14, y0 + 320), fill=c2), 30, .6)
        d = ImageDraw.Draw(im)
        d.rectangle((x - w, y0, x + w, y0 + 78), fill=mix(c, (255, 255, 255), .2))
        for i in range(5):       # a row of marquee blocks rather than lettering
            d.rectangle((x - w + 22 + i * (w * 2 - 44) / 5, y0 + 24, x - w + 10 + (i + 1) * (w * 2 - 44) / 5, y0 + 54), fill=(255, 255, 255))
        d.rectangle((x - w + 14, y0 + 100, x + w - 14, y0 + 320), fill=(8, 6, 26))
        r = random.Random(seed)      # an invader, mirrored
        px = (w * 2 - 60) / 11
        for row in range(8):
            for col in range(6):
                if r.random() < .56:
                    for q in (col, 10 - col):
                        a, b = x - w + 30 + q * px, y0 + 132 + row * px
                        d.rectangle((a, b, a + px - 2, b + px - 2), fill=c2 if row % 3 else (255, 236, 90))
        d.polygon([(x - w, y0 + 340), (x + w, y0 + 340), (x + w + 14, y0 + 410), (x - w - 14, y0 + 410)], fill=(64, 36, 110))
        d.line((x - 44, y0 + 372, x - 44, y0 + 330), fill=(210, 210, 230), width=8)
        disc(d, x - 44, y0 + 326, 16, (255, 50, 70))
        for i, b in enumerate([(255, 226, 60), (60, 255, 150), (255, 90, 170)]):
            disc(d, x + 4 + i * 32, y0 + 374, 12, b)
        d.line((x - w, y0, x - w, H), fill=c, width=7)
        d.line((x + w, y0, x + w, H), fill=c, width=7)

    def phones(shape, line):
        line([(10, 6), (4, -80), (24, -140)], (245, 245, 255), 16)
        shape([(-22, -14), (10, -34), (40, -12), (40, 32), (8, 50), (-22, 30)], pink)
        shape([(-6, -2), (10, -12), (24, 0), (24, 20), (8, 28), (-6, 20)], (255, 255, 255))
    im = place(backdrop(im), profile(612, 288, 92, 1, (236, 190, 84), (0, 170, 255), (52, 34, 104), "tail", reach=(-215, 210), extra=phones), pink, cyan)
    return sparkle(im, [(430, 70, 24), (786, 60, 30), (470, 470, 16)], (255, 255, 255))


def halloween():
    """A witch between the jack-o'-lantern and the haunted house."""
    def hat(shape, line):
        shape([(-160, -40), (-60, -78), (40, -90), (150, -70), (190, -30), (90, -44), (0, -50), (-80, -40)], (54, 26, 90))
        shape([(-72, -70, 1), (-50, -140), (0, -220), (90, -262, 1), (62, -200), (78, -140), (104, -72, 1), (20, -86)], (76, 38, 124))
        shape([(-72, -70, 1), (-64, -104), (10, -120), (90, -106), (104, -72, 1), (20, -86)], (255, 130, 20))
    im = gen_scene_tiles.halloween()
    im = place(backdrop(im), profile(640, 352, 88, -1, (150, 92, 220), (110, 230, 60), (66, 32, 108), "long", extra=hat),
               (255, 140, 30), (140, 70, 255))
    return sparkle(im, [(440, 90, 20), (800, 420, 16), (1010, 160, 18)], (190, 255, 130))


def christmas():
    """Wrapped up warm between the tree and the cabin."""
    im = gen_scene_tiles.christmas()
    def winter(shape, line):
        shape([(-60, 116), (0, 134), (50, 100), (78, 140), (40, 190), (-20, 200), (-68, 170)], (30, 140, 78))
        shape([(40, 150), (92, 160), (120, 320), (66, 330)], (24, 116, 64))
        shape([(-78, -46), (-70, -120), (0, -170), (90, -160), (170, -80), (176, 0), (140, -30), (100, -50), (10, -70)], (208, 26, 40))
        shape([(-94, -36), (-92, -72), (0, -96), (96, -80), (112, -44), (20, -58)], (246, 246, 252))
        shape([(146, -10), (180, -18), (200, 14), (176, 42), (146, 28)], (246, 246, 252))
    im = place(backdrop(im), profile(650, 344, 88, -1, (222, 176, 110), (40, 170, 110), (196, 32, 44), "bob", extra=winter),
               (255, 170, 90), (120, 150, 220))
    d = ImageDraw.Draw(im)
    rng = random.Random(5)
    for _ in range(26):
        disc(d, rng.uniform(500, W), rng.uniform(0, H), rng.choice([4, 5, 7]), (248, 250, 255))
    return im


TILES = {
    "Horizon": horizon, "Fire and Ice": fire_and_ice, "Hearth": hearth, "Movie Night": movie_night,
    "Dinner Party": dinner_party, "Speakeasy": speakeasy, "Velvet Lounge": velvet_lounge, "Cathedral": cathedral,
    "Coral Reef": coral_reef, "Wisteria": wisteria, "Vaporwave": vaporwave, "Arcade": arcade,
    "Halloween": halloween, "Christmas": christmas,
}

if __name__ == "__main__":
    for name in sys.argv[1:] or TILES:
        finish(grade(TILES[name]()), name.lower().replace(" ", "_"))

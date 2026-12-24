"""
gen_anime_tiles.py - Draw the anime-style tiles for the two-wall and holiday scenes.

Original artwork, drawn here rather than fetched (compare fetch_photos.py), so
it can be redistributed with the app. The two-wall tiles are lit in the colours
their scene puts on the walls: the first wall from the left, the second from
the right.

Run:   python gen_anime_tiles.py [scene name ...]        (needs Pillow)
"""

import math
import random
import sys

from PIL import Image, ImageChops, ImageDraw, ImageFilter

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


def place(im, layer, left, right, ink=(18, 12, 26), edge=7):
    """Put a character on the picture: ink outline, then coloured light from
    each side, strongest along the edge that faces it."""
    a = layer.getchannel("A")
    if edge:
        im.paste(ink, (0, 0), a.filter(ImageFilter.MaxFilter(edge)))
    body = layer.convert("RGB")
    wash = hgrad(mix((255, 255, 255), left, .24), mix((255, 255, 255), right, .24))
    body = ImageChops.multiply(body, wash)
    for c, dx in ((left, 11), (right, -11)):
        shifted = ImageChops.offset(a, dx, 5)
        rim = ImageChops.subtract(a, shifted).filter(ImageFilter.GaussianBlur(2))
        body = ImageChops.screen(body, Image.composite(Image.new("RGB", (W, H), c), Image.new("RGB", (W, H)), rim))
    im.paste(body, (0, 0), a)
    return im


# --- the character ----------------------------------------------------------

SKIN, SKIN_SH = (255, 226, 208), (246, 194, 178)


def person(x, y, s, hair, eye, top, style="long", mood="smile", tilt=0, trim=None, extra=None, look=0):
    """Head and shoulders, face centred on (x, y); s is roughly the face's
    half-height in pixels. Returns a transparent layer."""
    im = Image.new("RGBA", (W, H))
    d = ImageDraw.Draw(im)
    ca, sa = math.cos(math.radians(tilt)), math.sin(math.radians(tilt))
    k = s / 100

    def T(pts, head=True):
        out = []
        for q in pts:
            u, v = q[0], q[1]
            if head:
                u, v = u * ca - v * sa, u * sa + v * ca
            out.append((x + u * k, y + v * k) + tuple(q[2:]))
        return out

    def shape(pts, c, head=True):
        d.polygon(curve(T(pts, head)), fill=c)

    def line(pts, c, w, head=True):
        d.line(curve(T(pts, head), False), fill=c, width=max(1, int(w * k)), joint="curve")

    dark, lite = mix(hair, (30, 8, 50), .42), mix(hair, (255, 255, 255), .45)
    ink = mix(hair, (20, 8, 28), .8)
    trim = trim or mix(top, (255, 255, 255), .6)

    # hair behind the head
    if style == "long":
        shape([(-96, -40), (-122, 60), (-118, 190), (-150, 330, 1), (-90, 300), (-70, 345, 1), (0, 280),
               (72, 345, 1), (92, 300), (152, 330, 1), (118, 190), (122, 60), (96, -40), (0, -130)], dark)
    elif style == "blown":
        shape([(-96, -40), (-104, 60), (-84, 130), (0, 150), (90, 130), (190, 150), (330, 90, 1), (250, 70),
               (390, 0, 1), (240, 0), (340, -80, 1), (190, -60), (90, -100), (0, -130)], dark)
    elif style == "float":
        shape([(-96, -40), (-130, 50), (-120, 150), (0, 170), (120, 150), (130, 50), (96, -40), (0, -130)], dark)
        for m in (-1, 1):
            for a, b, c in ((-30, -70, 210), (40, 20, 262), (110, 130, 236), (150, 220, 170)):
                shape([(m * 70, a - 34), (m * c * .6, b - 40), (m * c * .85, b - 4), (m * c * 1.12, b - 46, 1),
                       (m * c * .92, b + 34), (m * c * .6, b + 14), (m * 70, a + 40)], hair if a in (40, 150) else dark)
    elif style == "bob":
        shape([(-98, -30), (-116, 50), (-104, 112), (-60, 128, 1), (0, 110), (60, 128, 1), (104, 112), (116, 50),
               (98, -30), (0, -130)], dark)
    elif style == "tails":
        for m in (-1, 1):
            shape([(m * 80, -80), (m * 170, -90), (m * 212, 30), (m * 190, 160), (m * 226, 290, 1), (m * 140, 210),
                   (m * 128, 80), (m * 100, -10)], dark)
            shape([(m * 100, -66), (m * 160, -70), (m * 188, 30), (m * 172, 130), (m * 146, 60), (m * 120, 0)], hair)
        shape([(-96, -30), (-100, 70), (0, 100), (100, 70), (96, -30), (0, -130)], dark)
    elif style == "bun":
        shape([(-40, -190), (0, -212), (42, -190), (50, -145), (0, -110), (-50, -145)], hair)
        shape([(-96, -30), (-98, 60), (0, 90), (98, 60), (96, -30), (0, -130)], dark)
    else:   # short
        shape([(-98, -30), (-104, 40), (-70, 84, 1), (0, 60), (70, 84, 1), (104, 40), (98, -30), (0, -130)], dark)

    # neck, shoulders, clothes
    shape([(-34, 70), (-34, 150), (-60, 190), (60, 190), (34, 150), (34, 70)], SKIN_SH, False)
    shape([(-40, 142), (-120, 172), (-190, 215), (-222, 330), (-235, 700), (235, 700), (222, 330), (190, 215),
           (120, 172), (40, 142), (0, 200, 1)], top, False)
    shape([(60, 160), (120, 172), (190, 215), (222, 330), (235, 700), (120, 700), (140, 380), (120, 260)],
          mix(top, (20, 8, 40), .28), False)
    line([(-42, 142), (0, 204, 1), (42, 142)], trim, 13, False)

    # face, and the shadow the fringe throws on it
    face = [(-82, -30), (-81, 18), (-62, 66), (-26, 100), (0, 110), (26, 100), (62, 66), (81, 18), (82, -30),
            (50, -95), (0, -108), (-50, -95)]
    if style in ("short", "bun", "tails"):
        for m in (-1, 1):
            shape([(m * 78, 0), (m * 100, -8), (m * 98, 26), (m * 78, 42)], SKIN_SH)
    shape(face, SKIN)
    shape([(-82, -40), (-80, 0), (-50, -14), (-20, -2), (10, -16), (44, -2), (80, 2), (82, -40), (0, -108)], SKIN_SH)

    # eyes
    for m in (-1, 1):
        ex, ey = m * 39, 27
        if mood == "closed":
            line([(ex - 25, ey + 2), (ex, ey + 16), (ex + 25, ey + 2)], ink, 8)
            line([(ex + m * 24, ey + 3), (ex + m * 33, ey + 9)], ink, 6)
        else:
            shape([(ex - 25, ey - 8), (ex - 16, ey - 28), (ex + 16, ey - 28), (ex + 25, ey - 8), (ex + 17, ey + 25),
                   (ex - 17, ey + 25)], (255, 252, 250))
            ix = ex + look
            shape([(ix - 18, ey), (ix, ey - 30), (ix + 18, ey), (ix, ey + 28)], mix(eye, (15, 5, 35), .5))
            shape([(ix - 15, ey + 8), (ix, ey - 4), (ix + 15, ey + 8), (ix, ey + 26)], eye)
            shape([(ix - 9, ey + 17), (ix, ey + 11), (ix + 9, ey + 17), (ix, ey + 24)], mix(eye, (255, 255, 255), .55))
            shape([(ix - 7, ey - 2), (ix, ey - 14), (ix + 7, ey - 2), (ix, ey + 8)], (22, 10, 30))
            shape([(ix - 14, ey - 13), (ix - 7, ey - 22), (ix, ey - 13), (ix - 7, ey - 4)], (255, 255, 255))
            shape([(ex - m * 26, ey - 12), (ex - m * 10, ey - 33), (ex + m * 16, ey - 33), (ex + m * 36, ey - 16, 1),
                   (ex + m * 24, ey - 4), (ex + m * 14, ey - 22), (ex - m * 8, ey - 24)], ink)
        line([(ex - 20, ey - 48 + (5 if m > 0 else 0)), (ex, ey - 53), (ex + 20, ey - 48 + (0 if m > 0 else 5))],
             mix(hair, (30, 8, 40), .6), 5)
        blush = Image.new("RGBA", (W, H))
        q = T([(ex + m * 12, 56)])[0]
        ImageDraw.Draw(blush).ellipse((q[0] - 20 * k, q[1] - 10 * k, q[0] + 20 * k, q[1] + 10 * k), fill=(255, 110, 110, 110))
        im.alpha_composite(blush.filter(ImageFilter.GaussianBlur(5 * k)))
    # nose and mouth
    line([(1, 56), (5, 62), (0, 64)], (214, 140, 130), 4)
    if mood == "open":
        shape([(-17, 74), (0, 71), (17, 74), (9, 94), (-9, 94)], (170, 40, 56))
        shape([(-9, 88), (0, 83), (9, 88), (0, 95)], (246, 128, 128))
    elif mood == "smirk":
        line([(-13, 82), (4, 84), (19, 75)], (176, 74, 78), 5)
    else:
        line([(-15, 78), (0, 86), (15, 78)], (176, 74, 78), 5)

    # fringe and side locks
    shape([(-104, 30), (-98, 90, 1), (-80, 40), (-72, -10), (-60, 26, 1), (-40, -22), (-22, 22, 1), (0, -26),
           (20, 12, 1), (36, -28), (58, 26, 1), (70, -14), (82, 40), (98, 92, 1), (106, 30), (106, -50), (70, -116),
           (0, -138), (-70, -116), (-106, -50)], hair)
    for u in (-44, 6, 48):
        line([(u * .3, -118), (u * .8, -70), (u, -26)], dark, 4)
    # the shine band
    shape([(-84, -62), (-52, -86), (-46, -66, 1), (-30, -92), (-12, -72, 1), (6, -96), (28, -72, 1), (44, -90),
           (60, -68, 1), (84, -64), (62, -104), (0, -116), (-62, -104)], mix(hair, lite, .7))
    if extra:
        extra(im, shape, line, T, k)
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
    return place(im, from_behind(800, 572, 1.55, (52, 28, 62), (236, 226, 240)), (255, 150, 90), (120, 90, 230))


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
    im = place(im, person(345, 330, 158, (226, 52, 26), (255, 160, 20), (120, 20, 24), "long", "smirk", 5, (255, 190, 70), look=5),
               (255, 170, 60), (255, 110, 60))
    im = place(im, person(872, 330, 158, (164, 218, 255), (40, 120, 255), (34, 62, 140), "bob", "smile", -5, look=-5),
               (120, 190, 255), (90, 200, 255))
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

    def mug(_im, shape, line, T, k):
        shape([(-215, 700), (-228, 300), (-150, 190), (-60, 178), (-30, 260), (0, 420), (30, 260), (60, 178), (150, 190),
               (228, 300), (215, 700)], (176, 52, 48), False)
        for u in (-170, -105, 105, 170):
            line([(u * .75, 196), (u, 330), (u, 600)], (232, 160, 96), 9, False)
        shape([(-46, 190), (46, 190), (42, 282), (-42, 282)], (250, 240, 226), False)
        shape([(-46, 190), (0, 180), (46, 190), (0, 202)], (96, 48, 30), False)
        for m in (-1, 1):
            shape([(m * 80, 250), (m * 44, 226), (m * 28, 248), (m * 44, 276), (m * 84, 296)], SKIN, False)
    im = place(im, person(830, 262, 145, (120, 66, 44), (200, 110, 40), (176, 52, 48), "bob", "closed", -4, extra=mug),
               (255, 150, 50), (170, 100, 60))
    cat = Image.new("RGBA", (W, H))
    c = ImageDraw.Draw(cat)
    c.polygon(curve([(500, 700, 1), (496, 560), (530, 490), (520, 440), (526, 392, 1), (558, 420), (590, 420), (620, 392, 1),
                     (628, 440), (618, 490), (650, 560), (656, 700, 1)]), fill=(58, 44, 60))
    for ex in (552, 594):
        c.line(curve([(ex - 11, 456), (ex, 464), (ex + 11, 456)], False), fill=(250, 200, 110), width=6)
    im = place(im, cat, (255, 150, 50), (120, 70, 60))
    im = glow(im, lambda g: g.line(curve([(832, 440), (812, 400), (846, 372), (830, 340)], False), fill=(150, 130, 120), width=14), 9)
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
    im = place(im, lay, (255, 150, 90), (255, 150, 90))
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
    im = place(im, person(300, 300, 130, (72, 42, 52), (150, 80, 50), (238, 196, 150), "bun", "closed", 6), (255, 130, 80), (255, 190, 120))
    im = place(im, person(640, 296, 130, (240, 176, 96), (70, 150, 120), (172, 62, 70), "long", "open", -3), (255, 180, 110), (255, 180, 110))
    im = place(im, person(975, 300, 130, (62, 74, 110), (90, 130, 220), (92, 122, 120), "short", "smile", -6, look=-5), (255, 190, 120), (255, 130, 80))
    d = ImageDraw.Draw(im)
    d.rectangle((0, 546, W, H), fill=(140, 66, 44))
    d.rectangle((0, 546, W, 560), fill=(226, 134, 84))
    for x, c in ((180, (190, 40, 40)), (610, (40, 80, 130)), (1040, (190, 40, 40))):
        d.pieslice((x - 98, 430, x + 98, 610), 0, 180, fill=c)
        d.ellipse((x - 98, 492, x + 98, 546), fill=(255, 206, 120))
        for u in (-44, 6, 48):
            d.ellipse((x + u - 24, 500, x + u + 20, 530), fill=(255, 250, 236) if u < 40 else (90, 150, 70))
        disc(d, x - 24, 515, 9, (255, 150, 30))
        im = glow(im, lambda g: g.line(curve([(x, 490), (x - 18, 440), (x + 16, 410), (x, 370)], False), fill=(120, 100, 90), width=20), 14)
        d = ImageDraw.Draw(im)
    for x in (396, 824):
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

    def vest(_im, shape, line, T, k):
        shape([(-60, 165), (-104, 240), (-120, 700), (120, 700), (104, 240), (60, 165), (0, 330, 1)], (34, 40, 48), False)
        line([(0, 335), (0, 700)], (200, 160, 80), 5, False)
        shape([(0, 176), (-48, 150), (-52, 202), (0, 186), (52, 202), (48, 150)], (20, 140, 88), False)
        shape([(-11, 166), (11, 166), (11, 192), (-11, 192)], (14, 96, 62), False)
    im = place(im, person(608, 262, 150, (74, 48, 40), (40, 190, 120), (244, 240, 232), "short", "smirk", -4, extra=vest),
               (60, 210, 130), (255, 170, 70))
    d = ImageDraw.Draw(im)
    d.rectangle((0, 566, W, H), fill=(92, 46, 24))
    d.rectangle((0, 566, W, 582), fill=(236, 156, 80))
    for x, c in ((330, (255, 160, 30)), (890, (60, 230, 140))):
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

    def gown(_im, shape, line, T, k):
        line([(-34, 152), (0, 164), (34, 152)], (255, 226, 150), 9, False)
        shape([(-12, 162), (0, 158), (12, 162), (0, 186)], (255, 70, 110), False)
        shape([(70, -92), (96, -128), (122, -98), (152, -84), (122, -56), (104, -26), (78, -50), (50, -66)], (226, 20, 62))
        shape([(84, -84), (100, -100), (116, -80), (98, -62)], (150, 0, 44))
        for m in (-1, 1):
            shape([(m * 90, 74), (m * 96, 100), (m * 88, 108), (m * 82, 100)], (255, 226, 150))
    im = place(im, person(690, 276, 152, (44, 24, 56), (214, 60, 130), (150, 10, 62), "long", "open", 6, (255, 150, 170), gown, -4),
               (255, 70, 110), (190, 60, 255))
    lay = Image.new("RGBA", (W, H))
    c = ImageDraw.Draw(lay)
    c.line((440, 480, 440, 700), fill=(150, 140, 160), width=17)
    c.rounded_rectangle((372, 290, 508, 490), 62, fill=(206, 200, 216))
    for y in range(318, 470, 24):
        c.rounded_rectangle((388, y, 492, y + 12), 6, fill=(84, 74, 100))
    c.rectangle((431, 292, 449, 488), fill=(236, 232, 244))
    im = place(im, lay, (255, 120, 150), (220, 130, 255))
    return sparkle(im, [(470, 312, 30), (850, 150, 22), (250, 160, 18), (1040, 300, 20)], (255, 236, 240))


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
    im = place(im, from_behind(608, 652, 1.42, (236, 226, 246), (30, 24, 60)), (255, 70, 80), (90, 130, 255), edge=9)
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
    im = place(im, person(600, 292, 142, (30, 196, 190), (255, 110, 90), (250, 246, 240), "float", "smile", -6, (255, 120, 100),
                          lambda _i, shape, line, T, k: shape([(-112, -70), (-92, -112), (-68, -92), (-44, -110), (-46, -70),
                                                               (-62, -46), (-92, -44)], (255, 130, 110))),
               (60, 230, 230), (255, 130, 110))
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
    im = place(im, from_behind(650, 526, 1.24, (58, 34, 78), (112, 78, 206)), (170, 230, 150), (190, 140, 255))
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

    def shades(_im, shape, line, T, k):
        for m in (-1, 1):
            shape([(m * 8, 4), (m * 74, 0), (m * 72, 44), (m * 44, 62), (m * 14, 46)], (30, 10, 60))
            shape([(m * 14, 28), (m * 70, 26), (m * 66, 43), (m * 42, 56), (m * 18, 42)], (255, 70, 170))
            shape([(m * 14, 9), (m * 69, 5), (m * 70, 24), (m * 14, 26)], (60, 190, 255))
        line([(-34, 14), (-50, 40)], (255, 255, 255), 6)
        line([(50, 12), (34, 38)], (255, 255, 255), 6)
        line([(-16, 14), (16, 14)], (30, 10, 60), 8)
        shape([(-70, 210), (-30, 230), (-40, 420), (-100, 420)], (255, 80, 180), False)
        shape([(70, 210), (30, 230), (40, 420), (100, 420)], (120, 70, 240), False)
    return place(im, person(608, 296, 150, (110, 236, 240), (255, 80, 180), (252, 246, 255), "blown", "smirk", -5, (255, 80, 180), shades),
                 (255, 60, 160), (60, 200, 255))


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

    def phones(_im, shape, line, T, k):
        line([(-104, 0), (-106, -70), (-62, -134), (0, -152), (62, -134), (106, -70), (104, 0)], (250, 250, 255), 19)
        for m in (-1, 1):
            shape([(m * 88, -26), (m * 126, -22), (m * 130, 36), (m * 90, 44)], pink if m < 0 else cyan)
            shape([(m * 102, -8), (m * 118, -6), (m * 118, 22), (m * 102, 24)], (255, 255, 255))
        line([(-120, 200), (-128, 600)], cyan, 12, False)
        line([(120, 200), (128, 600)], pink, 12, False)
    im = place(im, person(608, 286, 150, (255, 214, 92), (0, 170, 255), (46, 30, 92), "tails", "open", 5, (0, 224, 255), phones), pink, cyan)
    return sparkle(im, [(430, 70, 24), (786, 60, 30), (760, 470, 18), (450, 440, 18)], (255, 255, 255))


def halloween():
    """A witch between the jack-o'-lantern and the haunted house."""
    def witch(_im, shape, line, T, k):
        shape([(-60, 150), (-150, 180), (-120, 330), (0, 230, 1), (120, 330), (150, 180), (60, 150), (0, 190)], (255, 120, 20), False)
        shape([(-176, -52), (-90, -88), (0, -98), (90, -88), (176, -52), (90, -46), (0, -56), (-90, -46)], (50, 24, 84))
        shape([(-86, -78, 1), (-58, -150), (-20, -226), (62, -262, 1), (40, -206), (62, -150), (86, -78, 1), (0, -92)], (74, 36, 120))
        shape([(-84, -80, 1), (-74, -112), (0, -126), (74, -112), (84, -80, 1), (0, -94)], (255, 130, 20))
        shape([(-17, -122), (17, -122), (17, -90), (-17, -90)], (255, 226, 90))
    im = gen_scene_tiles.halloween()
    im = place(im, person(620, 338, 138, (176, 110, 240), (110, 230, 60), (58, 28, 96), "long", "open", 5, (120, 255, 60), witch, -3),
               (255, 140, 30), (150, 60, 255))
    return sparkle(im, [(440, 90, 20), (800, 420, 16), (1010, 160, 18)], (190, 255, 130))


def christmas():
    """Wrapped up warm between the tree and the cabin."""
    def winter(_im, shape, line, T, k):
        shape([(-96, 108), (0, 136), (96, 108), (112, 160), (60, 196), (0, 200), (-60, 196), (-112, 160)], (30, 150, 80), False)
        shape([(30, 170), (88, 164), (100, 330), (40, 336)], (24, 126, 66), False)
        for v in (220, 270):
            line([(36, v), (96, v - 4)], (240, 246, 240), 11, False)
        shape([(-100, -62), (-84, -130), (-20, -182), (60, -190), (138, -120), (160, -20), (124, -40), (96, -62), (0, -84)], (214, 26, 40))
        shape([(-112, -52), (-108, -92), (0, -114), (108, -92), (112, -52), (0, -76)], (250, 250, 255))
        shape([(126, -40), (160, -52), (186, -20), (164, 14), (130, 4)], (250, 250, 255))
    im = gen_scene_tiles.christmas()
    im = place(im, person(720, 316, 140, (246, 214, 150), (40, 170, 110), (206, 34, 46), "bob", "smile", -5, (250, 250, 255), winter),
               (255, 120, 90), (255, 200, 120))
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
        finish(TILES[name](), name.lower().replace(" ", "_"))

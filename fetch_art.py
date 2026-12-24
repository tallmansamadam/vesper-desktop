"""
fetch_art.py - Rebuild the scene tiles made from openly licensed artwork.

Unlike the fan art fetch_photos.py finds, every image here is public domain or
under a licence that allows redistribution with credit. Titles, artists and
licences are in CREDITS.md: update it whenever a picture changes.

The pictures are only cropped, scaled down and darkened along the bottom so the
name stays legible. Keep it that way for David Revoy's paintings: he does not
allow AI-generated derivatives of his work.

Run:   python fetch_art.py [scene name ...]        (needs Pillow, internet)
"""

import io
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor

from PIL import Image

from gen_scene_tiles import H, W, finish

UA = {"User-Agent": "vesper-tile-art/1.0"}
REVOY = "https://www.peppercarrot.com/0_sources/0ther/%s_by-David-Revoy.jpg"
OGA = "https://opengameart.org/sites/default/files/"


def comic(episode, page=""):
    """A text-free page of David Revoy's Pepper&Carrot, or the cover."""
    return ("https://www.peppercarrot.com/0_sources/%s/low-res/gfx-only/gfx_Pepper-and-Carrot_by-David-Revoy_E%s%s.jpg"
            % (episode, episode[2:4], page))


# tile name: (image, crop left, crop top, crop width), as fractions of the
# image's width, height and width. The crop's height follows from the tile shape.
ART = {
    "snow": (REVOY % "wallpapers/low-res/2017-12-08_Episode-24", 0.06, 0.02, 0.94),
    "halloween": (comic("ep11_The-Witches-of-Chaosah"), 0.0, 0.08, 1.0),
    "christmas": (REVOY % "wallpapers/low-res/2019-12-09_Unity-tree", 0.0, 0.14, 1.0),
    "horizon": (REVOY % "wallpapers/low-res/2018-06-03_Komona-sunset-dark", 0.0, 0.12, 1.0),
    "fire_and_ice": (comic("ep34_The-Knighting-of-Shichimi", "P01"), 0.045, 0.036, 0.91),
    "hearth": (REVOY % "misc/low-res/2020-10-01_Sintel-10-years-Bday", 0.0, 0.0, 1.0),
    "movie_night": (comic("ep27_Coriander-s-Invention", "P06"), 0.05, 0.505, 0.90),
    "dinner_party": (comic("ep39_The-Tavern", "P11"), 0.045, 0.575, 0.91),
    "speakeasy": (comic("ep39_The-Tavern", "P10"), 0.235, 0.57, 0.71),
    "velvet_lounge": (comic("ep27_Coriander-s-Invention", "P04"), 0.045, 0.036, 0.55),
    "cathedral": (comic("ep28_The-Festivities", "P01"), 0.26, 0.27, 0.68),
    "coral_reef": (OGA + "orig_3.png", 0.0, 0.0, 1.0),
    "wisteria": ("https://upload.wikimedia.org/wikipedia/commons/a/a3/100_views_edo_057.jpg", 0.07, 0.30, 0.78),
    "vaporwave": (OGA + "sunset1_0.png", 0.0, 0.0, 1.0),
    "arcade": (OGA + "cover_21.png", 0.15, 0.615, 0.55),
}


def build(name):
    url, left, top, width = ART[name]
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60) as r:
        im = Image.open(io.BytesIO(r.read())).convert("RGB")
    im.info.clear()     # drop embedded colour profiles, which can dwarf the tile
    x, y, w = left * im.width, top * im.height, width * im.width
    h = w * H / W
    y = max(0, min(y, im.height - h))
    finish(im.crop((round(x), round(y), round(x + w), round(y + h))).resize((W, H), Image.LANCZOS), name)
    return name


def main():
    names = [a.lower().replace(" ", "_") for a in sys.argv[1:]] or list(ART)
    unknown = [n for n in names if n not in ART]
    if unknown:
        sys.exit("No artwork for: " + ", ".join(unknown))
    with ThreadPoolExecutor(4) as pool:
        for name in pool.map(build, names):
            print("OK", name)


if __name__ == "__main__":
    main()

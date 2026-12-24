"""
fetch_art.py - Rebuild the scene tiles made from openly licensed artwork.

Unlike the fan art fetch_photos.py finds, every image here is under a Creative
Commons licence that allows redistribution with credit. Titles, artists and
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
FLICKR = "https://live.staticflickr.com/"
COMMONS = "https://thumb.wikimedia.org/wikipedia/commons/thumb/"
_ARCADE = ("DFC_0847_A_person_stands_at_a_claw_machine_in_a_dimly_lit_arcade_surrounded_by"
           "_colorful_glowing_game_cabinets_and_neon_lights.jpg")
_REEF = "A_coral_reef_in_the_Red_Sea._Colour_line_block._Wellcome_V0022831.jpg"

# tile name: (image, crop left, crop top, crop width), as fractions of the
# image's width, height and width. The crop's height follows from the tile shape.
ART = {
    "snow": (REVOY % "wallpapers/low-res/2017-12-08_Episode-24", 0.06, 0.02, 0.94),
    "halloween": (REVOY % "misc/low-res/2020-10-31_Scene_for-Spritely-project", 0.14, 0.10, 0.76),
    "christmas": (REVOY % "wallpapers/low-res/2019-12-09_Unity-tree", 0.0, 0.14, 1.0),
    "horizon": (REVOY % "wallpapers/low-res/2018-06-03_Komona-sunset-dark", 0.0, 0.12, 1.0),
    "fire_and_ice": (REVOY % "misc/low-res/2022-10-25_Discuss-with-the-dragon", 0.12, 0.0, 0.88),
    "hearth": (REVOY % "misc/low-res/2021-12-24_holidays", 0.0, 0.0, 1.0),
    "movie_night": (REVOY % "misc/low-res/2023-11-15_Pepper-at-Capitole-du-Libre-2023", 0.02, 0.0, 0.97),
    "dinner_party": (REVOY % "artworks/low-res/2024-05-05_Ten-Years-Anniversary", 0.0, 0.09, 1.0),
    "speakeasy": (REVOY % "misc/low-res/2025-05-05_A-Drink-Alone", 0.0, 0.16, 1.0),
    "velvet_lounge": (REVOY % "artworks/low-res/2020-05-09_Saffron-steampunk-clothes", 0.0, 0.0, 1.0),
    "vaporwave": (REVOY % "misc/low-res/2021-09-29_Lofi_Cyberpunk_by_David-Revoy", 0.0, 0.05, 1.0),
    "cathedral": (FLICKR + "606/22578813079_ba176e8070_b.jpg", 0.0, 0.12, 1.0),
    "wisteria": (FLICKR + "4018/4616630179_1fc8345b52_b.jpg", 0.0, 0.0, 1.0),
    "coral_reef": (COMMONS + "6/63/" + _REEF + "/1280px-" + _REEF, 0.07, 0.13, 0.86),
    "arcade": (COMMONS + "a/a9/" + _ARCADE + "/1280px-" + _ARCADE, 0.0, 0.05, 1.0),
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

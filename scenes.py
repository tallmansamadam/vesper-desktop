"""
scenes.py - Scene presets for LIFX lights.

A "scene" is just data: edit, add, or remove entries in SCENES freely.
Each scene applies a coordinated look across ALL discovered lights and turns
them on. Four kinds:

    "white"   - same colour temperature on every light
    "color"   - same single RGB colour on every light
    "palette" - cycle a list of RGB colours across the lights, so each bulb
                gets a different (but coordinated) colour for a layered look
    "walls"   - two facing walls of four sconces, 1-4 on one and 5-8 on the
                other; four colours: first wall outer pair, inner pair,
                second wall outer pair, inner pair. Never shuffled, and a
                darker colour is a dimmer sconce

Fields:
    name    : button label
    kind    : "white" | "color" | "palette" | "walls"
    pct     : brightness 0..100
    kelvin  : (white only) colour temperature 2500..9000
    rgb     : (color only) (r, g, b) 0..255
    colors  : (palette and walls) list of (r, g, b)
    art     : OPTIONAL explicit gradient stops for the tile artwork; if omitted
              it is derived from the scene's colours by tile_stops().

The GUI renders each scene as a gradient-art tile (see art.py + tile_stops).
"""

import random
import re

from lifx_lan import rgb_to_hsbk

# Approximate RGB tints for white colour temperatures, used for tile art.
_WHITE_TINTS = {
    2100: (255, 176, 112),
    2700: (255, 197, 143),
    3200: (255, 214, 170),
    4800: (255, 241, 224),
    6500: (210, 230, 255),
    8000: (205, 226, 255),
}

SCENES = [
    # --- whites -------------------------------------------------------------
    {"name": "Relax",      "kind": "white", "pct": 28,  "kelvin": 2100},
    {"name": "Reading",    "kind": "white", "pct": 70,  "kelvin": 2700},
    {"name": "Focus",      "kind": "white", "pct": 100, "kelvin": 4800},
    {"name": "Energize",   "kind": "white", "pct": 100, "kelvin": 6500},

    # --- warm single-colour moods ------------------------------------------
    {"name": "Candlelight", "kind": "color", "pct": 18, "rgb": (255, 110, 20)},
    {"name": "Nightlight",  "kind": "color", "pct": 3,  "rgb": (255, 80, 10)},
    {"name": "Cinema",      "kind": "color", "pct": 12, "rgb": (45, 0, 95)},

    # --- multi-colour palettes (each bulb a different hue) ------------------
    {"name": "Fireplace",  "kind": "palette", "pct": 35,
     "colors": [(255, 70, 0), (255, 120, 20), (190, 35, 0)]},
    {"name": "Sunset",     "kind": "palette", "pct": 55,
     "colors": [(255, 94, 0), (255, 40, 70), (150, 0, 130)]},
    {"name": "Golden Hour", "kind": "palette", "pct": 60,
     "colors": [(255, 175, 45), (255, 110, 30), (220, 60, 40)]},
    {"name": "Ocean",      "kind": "palette", "pct": 60,
     "colors": [(0, 80, 220), (0, 170, 190), (0, 210, 120)]},
    {"name": "Lagoon",     "kind": "palette", "pct": 60,
     "colors": [(0, 175, 150), (60, 195, 100), (20, 135, 120), (110, 180, 70)]},
    {"name": "Deep Sea",   "kind": "palette", "pct": 42,
     "colors": [(0, 40, 120), (0, 90, 150), (0, 140, 140)]},
    {"name": "Forest",     "kind": "palette", "pct": 52,
     "colors": [(30, 170, 40), (120, 190, 0), (0, 150, 95)]},
    {"name": "Aurora",     "kind": "palette", "pct": 65,
     "colors": [(0, 255, 150), (60, 120, 255), (170, 0, 255)]},
    {"name": "Galaxy",     "kind": "palette", "pct": 55,
     "colors": [(40, 0, 120), (120, 0, 200), (220, 0, 160)]},
    {"name": "Ultraviolet", "kind": "palette", "pct": 60,
     "colors": [(80, 0, 200), (150, 0, 255), (220, 40, 255)]},
    {"name": "Berry",      "kind": "palette", "pct": 60,
     "colors": [(200, 0, 90), (150, 0, 140), (90, 0, 160)]},
    {"name": "Neon",       "kind": "palette", "pct": 85,
     "colors": [(255, 0, 130), (0, 200, 255), (175, 0, 255)]},
    {"name": "Citrus",     "kind": "palette", "pct": 75,
     "colors": [(255, 200, 0), (255, 120, 0), (180, 220, 0)]},
    {"name": "Tropical",   "kind": "palette", "pct": 75,
     "colors": [(255, 90, 0), (255, 0, 120), (0, 200, 180)]},
    {"name": "Rainbow",    "kind": "palette", "pct": 80,
     "colors": [(255, 0, 0), (255, 140, 0), (255, 230, 0),
                (0, 200, 60), (0, 120, 255), (150, 0, 255)]},
    {"name": "Party",      "kind": "palette", "pct": 82,
     "colors": [(255, 0, 80), (0, 120, 255), (150, 0, 255),
                (0, 220, 80), (255, 150, 0)]},

    # --- expanded set -------------------------------------------------------
    {"name": "Sunrise",   "kind": "palette", "pct": 60,
     "colors": [(255, 160, 90), (255, 110, 150), (255, 205, 120)]},
    {"name": "Sakura",    "kind": "palette", "pct": 60,
     "colors": [(255, 170, 205), (255, 120, 175), (255, 205, 225)]},
    {"name": "Lavender",  "kind": "palette", "pct": 50,
     "colors": [(180, 150, 255), (205, 170, 240), (150, 115, 230)]},
    {"name": "Mint",      "kind": "palette", "pct": 60,
     "colors": [(120, 235, 200), (80, 220, 185), (170, 245, 215)]},
    {"name": "Storm",     "kind": "palette", "pct": 55,
     "colors": [(40, 60, 110), (70, 130, 210), (120, 205, 255)]},
    {"name": "Lava",      "kind": "palette", "pct": 55,
     "colors": [(255, 55, 0), (190, 15, 0), (255, 120, 25)]},
    {"name": "Moonlight", "kind": "white",   "pct": 28, "kelvin": 8000},
    {"name": "Twilight",  "kind": "palette", "pct": 50,
     "colors": [(60, 45, 135), (120, 70, 185), (45, 65, 150)]},
    {"name": "Autumn",    "kind": "palette", "pct": 55,
     "colors": [(220, 90, 20), (200, 40, 20), (240, 170, 40)]},
    # Northern lights over snow. Dim, for a day when little light comes in.
    {"name": "Snow",      "kind": "palette", "pct": 38,
     "colors": [(60, 125, 255), (130, 70, 255), (190, 220, 255),
                (185, 135, 255), (70, 205, 225)]},

    # --- places, not just palettes -----------------------------------------
    {"name": "Fireflies", "kind": "palette", "pct": 22,
     "colors": [(190, 255, 90), (120, 200, 60), (40, 70, 40)]},
    {"name": "Onsen",     "kind": "palette", "pct": 40,
     "colors": [(255, 190, 120), (200, 235, 190), (255, 150, 90)]},
    {"name": "Shrine",    "kind": "palette", "pct": 45,
     "colors": [(255, 60, 40), (255, 150, 50), (200, 20, 30)]},
    {"name": "Koi Pond",  "kind": "palette", "pct": 48,
     "colors": [(0, 130, 110), (255, 120, 40), (20, 90, 80)]},
    {"name": "Lantern Festival", "kind": "palette", "pct": 58,
     "colors": [(255, 130, 40), (255, 80, 60), (255, 190, 90)]},
    {"name": "Bamboo Grove", "kind": "palette", "pct": 50,
     "colors": [(70, 160, 70), (130, 200, 90), (30, 110, 70)]},
    {"name": "Starfall",  "kind": "palette", "pct": 35,
     "colors": [(60, 60, 170), (140, 120, 255), (230, 235, 255)]},
    {"name": "Halloween", "kind": "palette", "pct": 45,
     "colors": [(255, 95, 0), (130, 0, 220), (255, 130, 10), (80, 255, 0)]},
    {"name": "Christmas", "kind": "palette", "pct": 60,
     "colors": [(255, 0, 0), (0, 200, 40), (255, 180, 90)]},
    {"name": "Survival Horror", "kind": "palette", "pct": 14,
     "colors": [(200, 0, 0), (110, 190, 50), (70, 100, 200)]},

    # --- two facing walls ---------------------------------------------------
    # Each wall is symmetrical, so it makes no difference which end the
    # numbering starts from.
    {"name": "Horizon", "kind": "walls", "pct": 55,
     "colors": [(255, 60, 30), (255, 150, 40), (45, 35, 130), (100, 60, 180)]},
    {"name": "Fire and Ice", "kind": "walls", "pct": 60,
     "colors": [(255, 50, 0), (255, 130, 30), (0, 90, 255), (110, 200, 255)]},
    {"name": "Hearth", "kind": "walls", "pct": 42,
     "colors": [(210, 45, 0), (255, 115, 20), (110, 50, 15), (150, 80, 30)]},
    {"name": "Movie Night", "kind": "walls", "pct": 16,
     "colors": [(255, 110, 35), (90, 35, 10), (255, 110, 35), (90, 35, 10)]},
    {"name": "Dinner Party", "kind": "walls", "pct": 45,
     "colors": [(215, 90, 45), (255, 165, 85), (215, 90, 45), (255, 165, 85)]},
    {"name": "Speakeasy", "kind": "walls", "pct": 30,
     "colors": [(0, 130, 75), (255, 140, 40), (0, 130, 75), (255, 140, 40)]},
    {"name": "Velvet Lounge", "kind": "walls", "pct": 30,
     "colors": [(130, 0, 70), (225, 30, 60), (90, 0, 130), (170, 20, 120)]},
    {"name": "Cathedral", "kind": "walls", "pct": 45,
     "colors": [(190, 0, 40), (255, 170, 50), (20, 50, 205), (255, 170, 50)]},
    {"name": "Coral Reef", "kind": "walls", "pct": 58,
     "colors": [(0, 100, 215), (0, 200, 190), (0, 100, 215), (255, 105, 85)]},
    {"name": "Wisteria", "kind": "walls", "pct": 50,
     "colors": [(60, 150, 75), (185, 130, 255), (110, 70, 215), (185, 130, 255)]},
    {"name": "Vaporwave", "kind": "walls", "pct": 70,
     "colors": [(255, 0, 140), (255, 90, 185), (0, 185, 255), (110, 70, 255)]},
    {"name": "Arcade", "kind": "walls", "pct": 75,
     "colors": [(255, 0, 90), (0, 220, 255), (0, 220, 255), (255, 0, 90)]},
]


# --------------------------------------------------------------------------
# Colour helpers for tile artwork
# --------------------------------------------------------------------------

def _mul(c, f):
    return tuple(max(0, min(255, int(ch * f))) for ch in c)


def _tint(c, f):
    return tuple(max(0, min(255, int(ch + (255 - ch) * f))) for ch in c)


def tile_stops(scene):
    """Return the list of RGB gradient stops used to render a scene's tile."""
    if "art" in scene:
        return scene["art"]
    if scene["kind"] in ("palette", "walls"):
        cols = scene["colors"]
        # Lead with a darkened first colour so the gradient has depth.
        return [_mul(cols[0], 0.55)] + list(cols)
    if scene["kind"] == "color":
        base = scene["rgb"]
    else:  # white
        base = _WHITE_TINTS.get(scene["kelvin"], (255, 230, 200))
    return [_mul(base, 0.45), base, _tint(base, 0.4)]


def swatch(scene):
    """A single representative colour for a scene (for fallbacks)."""
    stops = tile_stops(scene)
    return stops[len(stops) // 2]


# --------------------------------------------------------------------------
# Photo search queries (used by fetch_photos.py to pull tile imagery)
# --------------------------------------------------------------------------

# Topic terms for anime-category image search (see fetch_photos.py / Wallhaven).
QUERIES = {
    "Relax":       "lofi",
    "Reading":     "books room library",
    "Focus":       "studying",
    "Energize":    "office",
    "Candlelight": "candle fire dark",
    "Nightlight":  "starry night sky",
    "Cinema":      "purple dark",
    "Fireplace":   "fireplace",
    "Sunset":      "sunset scenery",
    "Golden Hour": "golden sunset field",
    "Ocean":       "underwater sunlight",
    "Lagoon":      "tropical water",
    "Deep Sea":    "underwater ocean blue",
    "Forest":      "forest green nature",
    "Aurora":      "aurora night sky",
    "Galaxy":      "galaxy stars space",
    "Ultraviolet": "purple neon glow",
    "Berry":       "pink flowers scenery",
    "Neon":        "neon city night",
    "Citrus":      "orange sunset sky",
    "Tropical":    "beach summer sunset",
    "Rainbow":     "rainbow colorful sky",
    "Party":       "fireworks festival night",
    "Sunrise":     "sunrise",
    "Sakura":      "sakura",
    "Lavender":    "lavender",
    "Mint":        "mint green",
    "Storm":       "lightning storm",
    "Lava":        "lava",
    "Moonlight":   "moonlight",
    "Twilight":    "dusk sky",
    "Autumn":      "autumn leaves",
    "Snow":        "snow aurora",
    "Fireflies":   "fireflies",
    "Onsen":       "hot spring",
    "Shrine":      "torii shrine",
    "Koi Pond":    "koi pond",
    "Lantern Festival": "lantern festival",
    "Bamboo Grove": "bamboo",
    "Starfall":    "shooting stars night",
    "Halloween":   "halloween",
    "Christmas":   "christmas",
    "Survival Horror": "horror",
    "Horizon": "sunset horizon",
    "Fire and Ice": "fire ice",
    "Hearth": "fireplace cabin",
    "Movie Night": "cinema",
    "Dinner Party": "restaurant night",
    "Speakeasy": "bar night",
    "Velvet Lounge": "red velvet",
    "Cathedral": "stained glass",
    "Coral Reef": "coral reef",
    "Wisteria": "wisteria",
    "Vaporwave": "vaporwave",
    "Arcade": "arcade",
}


def scene_query(scene):
    return QUERIES.get(scene["name"], scene["name"])


# --------------------------------------------------------------------------
# Audio ambience per scene (keys map to loops generated by ambience.py)
# --------------------------------------------------------------------------

AMBIENCE = {
    "Relax": "warm",         "Reading": "cafe",       "Focus": "rain",
    "Energize": "birds",     "Candlelight": "fire",   "Nightlight": "night",
    "Cinema": "drone",       "Fireplace": "fire",     "Sunset": "seagulls",
    "Golden Hour": "cicadas", "Ocean": "ocean",       "Lagoon": "stream",
    "Deep Sea": "underwater", "Forest": "birds",      "Aurora": "shimmer",
    "Galaxy": "deep_space",  "Ultraviolet": "drone",  "Berry": "chimes",
    "Neon": "city",          "Citrus": "cicadas",     "Tropical": "seagulls",
    "Rainbow": "club",       "Party": "crowd",        "Sunrise": "birds",
    "Sakura": "chimes",      "Lavender": "warm",      "Mint": "wind",
    "Storm": "storm",        "Lava": "fire",          "Moonlight": "night",
    "Twilight": "night",     "Autumn": "leaves",      "Snow": "wind",
    "Fireflies": "cicadas",  "Onsen": "stream",       "Shrine": "chimes",
    "Koi Pond": "stream",    "Lantern Festival": "crowd",
    "Bamboo Grove": "leaves", "Starfall": "deep_space",
    "Halloween": "night",    "Christmas": "chimes",
    "Survival Horror": "drone",
    "Horizon": "seagulls",
    "Fire and Ice": "fire",
    "Hearth": "fire",
    "Movie Night": "drone",
    "Dinner Party": "cafe",
    "Speakeasy": "cafe",
    "Velvet Lounge": "warm",
    "Cathedral": "chimes",
    "Coral Reef": "underwater",
    "Wisteria": "wind",
    "Vaporwave": "city",
    "Arcade": "club",
}

# Synth simulacrum to use when a real recording (<key>.ogg) is unavailable.
FALLBACK = {
    "birds": "forest", "crowd": "club", "city": "rain", "cicadas": "night",
    "stream": "ocean", "seagulls": "ocean", "cafe": "warm", "chimes": "shimmer",
}


def scene_ambience(scene):
    return AMBIENCE.get(scene["name"], "warm")


# --------------------------------------------------------------------------
# Applying a scene to lights
# --------------------------------------------------------------------------

def _set_rgb_at(lan, light, r, g, b, pct, duration_ms):
    hue, sat, _bri, _k = rgb_to_hsbk(r, g, b)
    bri = int(max(0, min(100, pct)) / 100 * 65535)
    lan.set_color(light, hue, sat, bri, light.hsbk[3], duration_ms)


def _assignment(colors, n, shuffle):
    """Spread a palette across n lights, shuffled so re-applying re-mixes it."""
    out = []
    while len(out) < n:
        chunk = list(colors)
        if shuffle:
            random.shuffle(chunk)
        out.extend(chunk)
    return out[:n]


def _split_label(label):
    """Split "Den 3" into its room and number (None unless numbered 1-8)."""
    m = re.fullmatch(r"(.*?)([0-9]+)", label.strip())
    if not m or not 1 <= int(m.group(2)) <= 8:
        return None
    return m.group(1).strip().lower(), int(m.group(2))


def wall_slots(labels):
    """Which sconce (0-7) each light is, for a "walls" scene; None is a light
    on neither wall. Goes by the number in the name rather than position in the
    list, so an unreachable bulb doesn't shift the rest along, and only by the
    room with the most numbered lights, so "Skylight 1" isn't taken for
    "Den 1". Lights not numbered past 4 are spread over both walls in order."""
    parsed = [_split_label(l) for l in labels]
    rooms = [p[0] for p in parsed if p]
    room = max((p[0] for p in parsed if p and p[1] > 4), key=rooms.count, default=None)
    if room is not None and rooms.count(room) * 2 >= len(labels):
        return [p[1] - 1 if p and p[0] == room else None for p in parsed]
    return [i * 8 // len(labels) for i in range(len(labels))]


def wall_light(scene, slot):
    """(rgb, pct) for one light of a "walls" scene. A light on neither wall
    takes the first wall's inner colour, held low so the walls lead."""
    if slot is None:
        rgb, level = scene["colors"][1], 0.4
    else:
        rgb, level = scene["colors"][slot // 4 * 2 + (slot % 4 in (1, 2))], 1.0
    return rgb, scene["pct"] * max(rgb) / 255 * level


def apply_scene(lan, lights, scene, power_on=True, duration_ms=800, shuffle=True):
    """Apply a scene dict across the given lights (and turn them on).

    For palette scenes the colour-to-bulb assignment is shuffled on every call,
    so clicking the same scene again re-mixes which light shows which colour.
    """
    kind = scene["kind"]
    pct = scene.get("pct", 100)
    assignment = (_assignment(scene["colors"], len(lights), shuffle)
                  if kind == "palette" else None)
    slots = wall_slots([l.label for l in lights]) if kind == "walls" else None
    for i, light in enumerate(lights):
        if kind == "white":
            lan.set_white(light, pct, scene["kelvin"], duration_ms)
        elif kind == "color":
            _set_rgb_at(lan, light, *scene["rgb"], pct, duration_ms)
        elif kind == "palette":
            _set_rgb_at(lan, light, *assignment[i], pct, duration_ms)
        elif kind == "walls":
            rgb, level = wall_light(scene, slots[i])
            _set_rgb_at(lan, light, *rgb, level, duration_ms)
        if power_on:
            lan.set_power(light, True, duration_ms)

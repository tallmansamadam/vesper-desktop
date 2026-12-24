//! Scene presets, ambience mapping and scene application, ported verbatim
//! from scenes.py. A scene is pure data; palette assignment is re-shuffled
//! on every application so re-clicking a scene re-mixes the bulbs. A `walls`
//! scene is the exception: each colour belongs to a place in the room.

use std::sync::Arc;

use crate::color::rgb_to_hsbk;
use crate::controller::Controller;
use crate::effects::Mode;
use crate::light::Light;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    White,
    Color,
    Palette,
    /// Two facing walls of four sconces: 1-4 on one, 5-8 on the other.
    /// `colors` is [first wall outer pair, inner pair, second wall outer
    /// pair, inner pair]; a darker colour is a dimmer sconce.
    Walls,
}

pub struct Scene {
    pub name: &'static str,
    pub kind: Kind,
    pub pct: f32,
    pub kelvin: u16,
    pub rgb: [u8; 3],
    pub colors: &'static [[u8; 3]],
}

const fn white(name: &'static str, pct: f32, kelvin: u16) -> Scene {
    Scene { name, kind: Kind::White, pct, kelvin, rgb: [255, 255, 255], colors: &[] }
}

const fn color(name: &'static str, pct: f32, rgb: [u8; 3]) -> Scene {
    Scene { name, kind: Kind::Color, pct, kelvin: 3500, rgb, colors: &[] }
}

const fn palette(name: &'static str, pct: f32, colors: &'static [[u8; 3]]) -> Scene {
    Scene { name, kind: Kind::Palette, pct, kelvin: 3500, rgb: [255, 255, 255], colors }
}

const fn walls(name: &'static str, pct: f32, colors: &'static [[u8; 3]]) -> Scene {
    Scene { name, kind: Kind::Walls, pct, kelvin: 3500, rgb: [255, 255, 255], colors }
}

pub static SCENES: &[Scene] = &[
    white("Relax", 28.0, 2100),
    white("Reading", 70.0, 2700),
    white("Focus", 100.0, 4800),
    white("Energize", 100.0, 6500),
    color("Candlelight", 18.0, [255, 110, 20]),
    color("Nightlight", 3.0, [255, 80, 10]),
    color("Cinema", 12.0, [45, 0, 95]),
    palette("Fireplace", 35.0, &[[255, 70, 0], [255, 120, 20], [190, 35, 0]]),
    palette("Sunset", 55.0, &[[255, 94, 0], [255, 40, 70], [150, 0, 130]]),
    palette("Golden Hour", 60.0, &[[255, 175, 45], [255, 110, 30], [220, 60, 40]]),
    palette("Ocean", 60.0, &[[0, 80, 220], [0, 170, 190], [0, 210, 120]]),
    palette("Lagoon", 60.0, &[[0, 175, 150], [60, 195, 100], [20, 135, 120], [110, 180, 70]]),
    palette("Deep Sea", 42.0, &[[0, 40, 120], [0, 90, 150], [0, 140, 140]]),
    palette("Forest", 52.0, &[[30, 170, 40], [120, 190, 0], [0, 150, 95]]),
    palette("Aurora", 65.0, &[[0, 255, 150], [60, 120, 255], [170, 0, 255]]),
    palette("Galaxy", 55.0, &[[40, 0, 120], [120, 0, 200], [220, 0, 160]]),
    palette("Ultraviolet", 60.0, &[[80, 0, 200], [150, 0, 255], [220, 40, 255]]),
    palette("Berry", 60.0, &[[200, 0, 90], [150, 0, 140], [90, 0, 160]]),
    palette("Neon", 85.0, &[[255, 0, 130], [0, 200, 255], [175, 0, 255]]),
    palette("Citrus", 75.0, &[[255, 200, 0], [255, 120, 0], [180, 220, 0]]),
    palette("Tropical", 75.0, &[[255, 90, 0], [255, 0, 120], [0, 200, 180]]),
    palette("Rainbow", 80.0, &[
        [255, 0, 0], [255, 140, 0], [255, 230, 0],
        [0, 200, 60], [0, 120, 255], [150, 0, 255],
    ]),
    palette("Party", 82.0, &[
        [255, 0, 80], [0, 120, 255], [150, 0, 255], [0, 220, 80], [255, 150, 0],
    ]),
    palette("Sunrise", 60.0, &[[255, 160, 90], [255, 110, 150], [255, 205, 120]]),
    palette("Sakura", 60.0, &[[255, 170, 205], [255, 120, 175], [255, 205, 225]]),
    palette("Lavender", 50.0, &[[180, 150, 255], [205, 170, 240], [150, 115, 230]]),
    palette("Mint", 60.0, &[[120, 235, 200], [80, 220, 185], [170, 245, 215]]),
    palette("Storm", 55.0, &[[40, 60, 110], [70, 130, 210], [120, 205, 255]]),
    palette("Lava", 55.0, &[[255, 55, 0], [190, 15, 0], [255, 120, 25]]),
    white("Moonlight", 28.0, 8000),
    palette("Twilight", 50.0, &[[60, 45, 135], [120, 70, 185], [45, 65, 150]]),
    palette("Autumn", 55.0, &[[220, 90, 20], [200, 40, 20], [240, 170, 40]]),
    // Northern lights over snow. Dim, for a day when little light comes in.
    palette("Snow", 38.0, &[
        [60, 125, 255], [130, 70, 255], [190, 220, 255], [185, 135, 255], [70, 205, 225],
    ]),

    // --- places, not just palettes ------------------------------------------
    palette("Fireflies", 22.0, &[[190, 255, 90], [120, 200, 60], [40, 70, 40]]),
    palette("Onsen", 40.0, &[[255, 190, 120], [200, 235, 190], [255, 150, 90]]),
    palette("Shrine", 45.0, &[[255, 60, 40], [255, 150, 50], [200, 20, 30]]),
    palette("Koi Pond", 48.0, &[[0, 130, 110], [255, 120, 40], [20, 90, 80]]),
    palette("Lantern Festival", 58.0, &[[255, 130, 40], [255, 80, 60], [255, 190, 90]]),
    palette("Bamboo Grove", 50.0, &[[70, 160, 70], [130, 200, 90], [30, 110, 70]]),
    palette("Starfall", 35.0, &[[60, 60, 170], [140, 120, 255], [230, 235, 255]]),

    // --- occasions ----------------------------------------------------------
    // Pumpkin orange leads; purple and slime green are the accents.
    palette("Halloween", 45.0, &[[255, 95, 0], [130, 0, 220], [255, 130, 10], [80, 255, 0]]),
    palette("Christmas", 60.0, &[[255, 0, 0], [0, 200, 40], [255, 180, 90]]),
    // For playing horror games: dim enough that the screen stays the brightest
    // thing in the room, in blood red, sickly green and cold moonlight.
    palette("Survival Horror", 14.0, &[[200, 0, 0], [110, 190, 50], [70, 100, 200]]),

    // --- two facing walls (see Kind::Walls) ---------------------------------
    // Each wall is symmetrical, so it makes no difference which end the
    // numbering starts from.
    walls("Horizon", 55.0, &[[255, 60, 30], [255, 150, 40], [45, 35, 130], [100, 60, 180]]),
    walls("Fire and Ice", 60.0, &[[255, 50, 0], [255, 130, 30], [0, 90, 255], [110, 200, 255]]),
    walls("Hearth", 42.0, &[[210, 45, 0], [255, 115, 20], [110, 50, 15], [150, 80, 30]]),
    walls("Movie Night", 16.0, &[[255, 110, 35], [90, 35, 10], [255, 110, 35], [90, 35, 10]]),
    walls("Dinner Party", 45.0, &[[215, 90, 45], [255, 165, 85], [215, 90, 45], [255, 165, 85]]),
    walls("Speakeasy", 30.0, &[[0, 130, 75], [255, 140, 40], [0, 130, 75], [255, 140, 40]]),
    walls("Velvet Lounge", 30.0, &[[130, 0, 70], [225, 30, 60], [90, 0, 130], [170, 20, 120]]),
    walls("Cathedral", 45.0, &[[190, 0, 40], [255, 170, 50], [20, 50, 205], [255, 170, 50]]),
    walls("Coral Reef", 58.0, &[[0, 100, 215], [0, 200, 190], [0, 100, 215], [255, 105, 85]]),
    walls("Wisteria", 50.0, &[[60, 150, 75], [185, 130, 255], [110, 70, 215], [185, 130, 255]]),
    walls("Vaporwave", 70.0, &[[255, 0, 140], [255, 90, 185], [0, 185, 255], [110, 70, 255]]),
    walls("Arcade", 75.0, &[[255, 0, 90], [0, 220, 255], [0, 220, 255], [255, 0, 90]]),
];

/// The effect a scene starts by itself, for scenes that are about movement.
/// Everything else stays still until the user picks an effect.
pub fn scene_motion(name: &str) -> Option<Mode> {
    match name {
        "Survival Horror" => Some(Mode::Haunt),
        _ => None,
    }
}

/// Approximate RGB tints for white colour temperatures (tile art).
fn white_tint(kelvin: u16) -> [u8; 3] {
    match kelvin {
        2100 => [255, 176, 112],
        2700 => [255, 197, 143],
        3200 => [255, 214, 170],
        4800 => [255, 241, 224],
        6500 => [210, 230, 255],
        8000 => [205, 226, 255],
        _ => [255, 230, 200],
    }
}

fn mul(c: [u8; 3], f: f32) -> [u8; 3] {
    [
        (c[0] as f32 * f).clamp(0.0, 255.0) as u8,
        (c[1] as f32 * f).clamp(0.0, 255.0) as u8,
        (c[2] as f32 * f).clamp(0.0, 255.0) as u8,
    ]
}

fn tint(c: [u8; 3], f: f32) -> [u8; 3] {
    [
        (c[0] as f32 + (255.0 - c[0] as f32) * f) as u8,
        (c[1] as f32 + (255.0 - c[1] as f32) * f) as u8,
        (c[2] as f32 + (255.0 - c[2] as f32) * f) as u8,
    ]
}

/// Gradient stops for a scene's fallback tile art.
pub fn tile_stops(sc: &Scene) -> Vec<[u8; 3]> {
    match sc.kind {
        Kind::Palette | Kind::Walls => {
            let mut v = vec![mul(sc.colors[0], 0.55)];
            v.extend_from_slice(sc.colors);
            v
        }
        Kind::Color => vec![mul(sc.rgb, 0.45), sc.rgb, tint(sc.rgb, 0.4)],
        Kind::White => {
            let base = white_tint(sc.kelvin);
            vec![mul(base, 0.45), base, tint(base, 0.4)]
        }
    }
}

/// Scene name -> ambience key (mirrors scenes.py AMBIENCE).
pub fn scene_ambience(name: &str) -> &'static str {
    match name {
        "Relax" => "warm", "Reading" => "cafe", "Focus" => "rain",
        "Energize" => "birds", "Candlelight" => "fire", "Nightlight" => "night",
        "Cinema" => "drone", "Fireplace" => "fire", "Sunset" => "seagulls",
        "Golden Hour" => "cicadas", "Ocean" => "ocean", "Lagoon" => "stream",
        "Deep Sea" => "underwater", "Forest" => "birds", "Aurora" => "shimmer",
        "Galaxy" => "deep_space", "Ultraviolet" => "drone", "Berry" => "chimes",
        "Neon" => "city", "Citrus" => "cicadas", "Tropical" => "seagulls",
        "Rainbow" => "club", "Party" => "crowd", "Sunrise" => "birds",
        "Sakura" => "chimes", "Lavender" => "warm", "Mint" => "wind",
        "Storm" => "storm", "Lava" => "fire", "Moonlight" => "night",
        "Twilight" => "night", "Autumn" => "leaves", "Snow" => "wind",
        "Fireflies" => "cicadas", "Onsen" => "stream", "Shrine" => "chimes",
        "Koi Pond" => "stream", "Lantern Festival" => "crowd",
        "Bamboo Grove" => "leaves", "Starfall" => "deep_space",
        "Halloween" => "night", "Christmas" => "chimes",
        "Survival Horror" => "drone",
        "Horizon" => "seagulls",
        "Fire and Ice" => "fire",
        "Hearth" => "fire",
        "Movie Night" => "drone",
        "Dinner Party" => "cafe",
        "Speakeasy" => "cafe",
        "Velvet Lounge" => "warm",
        "Cathedral" => "chimes",
        "Coral Reef" => "underwater",
        "Wisteria" => "wind",
        "Vaporwave" => "city",
        "Arcade" => "club",
        _ => "warm",
    }
}

/// Synth simulacrum when a real recording (<key>.ogg) is unavailable.
pub fn ambience_fallback(key: &str) -> Option<&'static str> {
    match key {
        "birds" => Some("forest"), "crowd" => Some("club"), "city" => Some("rain"),
        "cicadas" => Some("night"), "stream" => Some("ocean"),
        "seagulls" => Some("ocean"), "cafe" => Some("warm"),
        "chimes" => Some("shimmer"),
        _ => None,
    }
}

fn set_rgb_at(ctrl: &Controller, light: &Light, rgb: [u8; 3], pct: f32, duration_ms: u32) {
    let hsbk = rgb_to_hsbk(rgb[0], rgb[1], rgb[2], 3500);
    let bri = (pct.clamp(0.0, 100.0) / 100.0 * 65535.0) as u16;
    let kelvin = light.hsbk()[3];
    ctrl.set_color(light, hsbk[0], hsbk[1], bri, kelvin, duration_ms);
}

/// Spread a palette across n lights, shuffled so re-applying re-mixes it.
fn assignment(colors: &[[u8; 3]], n: usize, shuffle: bool) -> Vec<[u8; 3]> {
    let mut rng = fastrand::Rng::new();
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let mut chunk = colors.to_vec();
        if shuffle {
            rng.shuffle(&mut chunk);
        }
        out.extend(chunk);
    }
    out.truncate(n);
    out
}

/// Split "Den 3" into its room and number.
fn split_label(label: &str) -> Option<(String, usize)> {
    let label = label.trim();
    let stem = label.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = label[stem.len()..].parse().ok()?;
    Some((stem.trim().to_lowercase(), number))
}

/// Which sconce (0-7) each light is, for a `Walls` scene; None is a light on
/// neither wall. Goes by the number in the name rather than position in the
/// list, so an unreachable bulb doesn't shift the rest along, and only by the
/// room with the most numbered lights, so "Skylight 1" isn't taken for
/// "Den 1". Lights not numbered past 4 are spread over both walls in order.
fn wall_slots(labels: &[String]) -> Vec<Option<usize>> {
    let parsed: Vec<_> = labels
        .iter()
        .map(|l| split_label(l).filter(|(_, n)| (1..=8).contains(n)))
        .collect();
    let size = |room: &str| parsed.iter().flatten().filter(|(r, _)| r == room).count();
    let room = parsed
        .iter()
        .flatten()
        .filter(|(_, n)| *n > 4)
        .map(|(r, _)| r.as_str())
        .max_by_key(|r| size(r));
    match room {
        Some(room) if size(room) * 2 >= labels.len() => parsed
            .iter()
            .map(|p| p.as_ref().filter(|(r, _)| r == room).map(|(_, n)| n - 1))
            .collect(),
        _ => (0..labels.len()).map(|i| Some(i * 8 / labels.len())).collect(),
    }
}

/// Colour and brightness for one light of a `Walls` scene. A light on neither
/// wall takes the first wall's inner colour, held low so the walls lead.
fn wall_light(sc: &Scene, slot: Option<usize>) -> ([u8; 3], f32) {
    let (c, level) = match slot {
        Some(s) => {
            let inner = matches!(s % 4, 1 | 2) as usize;
            (sc.colors[s / 4 * 2 + inner], 1.0)
        }
        None => (sc.colors[1], 0.4),
    };
    let value = c.into_iter().max().unwrap_or(0) as f32 / 255.0;
    (c, sc.pct * value * level)
}

pub fn apply_scene(ctrl: &Controller, lights: &[Arc<Light>], sc: &Scene, shuffle: bool) {
    let duration = 800;
    let assign = if sc.kind == Kind::Palette {
        assignment(sc.colors, lights.len(), shuffle)
    } else {
        Vec::new()
    };
    let slots = if sc.kind == Kind::Walls {
        wall_slots(&lights.iter().map(|l| l.label()).collect::<Vec<_>>())
    } else {
        Vec::new()
    };
    ctrl.each(lights, |i, l| {
        match sc.kind {
            Kind::White => ctrl.set_white(l, sc.pct, sc.kelvin, duration),
            Kind::Color => set_rgb_at(ctrl, l, sc.rgb, sc.pct, duration),
            Kind::Palette => set_rgb_at(ctrl, l, assign[i], sc.pct, duration),
            Kind::Walls => {
                let (rgb, pct) = wall_light(sc, slots[i]);
                set_rgb_at(ctrl, l, rgb, pct, duration);
            }
        }
        ctrl.set_power(l, true, duration);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(labels: &[&str]) -> Vec<Option<usize>> {
        wall_slots(&labels.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn numbered_lights_land_on_their_own_sconce() {
        let got = slots(&["Den 1", "Den 2", "Den 3", "Den 4", "Den 5", "Den 6", "Den 7", "Den 8", "Skylight 1"]);
        let mut want: Vec<_> = (0..8).map(Some).collect();
        want.push(None);
        assert_eq!(got, want);
    }

    #[test]
    fn a_missing_bulb_does_not_shift_the_others() {
        assert_eq!(slots(&["Den 1", "Den 4", "Den 5", "Den 8"]), [Some(0), Some(3), Some(4), Some(7)]);
    }

    #[test]
    fn unnumbered_lights_cover_both_walls() {
        assert_eq!(slots(&["Desk", "Lamp", "Shelf", "Sofa"]), [Some(0), Some(2), Some(4), Some(6)]);
        assert_eq!(slots(&["Lamp 1", "Lamp 2"]), [Some(0), Some(4)]);
        assert!(slots(&[]).is_empty());
    }

    #[test]
    fn wall_scenes_are_symmetrical_and_visible() {
        let mut seen = 0;
        for sc in SCENES.iter().filter(|s| s.kind == Kind::Walls) {
            seen += 1;
            assert_eq!(sc.colors.len(), 4, "{}", sc.name);
            for wall in [0, 4] {
                let at = |i: usize| wall_light(sc, Some(wall + i));
                assert_eq!(at(0), at(3), "{}", sc.name);
                assert_eq!(at(1), at(2), "{}", sc.name);
            }
            for s in 0..8 {
                let pct = wall_light(sc, Some(s)).1;
                assert!(pct >= 4.0 && pct <= sc.pct, "{} sconce {}: {pct}%", sc.name, s + 1);
            }
        }
        assert!(seen > 0);
    }
}

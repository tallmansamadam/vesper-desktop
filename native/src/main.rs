//! Vesper - native multi-vendor smart light controller (Rust + egui).
//!
//! The Rust refactor of lifx_gui.py: same dark dial-driven UI, same six
//! vendors, same scenes/effects/screen-sync/ambience - but a single static
//! exe that cold-starts in tens of milliseconds.

#![windows_subsystem = "windows"]

mod ambience;
mod color;
mod config;
mod controller;
mod custom;
mod effects;
mod govee;
mod hue;
mod knob;
mod known;
mod lifx;
mod light;
mod music;
mod nanoleaf;
mod nixie;
mod noise;
mod scenes;
mod schedule;
mod screen;
mod single;
mod skin;
mod splash;
mod startup_sound;
mod system;
mod theme;
mod util;
mod wiz;
mod yeelight;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Rounding,
    Sense, Stroke, TextureHandle, Vec2,
};

use crate::ambience::Ambience;
use crate::color::display_rgb;
use crate::config::LightGroup;
use crate::controller::{merge, sort_lights, Controller};
use crate::effects::{Driver, Mode};
use crate::knob::{knob, toggle};
use crate::light::Light;
use crate::scenes::{apply_scene, scene_ambience, scene_motion, tile_stops, Scene, SCENES};

const TILE_W: f32 = 152.0;
const TILE_H: f32 = 84.0;

// --------------------------------------------------------------------------
// Cross-thread messages
// --------------------------------------------------------------------------

enum Msg {
    Status(String, bool),
    /// Remembered lights that answered at their saved address; discovery is
    /// still running.
    Known(Vec<Arc<Light>>),
    Discovered(Vec<Arc<Light>>),
    /// Lights the background watcher found that weren't listed: remembered
    /// bulbs switched back on, or new ones.
    Rejoined(Vec<Arc<Light>>),
    Refresh,
    Texture(&'static str, TextureHandle),
    PlayAmbience(&'static str),
    /// A scene with its own effect has finished applying.
    SceneMotion(usize),
    Rediscover,
    SunriseDone,
    AddLight(Arc<Light>),
}

/// The "how to add these lights" dialogs. Adding a brand always needs a step
/// on the hardware itself, so each button explains what to do before it starts
/// waiting for it.
#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    Hue,
    Nanoleaf,
    ByIp,
}

/// The "how the dials work" guide: shown once on first run (and from the
/// toolbar's "?" after), with a practice dial that ticks off each gesture as
/// it's tried. People who've never used a DAW try to twist the knobs, or tap
/// them, and conclude they're broken.
#[derive(Default)]
struct KnobGuide {
    value: f32,
    dragged: bool,
    wheeled: bool,
    reset: bool,
}

impl KnobGuide {
    fn new() -> KnobGuide {
        KnobGuide {
            value: 30.0,
            ..Default::default()
        }
    }
}

/// Deferred user intents collected during the UI pass (avoids borrow
/// tangles) plus wheel-debounced commits.
enum Act {
    Discover,
    AllPower(bool),
    PairHue,
    PairNano,
    Scene(usize),
    ApplyCustom(usize),
    SaveScene,
    DeleteScene(usize),
    AddSchedule,
    DeleteSchedule(usize),
    AddByIp,
    Motion(Mode),
    MotionOff,
    // Per-light controls take a list: one light's card sends one, a group
    // card sends its members, and they change together.
    Power(Vec<Arc<Light>>, bool),
    Bri(Vec<Arc<Light>>, f32),
    White(Vec<Arc<Light>>, f32, f32),
    Rgb(Vec<Arc<Light>>, [u8; 3]),
    Master(f32),
}

// --------------------------------------------------------------------------
// Assets
// --------------------------------------------------------------------------

/// Read the loopback level once it has settled. The envelope has a slow
/// release by design (so the lights ease down), which means a naive peak
/// straight after a change is really the *previous* sound still decaying -
/// hence the wait before sampling. Returns (mean, peak): steady layers are
/// judged by the mean, sparse ones (birdsong, chimes) by the peak.
#[allow(dead_code)]
fn settled_level(lvl: &std::sync::atomic::AtomicU32, settle_ms: u64, watch_ms: u64) -> (u32, u32) {
    use std::sync::atomic::Ordering;
    std::thread::sleep(Duration::from_millis(settle_ms));
    let (mut sum, mut n, mut peak) = (0u64, 0u64, 0u32);
    let end = Instant::now() + Duration::from_millis(watch_ms);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        let v = lvl.load(Ordering::Relaxed);
        sum += v as u64;
        peak = peak.max(v);
        n += 1;
    }
    ((sum / n.max(1)) as u32, peak)
}

/// Seconds from now until the next occurrence of local clock time `h:m`
/// (today if it's still ahead, otherwise tomorrow).
fn secs_until_clock(h: u32, m: u32) -> i64 {
    use chrono::{Local, NaiveTime, TimeZone};
    let now = Local::now();
    let Some(t) = NaiveTime::from_hms_opt(h.min(23), m.min(59), 0) else {
        return 0;
    };
    let mut target = now.date_naive().and_time(t);
    if target <= now.naive_local() {
        target += chrono::Duration::days(1);
    }
    match Local.from_local_datetime(&target).single() {
        Some(dt) => (dt - now).num_seconds().max(0),
        None => 0, // DST gap; caller falls back
    }
}

/// "in 7:20" / "in 14m" - how long until an instant, for the timer readouts.
fn fmt_until(end: Instant) -> String {
    let s = end.saturating_duration_since(Instant::now()).as_secs();
    if s >= 3600 {
        format!("in {}:{:02}", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("in {}m", s / 60)
    } else {
        format!("in {s}s")
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn resolves_to_the_next_occurrence() {
        let now = chrono::Local::now();

        // A time a couple of minutes ahead is today: ~120s away.
        let soon = now + chrono::Duration::minutes(2);
        let s = secs_until_clock(soon.hour(), soon.minute());
        assert!((30..200).contains(&s), "2 min ahead resolved to {s}s");

        // A time just past rolls to tomorrow: ~24h away, never negative.
        let past = now - chrono::Duration::minutes(2);
        let p = secs_until_clock(past.hour(), past.minute());
        assert!(p > 23 * 3600, "2 min ago resolved to {p}s, expected ~24h");
    }

    #[test]
    fn out_of_range_input_is_clamped_not_panicking() {
        assert!(secs_until_clock(99, 99) >= 0);
    }
}

fn scene_slug(name: &str) -> String {
    let mut out = String::new();
    let mut last_us = true;
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_us = false;
        } else if !last_us {
            out.push('_');
            last_us = true;
        }
    }
    out.trim_end_matches('_').to_string()
}

fn gradient_image(sc: &Scene) -> egui::ColorImage {
    let (w, h) = (TILE_W as usize, TILE_H as usize);
    let stops = tile_stops(sc);
    let angle = (35 + (sc.name.bytes().map(|b| b as u32).sum::<u32>() % 6) * 11) as f32;
    let (ca, sa) = (angle.to_radians().cos(), angle.to_radians().sin());
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32 - 0.5;
            let v = y as f32 / (h - 1) as f32 - 0.5;
            let t = (u * ca + v * sa + 0.5).clamp(0.0, 1.0);
            let ft = t * (stops.len() - 1) as f32;
            let i = (ft as usize).min(stops.len() - 2);
            let f = ft - i as f32;
            let a = stops[i];
            let b = stops[i + 1];
            pixels.push(Color32::from_rgb(
                (a[0] as f32 + (b[0] as f32 - a[0] as f32) * f) as u8,
                (a[1] as f32 + (b[1] as f32 - a[1] as f32) * f) as u8,
                (a[2] as f32 + (b[2] as f32 - a[2] as f32) * f) as u8,
            ));
        }
    }
    egui::ColorImage { size: [w, h], pixels }
}

fn spawn_texture_loader(root: PathBuf, ctx: egui::Context, tx: Sender<Msg>) {
    std::thread::spawn(move || {
        for sc in SCENES {
            let path = root.join("images").join(format!("{}.png", scene_slug(sc.name)));
            let img = match image::open(&path) {
                Ok(im) => {
                    let rgba = im.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
                }
                Err(_) => gradient_image(sc),
            };
            let tex = ctx.load_texture(sc.name, img, egui::TextureOptions::LINEAR);
            if tx.send(Msg::Texture(sc.name, tex)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
}

fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\bahnschrift.ttf") {
        fonts
            .font_data
            .insert("bahnschrift".into(), egui::FontData::from_owned(bytes));
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "bahnschrift".into());
    }
    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".into(), egui::FontData::from_owned(bytes));
        fonts
            .families
            .get_mut(&egui::FontFamily::Monospace)
            .unwrap()
            .insert(0, "consolas".into());
    }
    ctx.set_fonts(fonts);
}

/// Push the active theme into egui's own visuals (window fill, default text),
/// so the parts egui draws for us match the parts we paint ourselves.
fn apply_visuals(ctx: &egui::Context) {
    let mut visuals = if theme::is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.panel_fill = theme::bg();
    visuals.override_text_color = Some(theme::text());
    visuals.widgets.inactive.bg_fill = theme::panel();
    visuals.widgets.hovered.bg_fill = theme::btn_top_hover();
    visuals.widgets.active.bg_fill = theme::accent_dk();
    visuals.selection.bg_fill = theme::accent_dk();
    ctx.set_visuals(visuals);
}

fn load_icon(root: &Path) -> Option<egui::IconData> {
    let img = image::open(root.join("branding").join("vesper_icon_256.png")).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

// --------------------------------------------------------------------------
// App
// --------------------------------------------------------------------------

struct VesperApp {
    ctrl: Arc<Controller>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    lights: Vec<Arc<Light>>,
    textures: HashMap<&'static str, TextureHandle>,
    status: String,
    status_err: bool,
    discovering: bool,
    sound_on: bool,
    master: f32,
    /// Final output gain. The two bus levels below feed into it.
    volume: f32,
    /// Per-scene ambience bus, and the noise bed bus.
    scene_vol: f32,
    noise_vol: f32,
    speed_ui: f32,
    /// Undulate's brightness swing floor, as a percent of scene max.
    swing_ui: f32,
    driver: Driver,
    audio: Ambience,
    music: music::Music,
    noise: noise::Noise,
    noise_open: bool,
    /// Which noise scene is showing, cleared as soon as a dial is touched.
    noise_scene: Option<usize>,
    timer_open: bool,
    /// Sleep: the clock time to fade off at, and the instant that resolves to.
    timer_hour: f32,
    timer_min: f32,
    timer_end: Option<Instant>,
    /// Wake/sunrise: the clock time to wake at, the ramp length, the resolved
    /// instant, and a cancel flag for the ramp thread once it's running.
    wake_hour: f32,
    wake_min: f32,
    wake_rise_min: f32,
    wake_end: Option<Instant>,
    sunrise_stop: Option<Arc<AtomicBool>>,
    custom_scenes: Vec<custom::CustomScene>,
    custom_path: PathBuf,
    custom_name: String,
    schedules: Vec<schedule::Schedule>,
    sched_path: PathBuf,
    sched_open: bool,
    sched_hour: f32,
    sched_min: f32,
    sched_days: [bool; 7],
    sched_scene: String,
    _system: system::System,
    /// Set by the tray's Quit; shared so the tray thread can set it without
    /// waiting for a UI frame.
    really_quit: Arc<AtomicBool>,
    /// The discovered lights, shared with the tray thread so its actions work
    /// while the window is hidden.
    shared_lights: Arc<std::sync::Mutex<Vec<Arc<Light>>>>,
    splash: splash::Splash,
    theme_idx: usize,
    /// Everything remembered between runs; written whenever it changes.
    settings: config::Settings,
    manual_ip: String,
    dialog: Option<Dialog>,
    knob_guide: Option<KnobGuide>,
    /// Frames left to try placing the window on-screen (see `place_window`);
    /// zero once it's done.
    placing_frames: u8,
    layout_logged: bool,
    /// When the UI began assembling itself under the fading splash.
    intro_start: Option<Instant>,
    /// A brief tint in a scene's own colour, as feedback that it was applied.
    scene_flash: Option<(Instant, Color32)>,
    /// Per-light UI mirrors: id -> (brightness knob, white knob).
    knobs: HashMap<String, (f32, f32)>,
    toggles: HashMap<String, bool>,
    pickers: HashMap<String, [u8; 3]>,
    /// A module or card being dragged to a new place.
    drag: Option<Drag>,
    /// A group whose name is being edited: (card key, text so far, whether
    /// the field has been given focus yet).
    renaming: Option<(String, String, bool)>,
    /// The scene most recently clicked, until anything else is done: a scene
    /// with its own effect only starts it if it's still the one wanted.
    applying: Option<usize>,
    /// Wheel/picker-debounced commits: key -> (due, action).
    pending: HashMap<String, (Instant, Act)>,
}

impl VesperApp {
    fn new(cc: &eframe::CreationContext<'_>, root: PathBuf) -> VesperApp {
        load_fonts(&cc.egui_ctx);
        // State lives in the platform's config dir; anything left beside the
        // exe from an older build is moved there once.
        config::migrate_from(&root);
        let saved = config::Settings::load();
        theme::set(saved.theme);
        apply_visuals(&cc.egui_ctx);
        // Float the scrollbar over the content instead of insetting the right
        // edge, so the scrolled area keeps the same left/right margins as the
        // fixed panels above it.
        cc.egui_ctx.style_mut(|s| {
            s.spacing.scroll = egui::style::ScrollStyle::floating();
        });

        let (tx, rx) = channel();
        let ctrl = Arc::new(Controller::new(&config::dir()));
        spawn_texture_loader(root.clone(), cc.egui_ctx.clone(), tx.clone());
        let shared_lights = Arc::new(std::sync::Mutex::new(Vec::new()));
        let really_quit = Arc::new(AtomicBool::new(false));
        let sys = system::init(
            &root,
            tx.clone(),
            cc.egui_ctx.clone(),
            system::Shared {
                ctrl: ctrl.clone(),
                lights: shared_lights.clone(),
                quit: really_quit.clone(),
            },
        );
        let music = music::Music::new();

        single::raise_on_relaunch(&cc.egui_ctx);

        let mut app = VesperApp {
            ctrl,
            tx,
            rx,
            lights: Vec::new(),
            textures: HashMap::new(),
            status: "Ready.".into(),
            status_err: false,
            discovering: false,
            sound_on: saved.sound_on,
            master: 100.0,
            volume: saved.volume,
            scene_vol: saved.scene_vol,
            noise_vol: saved.noise_vol,
            speed_ui: saved.speed,
            swing_ui: saved.swing,
            driver: Driver::new(music.level_handle(), music.tone_handle()),
            audio: Ambience::new(root.join("audio")),
            music,
            noise: noise::Noise::new(root.join("audio")),
            noise_open: false,
            noise_scene: saved.noise_scene,
            timer_open: false,
            timer_hour: saved.timer_hour,
            timer_min: saved.timer_min,
            timer_end: None,
            wake_hour: saved.wake_hour,
            wake_min: saved.wake_min,
            wake_rise_min: saved.wake_rise_min,
            wake_end: None,
            sunrise_stop: None,
            custom_scenes: custom::load(&config::file("custom_scenes.json")),
            custom_path: config::file("custom_scenes.json"),
            custom_name: String::new(),
            schedules: schedule::load(&config::file("schedules.json")),
            sched_path: config::file("schedules.json"),
            sched_open: false,
            sched_hour: 7.0,
            sched_min: 0.0,
            sched_days: [true; 7],
            sched_scene: "Relax".to_string(),
            _system: sys,
            really_quit,
            shared_lights,
            splash: splash::Splash::new(),
            theme_idx: theme::index(),
            settings: saved.clone(),
            manual_ip: String::new(),
            dialog: None,
            knob_guide: (!saved.knob_guide_seen).then(KnobGuide::new),
            placing_frames: 120,
            layout_logged: false,
            intro_start: None,
            scene_flash: None,
            knobs: HashMap::new(),
            toggles: HashMap::new(),
            pickers: HashMap::new(),
            drag: None,
            renaming: None,
            applying: None,
            pending: HashMap::new(),
        };
        // Put the restored audio state back on the engines.
        saved.apply_noise(&mut app.noise);
        app.audio.set_enabled(app.sound_on);
        app.apply_audio_gains();
        if saved.sound_on && saved.startup_sound {
            startup_sound::play(&root.join("audio"), saved.volume);
        }
        app.driver.speed_milli.store(
            (app.speed_ui * 10.0) as u32,
            std::sync::atomic::Ordering::Relaxed,
        );
        app.driver.swing_milli.store(
            (app.swing_ui * 10.0) as u32,
            std::sync::atomic::Ordering::Relaxed,
        );
        app.spawn_discover(&cc.egui_ctx);
        app.spawn_rejoin_watcher(&cc.egui_ctx);
        app
    }

    // -- plumbing ----------------------------------------------------------

    /// Fit the window to the monitor and centre it, never letting it start
    /// above or left of the origin - that placed the title bar and left edge
    /// off-screen, where they can't be grabbed. Runs once, as soon as the
    /// monitor size is known (it isn't on the very first frame).
    ///
    /// Waiting means redrawing continuously, so it's capped: Wayland never
    /// tells a window where it is, and waiting for that forever kept the app
    /// drawing flat out while idle.
    fn place_window(&mut self, ctx: &egui::Context) {
        if self.placing_frames == 0 {
            return;
        }
        self.placing_frames -= 1;
        // The compositor places windows there; only the size is ours to set.
        let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some();
        let (monitor, outer) = ctx.input(|i| {
            (
                i.viewport().monitor_size,
                i.viewport().outer_rect.map(|r| r.size()),
            )
        });
        let outer = if wayland { Some(ctx.screen_rect().size()) } else { outer };
        let (Some(monitor), Some(mut size)) = (monitor, outer) else {
            ctx.request_repaint(); // sizes not published yet; try next frame
            return;
        };
        self.placing_frames = 0;
        // Leave room for a title bar and a panel.
        let tallest = monitor.y - 80.0;
        if size.y > tallest && tallest > 0.0 {
            size.y = tallest;
            let inner = Vec2::new(ctx.screen_rect().width(), tallest);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(inner));
        }
        if !wayland {
            let pos = Pos2::new(
                ((monitor.x - size.x) * 0.5).max(0.0),
                ((monitor.y - size.y) * 0.5).max(0.0),
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
    }

    /// Push the mixer down to the two audio engines: each bus is scaled by the
    /// master, so Volume is a true final output and the bus dials set the
    /// balance between the scene's soundscape and the noise bed.
    fn apply_audio_gains(&mut self) {
        let m = self.volume / 100.0;
        self.audio.set_volume(self.scene_vol * m);
        self.noise.set_master(self.noise_vol * m);
    }

    /// Snapshot the remembered state and write it out. Cheap enough to call
    /// whenever one of these settings changes.
    fn save_settings(&mut self) {
        let s = &mut self.settings;
        s.theme = self.theme_idx;
        s.volume = self.volume;
        s.scene_vol = self.scene_vol;
        s.noise_vol = self.noise_vol;
        s.sound_on = self.sound_on;
        s.speed = self.speed_ui;
        s.swing = self.swing_ui;
        s.timer_hour = self.timer_hour;
        s.timer_min = self.timer_min;
        s.wake_hour = self.wake_hour;
        s.wake_min = self.wake_min;
        s.wake_rise_min = self.wake_rise_min;
        s.noise_scene = self.noise_scene;
        s.capture_noise(&self.noise);
        s.save();
    }

    fn set_status(&mut self, text: impl Into<String>, err: bool) {
        self.status = text.into();
        self.status_err = err;
    }

    /// Whether every light is on / off, so the power buttons can show which
    /// state the room is actually in.
    fn lights_all_on(&self) -> bool {
        !self.lights.is_empty() && self.lights.iter().all(|l| l.power())
    }

    fn lights_all_off(&self) -> bool {
        !self.lights.is_empty() && self.lights.iter().all(|l| !l.power())
    }

    fn sync_from_lights(&mut self) {
        for l in &self.lights {
            self.knobs.insert(
                format!("light:{}", l.id),
                (l.brightness_pct(), l.hsbk()[3].clamp(2500, 9000) as f32),
            );
            self.toggles.insert(format!("light:{}", l.id), l.power());
        }
        // A group's dials show its members' average brightness and the first
        // member's white.
        for g in &self.settings.groups {
            let ms: Vec<&Arc<Light>> =
                self.lights.iter().filter(|l| g.ids.contains(&l.id)).collect();
            if let Some(first) = ms.first() {
                let avg = ms.iter().map(|l| l.brightness_pct()).sum::<f32>() / ms.len() as f32;
                self.knobs.insert(
                    format!("group:{}", g.name),
                    (avg.round(), first.hsbk()[3].clamp(2500, 9000) as f32),
                );
            }
        }
        // Master mirrors the room: after a scene (or any command) it shows the
        // lights' average brightness rather than whatever it was last dragged
        // to. Skipped while a knob is mid-drag so it can't fight the user.
        if !self.lights.is_empty() {
            let avg = self.lights.iter().map(|l| l.brightness_pct()).sum::<f32>()
                / self.lights.len() as f32;
            self.master = avg.round();
        }
    }

    /// Kick off a sunrise ramp: power the lights on dim + warm, then step
    /// brightness up (and cool the white) over `rise_min` on a worker thread.
    /// Returns the cancel flag so a later wake/cancel can stop it.
    fn start_sunrise(&self, ctx: &egui::Context, rise_min: f32) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let lights = self.lights.clone();
        let ctrl = self.ctrl.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let flag = stop.clone();
        std::thread::spawn(move || {
            const STEPS: u32 = 60;
            let dt = (rise_min * 60.0 / STEPS as f32).max(0.05);
            ctrl.each(&lights, |_, l| ctrl.set_power(l, true, 1000));
            for i in 0..=STEPS {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                let t = i as f32 / STEPS as f32;
                let pct = 2.0 + 98.0 * t; // 2% -> 100%
                let kelvin = (2000.0 + 2500.0 * t) as u16; // amber -> soft white
                ctrl.each(&lights, |_, l| {
                    ctrl.set_white(l, pct, kelvin, (dt * 1000.0) as u32)
                });
                let _ = tx.send(Msg::Status(format!("Sunrise … {}%", pct as i32), false));
                let _ = tx.send(Msg::Refresh);
                ctx.request_repaint();
                std::thread::sleep(Duration::from_secs_f32(dt));
            }
            let _ = tx.send(Msg::Status("Sunrise complete — good morning.".into(), false));
            let _ = tx.send(Msg::SunriseDone);
        });
        stop
    }

    fn spawn_discover(&mut self, ctx: &egui::Context) {
        if self.discovering {
            return;
        }
        self.discovering = true;
        self.driver.stop_current();
        self.set_status("Discovering lights on the LAN …", false);
        let ctrl = self.ctrl.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        // Only reconnect on the first pass: once lights are listed, a
        // Discover click is just looking for more.
        let reconnect = self.lights.is_empty();
        std::thread::spawn(move || {
            if reconnect {
                let known = known::load();
                if !known.is_empty() {
                    let lights = ctrl.reconnect(&known);
                    if !lights.is_empty() {
                        let _ = tx.send(Msg::Known(lights));
                        ctx.request_repaint();
                    }
                }
            }
            let lights = ctrl.discover();
            let _ = tx.send(Msg::Discovered(lights));
            ctx.request_repaint();
        });
    }

    /// Keep looking for lights that aren't listed, for the life of the app
    /// (tray included): every 10 s, remembered bulbs are asked directly at
    /// their saved address, and every 2 min a full discovery runs for new
    /// ones or changed addresses. A bulb switched back on at the wall
    /// rejoins by itself, without anyone pressing Discover.
    fn spawn_rejoin_watcher(&self, ctx: &egui::Context) {
        let ctrl = self.ctrl.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let shared = self.shared_lights.clone();
        std::thread::spawn(move || {
            let mut tick = 0u32;
            loop {
                std::thread::sleep(Duration::from_secs(10));
                tick += 1;
                let listed: Vec<String> = shared
                    .lock()
                    .map(|v| v.iter().map(|l| l.id.clone()).collect())
                    .unwrap_or_default();
                let back = rejoin_pass(&ctrl, &listed, tick % 12 == 0);
                if !back.is_empty() {
                    let _ = tx.send(Msg::Rejoined(back));
                    ctx.request_repaint();
                }
            }
        });
    }

    /// Run `work(ctrl)` on a worker thread, then report `done` as status and
    /// refresh the cards.
    fn spawn_cmd(
        &self,
        ctx: &egui::Context,
        done: String,
        work: impl FnOnce(&Controller) + Send + 'static,
    ) {
        let ctrl = self.ctrl.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            work(&ctrl);
            let _ = tx.send(Msg::Status(done, false));
            let _ = tx.send(Msg::Refresh);
            ctx.request_repaint();
        });
    }

    fn act(&mut self, ctx: &egui::Context, act: Act) {
        self.applying = None;
        match act {
            Act::Discover => self.spawn_discover(ctx),
            Act::AllPower(on) => {
                self.driver.stop_current();
                if self.lights.is_empty() {
                    self.set_status("No lights yet — hit Discover.", true);
                    return;
                }
                let lights = self.lights.clone();
                self.set_status(
                    format!("Turning all lights {} …", if on { "on" } else { "off" }),
                    false,
                );
                self.spawn_cmd(
                    ctx,
                    format!("All lights {}.", if on { "on" } else { "off" }),
                    move |c| c.each(&lights, |_, l| c.set_power(l, on, 400)),
                );
            }
            Act::PairHue => {
                self.set_status("Finding Hue bridge — press its round button now …", false);
                let ctrl = self.ctrl.clone();
                let tx = self.tx.clone();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let ok = ctrl.hue.pair(30, &|rem| {
                        let _ = tx.send(Msg::Status(
                            format!("Press the Hue bridge button … {rem}s"),
                            false,
                        ));
                        ctx2.request_repaint();
                    });
                    if ok {
                        let _ = tx.send(Msg::Status(
                            "Hue bridge paired — re-discovering …".into(),
                            false,
                        ));
                        let _ = tx.send(Msg::Rediscover);
                    } else {
                        let _ = tx.send(Msg::Status(
                            "Hue pairing timed out. Press the bridge button and hit \
                             + Hue again."
                                .into(),
                            true,
                        ));
                    }
                    ctx2.request_repaint();
                });
            }
            Act::PairNano => {
                self.set_status(
                    "Hold the Nanoleaf power button 5-7s until the LEDs flash …",
                    false,
                );
                let ctrl = self.ctrl.clone();
                let tx = self.tx.clone();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let n = ctrl.nanoleaf.pair(25, &|rem| {
                        let _ = tx.send(Msg::Status(
                            format!("Waiting for Nanoleaf pairing mode … {rem}s"),
                            false,
                        ));
                        ctx2.request_repaint();
                    });
                    if n > 0 {
                        let _ = tx.send(Msg::Status(
                            format!(
                                "Paired {n} Nanoleaf device{} — re-discovering …",
                                if n == 1 { "" } else { "s" }
                            ),
                            false,
                        ));
                        let _ = tx.send(Msg::Rediscover);
                    } else {
                        let _ = tx.send(Msg::Status(
                            "No Nanoleaf paired. Hold its power button 5-7s (LEDs \
                             flash), then hit + Nanoleaf."
                                .into(),
                            true,
                        ));
                    }
                    ctx2.request_repaint();
                });
            }
            Act::Scene(i) => {
                self.driver.stop_current();
                if self.lights.is_empty() {
                    self.set_status("No lights yet — hit Discover.", true);
                    return;
                }
                self.applying = Some(i);
                let sc = &SCENES[i];
                let stops = tile_stops(sc);
                let mid = stops[stops.len() / 2];
                self.scene_flash =
                    Some((Instant::now(), Color32::from_rgb(mid[0], mid[1], mid[2])));
                self.set_status(format!("Applying scene: {} …", sc.name), false);
                let lights = self.lights.clone();
                let name = sc.name;
                let tx = self.tx.clone();
                let ctrl = self.ctrl.clone();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    apply_scene(&ctrl, &lights, &SCENES[i], true);
                    let _ = tx.send(Msg::PlayAmbience(scene_ambience(name)));
                    let _ = tx.send(Msg::Status(format!("Scene: {name}"), false));
                    let _ = tx.send(Msg::Refresh);
                    if scene_motion(name).is_some() {
                        let _ = tx.send(Msg::SceneMotion(i));
                    }
                    ctx2.request_repaint();
                });
            }
            Act::ApplyCustom(i) => {
                self.driver.stop_current();
                if self.lights.is_empty() {
                    self.set_status("No lights yet — hit Discover.", true);
                    return;
                }
                let Some(sc) = self.custom_scenes.get(i) else { return };
                let name = sc.name.clone();
                let colors = sc.colors.clone();
                let pct = sc.pct;
                let mid = colors[colors.len() / 2];
                self.scene_flash =
                    Some((Instant::now(), Color32::from_rgb(mid[0], mid[1], mid[2])));
                self.set_status(format!("Applying scene: {name} …"), false);
                let lights = self.lights.clone();
                let ctrl = self.ctrl.clone();
                let tx = self.tx.clone();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let cs = custom::CustomScene { name: name.clone(), pct, colors };
                    custom::apply(&ctrl, &lights, &cs, true);
                    let _ = tx.send(Msg::Status(format!("Scene: {name}"), false));
                    let _ = tx.send(Msg::Refresh);
                    ctx2.request_repaint();
                });
            }
            Act::SaveScene => {
                let name = self.custom_name.trim().to_string();
                if name.is_empty() {
                    self.set_status("Name your scene first.", true);
                    return;
                }
                if self.lights.is_empty() {
                    self.set_status("No lights to capture — hit Discover.", true);
                    return;
                }
                let sc = custom::capture(name.clone(), &self.lights);
                // Replace an existing scene of the same name, else append.
                if let Some(slot) = self.custom_scenes.iter_mut().find(|s| s.name == name) {
                    *slot = sc;
                } else {
                    self.custom_scenes.push(sc);
                }
                custom::save(&self.custom_path, &self.custom_scenes);
                self.custom_name.clear();
                self.set_status(format!("Saved scene “{name}”."), false);
            }
            Act::DeleteScene(i) => {
                if i < self.custom_scenes.len() {
                    let name = self.custom_scenes.remove(i).name;
                    custom::save(&self.custom_path, &self.custom_scenes);
                    self.set_status(format!("Deleted scene “{name}”."), false);
                }
            }
            Act::AddSchedule => {
                let exe = match std::env::current_exe() {
                    Ok(e) => e,
                    Err(e) => {
                        self.set_status(format!("Can't locate the app: {e}"), true);
                        return;
                    }
                };
                let hour = self.sched_hour as u32;
                let minute = self.sched_min as u32;
                let slug = scene_slug(&self.sched_scene);
                let id = format!("{hour:02}{minute:02}_{slug}_{}", fastrand::u32(1000..9999));
                let sc = schedule::Schedule {
                    id,
                    scene: self.sched_scene.clone(),
                    hour,
                    minute,
                    days: self.sched_days,
                };
                match schedule::create_task(&exe, &sc) {
                    Ok(()) => {
                        self.set_status(
                            format!("Scheduled {} at {}.", sc.scene, sc.time_str()),
                            false,
                        );
                        self.schedules.push(sc);
                        schedule::save(&self.sched_path, &self.schedules);
                    }
                    Err(e) => self.set_status(format!("Schedule failed: {e}"), true),
                }
            }
            Act::DeleteSchedule(i) => {
                if i < self.schedules.len() {
                    let s = self.schedules.remove(i);
                    let _ = schedule::delete_task(&s.id);
                    schedule::save(&self.sched_path, &self.schedules);
                    self.set_status(format!("Removed schedule for {}.", s.scene), false);
                }
            }
            Act::AddByIp => {
                let ip = self.manual_ip.trim().to_string();
                if ip.is_empty() {
                    self.set_status("Enter the light's IP address first.", true);
                    return;
                }
                if self.lights.iter().any(|l| l.ip == ip) {
                    self.set_status(format!("{ip} is already in the list."), true);
                    return;
                }
                self.set_status(format!("Looking for a light at {ip} …"), false);
                let ctrl = self.ctrl.clone();
                let tx = self.tx.clone();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    match ctrl.add_by_ip(&ip) {
                        Some(l) => {
                            let _ = tx.send(Msg::Status(
                                format!("Added {} at {ip}.", l.vendor.name()),
                                false,
                            ));
                            let _ = tx.send(Msg::AddLight(l));
                        }
                        None => {
                            let _ = tx.send(Msg::Status(
                                format!(
                                    "Nothing answered at {ip}. Check the address, and \
                                     that LAN control is enabled for the device."
                                ),
                                true,
                            ));
                        }
                    }
                    ctx2.request_repaint();
                });
            }
            Act::Motion(mode) => {
                if self.driver.mode == Some(mode) {
                    self.act(ctx, Act::MotionOff);
                    return;
                }
                if self.lights.is_empty() {
                    self.set_status("No lights yet — hit Discover.", true);
                    return;
                }
                if matches!(mode, Mode::Complement | Mode::Augment)
                    && screen::sample_screen().is_none()
                {
                    self.set_status(screen::UNAVAILABLE, true);
                    return;
                }
                if mode == Mode::Music {
                    if !self.music.start() {
                        self.set_status(
                            music::UNAVAILABLE,
                            true,
                        );
                        return;
                    }
                }
                self.driver.start(mode, self.ctrl.clone(), self.lights.clone());
                let label = mode.label();
                match mode {
                    Mode::Complement | Mode::Augment => self.set_status(
                        format!("Screen sync: {label} — matching your screen…"),
                        false,
                    ),
                    Mode::Music => self.set_status(
                        "Music: lights follow your PC's audio.",
                        false,
                    ),
                    _ => self.set_status(format!("Effect: {label}"), false),
                }
            }
            Act::MotionOff => {
                self.driver.stop_current();
                self.sync_from_lights();
                self.set_status("Motion stopped.", false);
                // Re-read true bulb state: streaming leaves the cached state
                // at the last frame sent, not necessarily what stuck.
                let lights = self.lights.clone();
                self.spawn_cmd(ctx, String::new(), move |c| {
                    c.each(&lights, |_, l| c.refresh(l))
                });
            }
            Act::Power(ls, on) => {
                self.driver.stop_current();
                self.spawn_cmd(ctx, String::new(), move |c| {
                    c.each(&ls, |_, l| c.set_power(l, on, 400))
                });
            }
            Act::Bri(ls, v) => {
                self.driver.stop_current();
                self.spawn_cmd(ctx, String::new(), move |c| {
                    c.each(&ls, |_, l| c.set_brightness(l, v, 300))
                });
            }
            Act::White(ls, pct, k) => {
                self.driver.stop_current();
                self.spawn_cmd(ctx, String::new(), move |c| {
                    c.each(&ls, |_, l| c.set_white(l, pct, k as u16, 400))
                });
            }
            Act::Rgb(ls, rgb) => {
                self.driver.stop_current();
                self.spawn_cmd(ctx, String::new(), move |c| {
                    c.each(&ls, |_, l| c.set_rgb(l, rgb[0], rgb[1], rgb[2], 400))
                });
            }
            Act::Master(v) => {
                self.driver.stop_current();
                if self.lights.is_empty() {
                    return;
                }
                let lights = self.lights.clone();
                self.spawn_cmd(
                    ctx,
                    format!("Master brightness {}%.", v as i32),
                    move |c| c.each(&lights, |_, l| c.set_brightness(l, v, 300)),
                );
            }
        }
    }

    /// Merge `found` into the listed lights (`found` wins on a shared id, as
    /// it has the current address) and publish to the tray.
    fn set_lights(&mut self, found: Vec<Arc<Light>>) {
        self.lights = merge(found, std::mem::take(&mut self.lights));
        if let Ok(mut shared) = self.shared_lights.lock() {
            shared.clone_from(&self.lights);
        }
        self.sync_from_lights();
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Status(s, e) => {
                    if !s.is_empty() {
                        self.set_status(s, e);
                    }
                }
                Msg::Known(lights) => {
                    self.set_lights(lights);
                    let n = self.lights.len();
                    self.set_status(
                        format!(
                            "Reconnected to {n} light{} — looking for new ones …",
                            if n == 1 { "" } else { "s" }
                        ),
                        false,
                    );
                }
                Msg::Rejoined(lights) => {
                    let names: Vec<String> = lights.iter().map(|l| l.label()).collect();
                    self.set_lights(lights);
                    known::remember(&self.lights);
                    self.set_status(
                        format!(
                            "{} {} back.",
                            names.join(", "),
                            if names.len() == 1 { "is" } else { "are" }
                        ),
                        false,
                    );
                }
                Msg::Discovered(lights) => {
                    self.discovering = false;
                    // Keep lights already listed that this pass missed - a
                    // dropped broadcast reply shouldn't make a bulb vanish.
                    self.set_lights(lights);
                    known::remember(&self.lights);
                    if self.lights.is_empty() {
                        self.set_status("No lights found.", true);
                    } else {
                        let avg = self
                            .lights
                            .iter()
                            .map(|l| l.brightness_pct())
                            .sum::<f32>()
                            / self.lights.len() as f32;
                        self.master = avg.round();
                        let n = self.lights.len();
                        self.set_status(
                            format!("Found {n} light{}.", if n == 1 { "" } else { "s" }),
                            false,
                        );
                    }
                }
                Msg::Refresh => self.sync_from_lights(),
                Msg::Texture(name, tex) => {
                    self.textures.insert(name, tex);
                }
                Msg::PlayAmbience(key) => self.audio.play(key),
                // The scene has landed, so its colours are there to animate.
                Msg::SceneMotion(i) => {
                    if self.applying == Some(i) {
                        self.applying = None;
                        if let Some(mode) = scene_motion(SCENES[i].name) {
                            self.driver.start(mode, self.ctrl.clone(), self.lights.clone());
                        }
                    }
                }
                Msg::Rediscover => self.spawn_discover(ctx),
                Msg::SunriseDone => self.sunrise_stop = None,
                Msg::AddLight(l) => {
                    if !self.lights.iter().any(|x| x.id == l.id) {
                        self.lights.push(l);
                        sort_lights(&mut self.lights);
                        if let Ok(mut shared) = self.shared_lights.lock() {
                            shared.clone_from(&self.lights);
                        }
                        known::remember(&self.lights);
                        self.manual_ip.clear();
                        self.sync_from_lights();
                    }
                }
            }
        }
    }

    fn flush_pending(&mut self, ctx: &egui::Context) {
        let due: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, (t, _))| t.elapsed() > Duration::from_millis(280))
            .map(|(k, _)| k.clone())
            .collect();
        for key in due {
            if let Some((_, act)) = self.pending.remove(&key) {
                self.act(ctx, act);
            }
        }
    }

    // -- UI ----------------------------------------------------------------

    fn pill(&self, ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
        let font = FontId::proportional(10.0);
        let text_w = ui
            .fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), theme::text()).size().x);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(text_w + 20.0, 22.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let (top, bottom, fg, gloss, glow) = if active {
                (theme::accent_hi(), theme::accent_dk(), Color32::WHITE, 78,
                 Some(theme::accent().gamma_multiply(0.6)))
            } else if resp.hovered() {
                (theme::btn_top_hover(), theme::btn_bot_hover(), theme::text(), 46, None)
            } else {
                (theme::btn_top(), theme::btn_bot(), theme::text(), 30, None)
            };
            skin::button(ui.painter(), rect, top, bottom, theme::edge(), gloss, glow);
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
        }
        resp
    }

    /// Opacity for the `idx`-th section of the intro cascade: the panels fade
    /// in one after another as the splash hands over, so the app assembles
    /// itself instead of appearing all at once.
    fn intro_alpha(&self, idx: usize) -> f32 {
        let Some(start) = self.intro_start else {
            return 0.0;
        };
        let ms = start.elapsed().as_secs_f32() * 1000.0 - idx as f32 * 85.0;
        let a = (ms / 400.0).clamp(0.0, 1.0);
        1.0 - (1.0 - a) * (1.0 - a) // ease out
    }

    /// The add-a-brand dialog: what to do on the hardware, then the button
    /// that starts waiting for it. Dismissed by its own Cancel or by clicking
    /// away from it.
    fn dialog_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let Some(kind) = self.dialog else { return };
        let screen = ctx.screen_rect();

        // Scrim: dims the app and swallows the click that dismisses.
        egui::Area::new(egui::Id::new("dlg_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let r = ui.allocate_response(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(150));
                if r.clicked() {
                    self.dialog = None;
                }
            });

        let (title, body, action) = match kind {
            Dialog::Hue => (
                "Add Philips Hue",
                "Hue bulbs are paired through the Bridge, not found on the network.\n\n\
                 1.  Press the round link button on top of your Hue Bridge.\n\
                 2.  Choose Start pairing below within 30 seconds.\n\n\
                 Once paired, Vesper remembers the Bridge - you only do this once.",
                Some("Start pairing"),
            ),
            Dialog::Nanoleaf => (
                "Add Nanoleaf",
                "Nanoleaf panels pair from the controller itself.\n\n\
                 1.  Hold the panel's power button for 5-7 seconds, until the\n     LEDs flash in sequence.\n\
                 2.  Choose Start pairing below within 25 seconds.\n\n\
                 Once paired, Vesper remembers the panels - you only do this once.",
                Some("Start pairing"),
            ),
            Dialog::ByIp => (
                "Add a light by address",
                "LIFX, WiZ, Yeelight and Govee are normally found automatically by\n\
                 Discover. Use this when one doesn't appear - on a guest network,\n\
                 another subnet, or with AP isolation on.\n\n\
                 Govee and Yeelight also need LAN control switched on in their own\n\
                 app first. Enter the light's IP address:",
                Some("Add light"),
            ),
        };

        egui::Area::new(egui::Id::new("dlg"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let bg = ui.painter().add(egui::Shape::Noop);
                let frame = egui::Frame::none()
                    .inner_margin(egui::Margin::same(18.0))
                    .show(ui, |ui| {
                        ui.set_width(400.0);
                        ui.label(
                            RichText::new(title).size(15.0).strong().color(theme::text()),
                        );
                        ui.add_space(8.0);
                        ui.label(RichText::new(body).size(11.0).color(theme::muted()));
                        if kind == Dialog::ByIp {
                            ui.add_space(8.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.manual_ip)
                                    .hint_text("192.168.1.42")
                                    .desired_width(180.0),
                            );
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if let Some(label) = action {
                                if self.pill(ui, label, true).clicked() {
                                    match kind {
                                        Dialog::Hue => acts.push(Act::PairHue),
                                        Dialog::Nanoleaf => acts.push(Act::PairNano),
                                        Dialog::ByIp => acts.push(Act::AddByIp),
                                    }
                                    self.dialog = None;
                                }
                            }
                            if self.pill(ui, "Cancel", false).clicked() {
                                self.dialog = None;
                            }
                        });
                    });
                ui.painter().set(
                    bg,
                    skin::panel(
                        frame.response.rect,
                        theme::panelhi_top(),
                        theme::panelhi_bot(),
                        theme::edge(),
                    ),
                );
            });
    }

    /// The dials guide (see `KnobGuide`). Closing it any way - Got it, or
    /// clicking away - counts as seen, so it never comes back uninvited.
    fn knob_guide_ui(&mut self, ctx: &egui::Context) {
        let Some(mut g) = self.knob_guide.take() else { return };
        let screen = ctx.screen_rect();
        let mut close = false;

        egui::Area::new(egui::Id::new("guide_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let r = ui.allocate_response(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(150));
                if r.clicked() {
                    close = true;
                }
            });

        egui::Area::new(egui::Id::new("guide"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let bg = ui.painter().add(egui::Shape::Noop);
                let frame = egui::Frame::none()
                    .inner_margin(egui::Margin::same(18.0))
                    .show(ui, |ui| {
                        ui.set_width(400.0);
                        ui.label(
                            RichText::new("How the dials work")
                                .size(15.0)
                                .strong()
                                .color(theme::text()),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Vesper's dials don't need twisting. Press on one and slide \
                                 the mouse (or your finger, on a touchscreen) in a straight \
                                 line - like a slider you can't see. Try it on this one:",
                            )
                            .size(11.0)
                            .color(theme::muted()),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            let res = knob::knob_hinted(
                                ui, &mut g.value, 0.0, 100.0, 80.0, theme::accent(), 50.0,
                                |v| format!("{}%", v as i32), false,
                            );
                            g.dragged |= res.dragged;
                            g.wheeled |= res.wheeled;
                            g.reset |= res.reset;
                            ui.add_space(18.0);
                            ui.vertical(|ui| {
                                ui.add_space(4.0);
                                let step = |ui: &mut egui::Ui, done: bool, head: &str, how: &str| {
                                    ui.horizontal(|ui| {
                                        let (mark, col) = if done {
                                            ("✔", theme::green())
                                        } else {
                                            ("○", theme::caption())
                                        };
                                        ui.label(RichText::new(mark).size(13.0).color(col));
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(head)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(theme::text()),
                                            );
                                            ui.label(
                                                RichText::new(how).size(10.0).color(theme::muted()),
                                            );
                                        });
                                    });
                                    ui.add_space(6.0);
                                };
                                step(
                                    ui,
                                    g.dragged,
                                    "Press and slide",
                                    "Up or right turns it up; down or left turns it down.",
                                );
                                step(
                                    ui,
                                    g.wheeled,
                                    "Scroll for fine control",
                                    "Point at a dial and roll the mouse wheel.",
                                );
                                step(
                                    ui,
                                    g.reset,
                                    "Double-click to reset",
                                    "Puts the dial back to its usual setting.",
                                );
                            });
                        });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "The number in the middle is the current setting. \
                                 Changes reach the lights when you let go.",
                            )
                            .size(10.0)
                            .color(theme::caption()),
                        );
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            let all = g.dragged && g.wheeled && g.reset;
                            if self.pill(ui, "Got it", all).clicked() {
                                close = true;
                            }
                            if !all {
                                ui.add_space(6.0);
                                Self::caption(ui, "You can reopen this from ? in the toolbar.");
                            }
                        });
                    });
                ui.painter().set(
                    bg,
                    skin::panel(
                        frame.response.rect,
                        theme::panelhi_top(),
                        theme::panelhi_bot(),
                        theme::edge(),
                    ),
                );
            });

        if close {
            if !self.settings.knob_guide_seen {
                self.settings.knob_guide_seen = true;
                self.save_settings();
            }
        } else {
            self.knob_guide = Some(g);
        }
    }

    fn caption(ui: &mut egui::Ui, text: &str) {
        ui.label(RichText::new(text).size(10.0).color(theme::caption()));
    }

    /// A small group label with a hairline running out to the right: enough to
    /// separate a cluster of controls without the weight of another panel.
    fn group_header(ui: &mut egui::Ui, label: &str) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(label)
                    .size(10.0)
                    .strong()
                    .color(theme::caption()),
            );
            let r = ui.available_rect_before_wrap();
            if r.width() > 10.0 {
                ui.painter().line_segment(
                    [
                        Pos2::new(r.left() + 4.0, r.center().y),
                        Pos2::new(r.right(), r.center().y),
                    ],
                    Stroke::new(1.0, theme::edge().gamma_multiply(0.55)),
                );
            }
        });
        ui.add_space(4.0);
    }

    /// The header bar of a collapsible section: a disclosure triangle, a
    /// title, and a rule. Reads as part of the panel rather than a stray
    /// button, which is what the old pill looked like.
    fn section_bar(ui: &mut egui::Ui, label: &str, open: bool, active: bool) -> bool {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if open || resp.hovered() {
                p.rect_filled(
                    rect,
                    Rounding::same(4.0),
                    theme::panel().gamma_multiply(if open { 0.85 } else { 0.5 }),
                );
            }
            let col = if active { theme::accent() } else { theme::caption() };
            // disclosure triangle, drawn rather than typed so it can't depend
            // on the font having the glyph
            let c = Pos2::new(rect.min.x + 12.0, rect.center().y);
            let tri = if open {
                vec![
                    Pos2::new(c.x - 4.5, c.y - 2.5),
                    Pos2::new(c.x + 4.5, c.y - 2.5),
                    Pos2::new(c.x, c.y + 3.5),
                ]
            } else {
                vec![
                    Pos2::new(c.x - 2.5, c.y - 4.5),
                    Pos2::new(c.x - 2.5, c.y + 4.5),
                    Pos2::new(c.x + 3.5, c.y),
                ]
            };
            p.add(egui::Shape::convex_polygon(tri, col, Stroke::NONE));
            let text_end = p.text(
                Pos2::new(rect.min.x + 24.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.5),
                col,
            );
            let x0 = text_end.right() + 8.0;
            if x0 < rect.right() - 6.0 {
                p.line_segment(
                    [
                        Pos2::new(x0, rect.center().y),
                        Pos2::new(rect.right() - 6.0, rect.center().y),
                    ],
                    Stroke::new(1.0, theme::edge().gamma_multiply(0.45)),
                );
            }
        }
        resp.clicked()
    }

    fn scene_tile(&self, ui: &mut egui::Ui, sc: &Scene, size: Vec2) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            match self.textures.get(sc.name) {
                Some(tex) => {
                    painter.image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => {
                    painter.rect_filled(rect, Rounding::ZERO, theme::panel());
                }
            }
            // name with shadow
            let pos = Pos2::new(rect.min.x + 12.0, rect.max.y - 6.0);
            painter.text(
                pos + Vec2::new(1.0, 1.0),
                Align2::LEFT_BOTTOM,
                sc.name,
                FontId::proportional(12.0),
                Color32::from_rgb(10, 10, 10),
            );
            painter.text(
                pos,
                Align2::LEFT_BOTTOM,
                sc.name,
                FontId::proportional(12.0),
                Color32::WHITE,
            );
            // hover border
            let hover = ui.ctx().animate_value_with_time(
                resp.id.with("hover"),
                if resp.hovered() { 1.0 } else { 0.0 },
                0.15,
            );
            if hover > 0.01 {
                let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * hover) as u8;
                let c = Color32::from_rgb(
                    mix(theme::stroke().r(), 255),
                    mix(theme::stroke().g(), 255),
                    mix(theme::stroke().b(), 255),
                );
                painter.rect_stroke(rect.shrink(1.0), Rounding::ZERO, Stroke::new(2.0, c));
            }
        }
        resp
    }

    /// A tile for a user-saved scene: its palette painted as a gradient, the
    /// name, and a corner ✕ to delete it. Left-click applies; the returned
    /// bool is true when the ✕ was clicked.
    fn custom_tile(&self, ui: &mut egui::Ui, sc: &custom::CustomScene, size: Vec2) -> (egui::Response, bool) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let mut delete = false;
        if ui.is_rect_visible(rect) {
            let cols: Vec<Color32> = sc
                .colors
                .iter()
                .map(|c| Color32::from_rgb(c[0], c[1], c[2]))
                .collect();
            let painter = ui.painter();
            painter.add(skin::hgrad_multi(rect, &cols));
            // darken the lower strip so the name reads
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - 22.0), rect.max),
                Rounding::ZERO,
                Color32::from_black_alpha(120),
            );
            let pos = Pos2::new(rect.min.x + 10.0, rect.max.y - 6.0);
            painter.text(
                pos,
                Align2::LEFT_BOTTOM,
                &sc.name,
                FontId::proportional(12.0),
                Color32::WHITE,
            );
            // delete ✕ hot-corner (top-right)
            let x_rect = Rect::from_min_size(
                Pos2::new(rect.max.x - 18.0, rect.min.y + 2.0),
                Vec2::splat(16.0),
            );
            let x_hover = ui.rect_contains_pointer(x_rect);
            painter.text(
                x_rect.center(),
                Align2::CENTER_CENTER,
                "✕",
                FontId::proportional(12.0),
                if x_hover { theme::err() } else { Color32::from_white_alpha(150) },
            );
            if resp.clicked() && x_hover {
                delete = true;
            }
            painter.rect_stroke(
                rect,
                Rounding::ZERO,
                Stroke::new(1.0, if resp.hovered() { theme::edge() } else { theme::stroke() }),
            );
        }
        (resp, delete)
    }

    // -- module bodies -------------------------------------------------------

    fn mod_master(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
                        ui.set_width(ui.available_width());
                        // Light on the left, sound on the right, split down the
                        // middle - they're unrelated controls and were sharing
                        // a row with nothing but a gap between them.
                        let top = ui.scope(|ui| {
                        ui.columns(2, |cols| {
                            let ui = &mut cols[0];
                            Self::group_header(ui, "LIGHT");
                            ui.horizontal(|ui| {
                                let mut m = self.master;
                                let res = knob(
                                    ui, &mut m, 0.0, 100.0, 68.0, theme::accent(), 100.0,
                                    |v| format!("{}%", v as i32),
                                );
                                self.master = m;
                                if let Some(v) = res.committed {
                                    acts.push(Act::Master(v));
                                } else if res.wheeled {
                                    self.pending.insert(
                                        "master".into(),
                                        (Instant::now(), Act::Master(m)),
                                    );
                                }
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("MASTER").size(13.0).strong()
                                            .color(theme::text()),
                                    );
                                    Self::caption(ui, "ALL LIGHTS");
                                    ui.add_space(8.0);
                                    // Power lives with the light controls, not
                                    // in the toolbar - it fills this column and
                                    // takes two buttons out of a row that was
                                    // already overflowing.
                                    ui.horizontal(|ui| {
                                        if self.pill(ui, "All On", self.lights_all_on()).clicked()
                                        {
                                            acts.push(Act::AllPower(true));
                                        }
                                        if self.pill(ui, "All Off", self.lights_all_off()).clicked()
                                        {
                                            acts.push(Act::AllPower(false));
                                        }
                                    });
                                });
                            });

                            let ui = &mut cols[1];
                            Self::group_header(ui, "SOUND");
                            // Signal chain reads left to right: the two buses
                            // stack, a brace joins them, and it runs into the
                            // output. Stacking them under each other instead of
                            // over/under the master keeps this half short - it
                            // was the tallest thing in the panel and left the
                            // light side mostly empty.
                            let mut changed = false;
                            let (mut scene_r, mut noise_r, mut out_r) =
                                (Rect::NOTHING, Rect::NOTHING, Rect::NOTHING);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let mut v = self.scene_vol;
                                        let r = knob(
                                            ui, &mut v, 0.0, 100.0, 40.0,
                                            theme::accent(), 100.0,
                                            |x| format!("{}", x as i32),
                                        );
                                        if v != self.scene_vol || r.committed.is_some() {
                                            self.scene_vol = v;
                                            changed = true;
                                        }
                                        scene_r = r.rect;
                                        Self::caption(ui, "SCENE");
                                    });
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let mut v = self.noise_vol;
                                        let r = knob(
                                            ui, &mut v, 0.0, 100.0, 40.0,
                                            theme::accent(), 100.0,
                                            |x| format!("{}", x as i32),
                                        );
                                        if v != self.noise_vol || r.committed.is_some() {
                                            self.noise_vol = v;
                                            changed = true;
                                        }
                                        noise_r = r.rect;
                                        Self::caption(ui, "NOISE");
                                    });
                                });
                                ui.add_space(22.0); // room for the brace
                                ui.vertical(|ui| {
                                    // Centre the output on the two buses, so
                                    // the brace meets it at its middle.
                                    ui.add_space(16.0);
                                    let mut v = self.volume;
                                    let r = knob(
                                        ui, &mut v, 0.0, 100.0, 56.0,
                                        theme::green(), 60.0,
                                        |x| format!("{}", x as i32),
                                    );
                                    if v != self.volume || r.committed.is_some() {
                                        self.volume = v;
                                        changed = true;
                                    }
                                    out_r = r.rect;
                                    Self::caption(ui, "VOLUME");
                                });
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.add_space(12.0);
                                    // A switch, not a button: it shows what the
                                    // sound is *doing*, rather than naming the
                                    // action you'd take next.
                                    let mut on = self.sound_on;
                                    if toggle(ui, egui::Id::new("sound_sw"), &mut on) {
                                        self.sound_on = on;
                                        self.audio.set_enabled(on);
                                        self.save_settings();
                                    }
                                    Self::caption(ui, "SCENE AUDIO");
                                });
                            });
                            if changed {
                                self.apply_audio_gains();
                                self.save_settings();
                            }
                            // the brace: both buses joined, feeding the output
                            if out_r != Rect::NOTHING {
                                let st =
                                    Stroke::new(1.5, theme::caption().gamma_multiply(0.55));
                                // Just the bar and the run into the output: the
                                // captions sit to the right of each knob, so
                                // stubs from the knobs would strike through
                                // the text.
                                let bx = out_r.left() - 13.0;
                                let p = ui.painter();
                                p.line_segment(
                                    [
                                        Pos2::new(bx, scene_r.center().y),
                                        Pos2::new(bx, noise_r.center().y),
                                    ],
                                    st,
                                );
                                p.line_segment(
                                    [
                                        Pos2::new(bx, out_r.center().y),
                                        Pos2::new(out_r.left() - 1.0, out_r.center().y),
                                    ],
                                    st,
                                );
                            }
                        });
                        });
                        // hairline between the light and sound halves
                        let tr = top.response.rect;
                        ui.painter().line_segment(
                            [
                                Pos2::new(tr.center().x, tr.top() + 2.0),
                                Pos2::new(tr.center().x, tr.bottom() - 2.0),
                            ],
                            Stroke::new(1.0, theme::edge().gamma_multiply(0.5)),
                        );

                        // ---- noise generator (collapsible) ------------------
                        // Layered noise colours, mixable, tucked into the same
                        // bar as the master dials. Header toggles the section.
                        ui.add_space(10.0);
                        if Self::section_bar(ui, "NOISE", self.noise_open, self.noise.active())
                        {
                            self.noise_open = !self.noise_open;
                        }
                        if self.noise_open {
                            ui.add_space(6.0);
                            Self::group_header(ui, "PLACES");
                            // Places, as mixes of the layers below - the noise
                            // panel's answer to the light scenes.
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                for (i, ns) in noise::SCENES.iter().enumerate() {
                                    if self
                                        .pill(ui, ns.name, self.noise_scene == Some(i))
                                        .clicked()
                                    {
                                        self.noise.apply_scene(ns);
                                        self.noise_scene = Some(i);
                                        self.save_settings();
                                    }
                                }
                                if self.pill(ui, "Clear", false).clicked() {
                                    self.noise.clear();
                                    self.noise_scene = None;
                                    self.save_settings();
                                }
                            });
                            ui.add_space(10.0);
                            Self::group_header(ui, "LAYERS");
                            // Grid the noise dials so every one stays visible,
                            // stacking into fewer columns as the width shrinks.
                            let avail = ui.available_width();
                            // Column width allows for the widest caption
                            // ("Waterfall") at the caption size, not just the
                            // dial.
                            let cols = (((avail + 10.0) / 76.0).floor() as usize)
                                .clamp(1, noise::KINDS.len());
                            for row in noise::KINDS.chunks(cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    for &k in row {
                                        ui.vertical(|ui| {
                                            let mut v = self.noise.level_pct(k);
                                            let before = v;
                                            let res = knob(
                                                ui, &mut v, 0.0, 100.0, 46.0, theme::green(),
                                                0.0, |x| format!("{}", x as i32),
                                            );
                                            if v != before
                                                || res.committed.is_some()
                                                || res.wheeled
                                            {
                                                self.noise.set_level(k, v);
                                                // It's their mix now, not the
                                                // scene's.
                                                self.noise_scene = None;
                                                self.save_settings();
                                            }
                                            Self::caption(ui, k.label());
                                        });
                                    }
                                });
                                ui.add_space(8.0);
                            }
                        }

                        // ---- sleep timer (collapsible) ----------------------
                        ui.add_space(10.0);
                        if Self::section_bar(
                            ui,
                            "TIMERS",
                            self.timer_open,
                            self.timer_end.is_some() || self.wake_end.is_some(),
                        ) {
                            self.timer_open = !self.timer_open;
                        }
                        if self.timer_open {
                            ui.add_space(6.0);
                            // Sleep and wake side by side: they're a pair, and
                            // stacking them made the panel a long ribbon.
                            let timers = ui.scope(|ui| {
                            ui.columns(2, |tcols| {
                            let ui = &mut tcols[0];
                            Self::group_header(ui, "SLEEP · OFF AT");
                            ui.horizontal(|ui| {
                                if let Some(end) = self.timer_end {
                                    ui.label(
                                        RichText::new(format!(
                                            "{:02}:{:02}  {}",
                                            self.timer_hour as i32,
                                            self.timer_min as i32,
                                            fmt_until(end)
                                        ))
                                        .size(14.0)
                                        .monospace()
                                        .color(theme::text()),
                                    );
                                    ui.add_space(12.0);
                                    if self.pill(ui, "Cancel", false).clicked() {
                                        self.timer_end = None;
                                        self.set_status("Sleep timer cancelled.", false);
                                    }
                                } else {
                                    nixie::time(
                                        ui,
                                        "sleep",
                                        &mut self.timer_hour,
                                        &mut self.timer_min,
                                    );
                                    ui.add_space(12.0);
                                    if self.pill(ui, "Set sleep", false).clicked() {
                                        let secs = secs_until_clock(
                                            self.timer_hour as u32,
                                            self.timer_min as u32,
                                        );
                                        self.timer_end =
                                            Some(Instant::now() + Duration::from_secs(secs as u64));
                                        self.set_status(
                                            format!(
                                                "Sleep at {:02}:{:02} — fades everything off then.",
                                                self.timer_hour as i32, self.timer_min as i32
                                            ),
                                            false,
                                        );
                                    }
                                }
                            });

                            // wake / sunrise alarm
                            let ui = &mut tcols[1];
                            Self::group_header(ui, "WAKE · SUNRISE AT");
                            ui.horizontal(|ui| {
                                if self.sunrise_stop.is_some() {
                                    ui.label(
                                        RichText::new("Sunrise running")
                                            .size(13.0)
                                            .color(theme::warm()),
                                    );
                                    ui.add_space(12.0);
                                    if self.pill(ui, "Stop", false).clicked() {
                                        if let Some(s) = self.sunrise_stop.take() {
                                            s.store(true, Ordering::Relaxed);
                                        }
                                        self.set_status("Sunrise stopped.", false);
                                    }
                                } else if let Some(end) = self.wake_end {
                                    ui.label(
                                        RichText::new(format!(
                                            "{:02}:{:02}  {}",
                                            self.wake_hour as i32,
                                            self.wake_min as i32,
                                            fmt_until(end)
                                        ))
                                        .size(14.0)
                                        .monospace()
                                        .color(theme::text()),
                                    );
                                    ui.add_space(12.0);
                                    if self.pill(ui, "Cancel", false).clicked() {
                                        self.wake_end = None;
                                        self.set_status("Wake alarm cancelled.", false);
                                    }
                                } else {
                                    nixie::time(
                                        ui,
                                        "wake",
                                        &mut self.wake_hour,
                                        &mut self.wake_min,
                                    );
                                    ui.add_space(10.0);
                                    ui.vertical(|ui| {
                                        let mut m = self.wake_rise_min;
                                        let res = knob(
                                            ui, &mut m, 1.0, 30.0, 46.0, theme::warm(),
                                            10.0, |v| format!("{}m", v as i32),
                                        );
                                        if m != self.wake_rise_min
                                            || res.committed.is_some()
                                            || res.wheeled
                                        {
                                            self.wake_rise_min = m;
                                        }
                                        Self::caption(ui, "RISE");
                                    });
                                    ui.add_space(12.0);
                                    if self.pill(ui, "Set wake", false).clicked() {
                                        // The ramp should *finish* at the set
                                        // time, so start it a rise-length early
                                        // - you wake to full light, not to the
                                        // first ember.
                                        let secs = secs_until_clock(
                                            self.wake_hour as u32,
                                            self.wake_min as u32,
                                        );
                                        let lead = (self.wake_rise_min * 60.0) as i64;
                                        let start = (secs - lead).max(0) as u64;
                                        self.wake_end =
                                            Some(Instant::now() + Duration::from_secs(start));
                                        self.set_status(
                                            format!(
                                                "Wake at {:02}:{:02} — {} min sunrise starts before.",
                                                self.wake_hour as i32,
                                                self.wake_min as i32,
                                                self.wake_rise_min as i32
                                            ),
                                            false,
                                        );
                                    }
                                }
                            });
                            });
                            });
                            // hairline between the two timers
                            let r = timers.response.rect;
                            ui.painter().line_segment(
                                [
                                    Pos2::new(r.center().x, r.top() + 2.0),
                                    Pos2::new(r.center().x, r.bottom() - 2.0),
                                ],
                                Stroke::new(1.0, theme::edge().gamma_multiply(0.5)),
                            );
                        }
    }

    fn mod_effects(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let mut sp = self.speed_ui;
                        let res = knob(
                            ui, &mut sp, 25.0, 300.0, 56.0, theme::accent(), 100.0,
                            |v| format!("{:.1}x", v / 100.0),
                        );
                        if sp != self.speed_ui || res.committed.is_some() {
                            self.speed_ui = sp;
                            self.driver
                                .speed_milli
                                .store((sp * 10.0) as u32, std::sync::atomic::Ordering::Relaxed);
                        }
                        Self::caption(ui, "SPEED");
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        let mut sw = self.swing_ui;
                        let res = knob(
                            ui, &mut sw, 0.0, 100.0, 56.0, theme::accent(), 65.0,
                            |v| format!("{:.0}%", v),
                        );
                        if sw != self.swing_ui || res.committed.is_some() {
                            self.swing_ui = sw;
                            self.driver
                                .swing_milli
                                .store((sw * 10.0) as u32, std::sync::atomic::Ordering::Relaxed);
                        }
                        Self::caption(ui, "SWING");
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        // Effects laid out as a small tree: Breathe and Flow on
                        // the top row, and Undulate branched beneath them (it is
                        // the two combined), with connector lines drawn between.
                        let mut breathe_rect = Rect::NOTHING;
                        let mut flow_rect = Rect::NOTHING;
                        ui.horizontal(|ui| {
                            Self::caption(ui, "EFFECTS");
                            let r = self.pill(ui, "Breathe",
                                self.driver.mode == Some(Mode::Breathe));
                            if r.clicked() { acts.push(Act::Motion(Mode::Breathe)); }
                            breathe_rect = r.rect;
                            let r = self.pill(ui, "Flow",
                                self.driver.mode == Some(Mode::Flow));
                            if r.clicked() { acts.push(Act::Motion(Mode::Flow)); }
                            flow_rect = r.rect;
                            let r = self.pill(ui, "Flicker",
                                self.driver.mode == Some(Mode::Flicker));
                            if r.clicked() { acts.push(Act::Motion(Mode::Flicker)); }
                            let r = self.pill(ui, "Strobe",
                                self.driver.mode == Some(Mode::Strobe));
                            if r.clicked() { acts.push(Act::Motion(Mode::Strobe)); }
                            let r = self.pill(ui, "Chase",
                                self.driver.mode == Some(Mode::Chase));
                            if r.clicked() { acts.push(Act::Motion(Mode::Chase)); }
                            let r = self.pill(ui, "Twinkle",
                                self.driver.mode == Some(Mode::Twinkle));
                            if r.clicked() { acts.push(Act::Motion(Mode::Twinkle)); }
                            let r = self.pill(ui, "Haunt",
                                self.driver.mode == Some(Mode::Haunt));
                            if r.clicked() { acts.push(Act::Motion(Mode::Haunt)); }
                        });
                        ui.add_space(12.0); // room for the connectors
                        let mid_x = (breathe_rect.center().x + flow_rect.center().x) * 0.5;
                        let mut undulate_rect = Rect::NOTHING;
                        ui.horizontal(|ui| {
                            let x0 = ui.cursor().left();
                            ui.add_space((mid_x - x0 - 36.0).max(0.0));
                            let r = self.pill(ui, "Undulate",
                                self.driver.mode == Some(Mode::Undulate));
                            if r.clicked() { acts.push(Act::Motion(Mode::Undulate)); }
                            undulate_rect = r.rect;
                        });
                        // Draw the tree: stubs down from Breathe & Flow to a bus,
                        // then a drop into Undulate. Lights up when active.
                        if undulate_rect != Rect::NOTHING {
                            let active = self.driver.mode == Some(Mode::Undulate);
                            let stroke = Stroke::new(
                                1.5,
                                if active { theme::accent() } else { theme::edge() },
                            );
                            let by = breathe_rect.bottom();
                            let bus_y = by + 6.0;
                            let bx = breathe_rect.center().x;
                            let fx = flow_rect.center().x;
                            let p = ui.painter();
                            p.line_segment([Pos2::new(bx, by), Pos2::new(bx, bus_y)], stroke);
                            p.line_segment([Pos2::new(fx, by), Pos2::new(fx, bus_y)], stroke);
                            p.line_segment([Pos2::new(bx, bus_y), Pos2::new(fx, bus_y)], stroke);
                            p.line_segment(
                                [Pos2::new(mid_x, bus_y),
                                 Pos2::new(undulate_rect.center().x, undulate_rect.top())],
                                stroke,
                            );
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            Self::caption(ui, "SYNC");
                            for mode in [Mode::Complement, Mode::Augment, Mode::Music] {
                                if self
                                    .pill(ui, mode.label(), self.driver.mode == Some(mode))
                                    .clicked()
                                {
                                    acts.push(Act::Motion(mode));
                                }
                            }
                            if self.pill(ui, "Off", false).clicked() {
                                acts.push(Act::MotionOff);
                            }
                        });
                    });
                });

    }

    fn mod_my_scenes(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        const GAP: f32 = GUTTER;
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.custom_name)
                                    .hint_text("name this look")
                                    .desired_width(160.0),
                            );
                            if self.pill(ui, "Save current", false).clicked() {
                                acts.push(Act::SaveScene);
                            }
                        });
                        if !self.custom_scenes.is_empty() {
                            ui.add_space(6.0);
                            let avail = ui.available_width();
                            let c_cols =
                                (((avail + GAP) / (TILE_W + GAP)).floor() as usize).max(1);
                            let cw = (avail - GAP * (c_cols as f32 - 1.0)) / c_cols as f32;
                            let csz = Vec2::new(cw, cw * (TILE_H / TILE_W));
                            let n = self.custom_scenes.len();
                            for row_start in (0..n).step_by(c_cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = GAP;
                                    for i in row_start..(row_start + c_cols).min(n) {
                                        let (resp, del) =
                                            self.custom_tile(ui, &self.custom_scenes[i], csz);
                                        if del {
                                            acts.push(Act::DeleteScene(i));
                                        } else if resp.clicked() {
                                            acts.push(Act::ApplyCustom(i));
                                        }
                                    }
                                });
                                ui.add_space(GAP);
                            }
                        }

    }

    fn mod_scenes(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        const GAP: f32 = GUTTER;
                        let avail = ui.available_width();
                        let s_cols = (((avail + GAP) / (TILE_W + GAP)).floor() as usize).max(1);
                        let tile_w = (avail - GAP * (s_cols as f32 - 1.0)) / s_cols as f32;
                        let tile_sz = Vec2::new(tile_w, tile_w * (TILE_H / TILE_W));
                        for row in SCENES.chunks(s_cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                for sc in row {
                                    let idx = SCENES.iter().position(|s| s.name == sc.name).unwrap();
                                    if self.scene_tile(ui, sc, tile_sz).clicked() {
                                        acts.push(Act::Scene(idx));
                                    }
                                }
                            });
                            ui.add_space(GAP);
                        }

    }

    fn mod_groups(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            if self.pill(ui, "+ New group", false).clicked() {
                self.new_group(None);
            }
            ui.label(
                RichText::new(if self.settings.groups.is_empty() {
                    "Set several lights at once. Tip: right-click a light's name to add it to a group."
                } else {
                    "Right-click a group's name to rename or delete it."
                })
                .size(10.0)
                .color(theme::caption()),
            );
        });
        if !self.settings.groups.is_empty() {
            ui.add_space(GUTTER);
            let cards = self.group_cards();
            self.card_grid(ui, DragList::Groups, cards, acts);
        }
    }

    fn mod_lights(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        if self.lights.is_empty() && !self.discovering {
            ui.label(
                RichText::new(
                    "No lights found. Make sure they're powered and on \
                     the same network/subnet as this PC.",
                )
                .size(10.0)
                .color(theme::muted()),
            );
        }
        let cards = self.light_cards();
        self.card_grid(ui, DragList::Lights, cards, acts);
    }

    // -- modules: collapsible, draggable sections ---------------------------

    /// Section keys top to bottom: the saved order, then any section the
    /// saved order doesn't know (new in this version) in its default place.
    fn module_keys(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for k in &self.settings.module_order {
            if let Some((key, _)) = MODULES.iter().find(|(m, _)| m == k) {
                if !out.contains(key) {
                    out.push(key);
                }
            }
        }
        for (key, _) in MODULES {
            if !out.contains(&key) {
                out.push(key);
            }
        }
        out
    }

    fn is_collapsed(&self, key: &str) -> bool {
        self.settings.collapsed.iter().any(|k| k == key)
    }

    fn toggle_collapsed(&mut self, key: &str) {
        if let Some(i) = self.settings.collapsed.iter().position(|k| k == key) {
            self.settings.collapsed.remove(i);
        } else {
            self.settings.collapsed.push(key.to_string());
        }
        self.save_settings();
    }

    /// Lights in the user's dragged order; anything they haven't placed keeps
    /// the usual vendor/name order after them.
    fn ordered_lights(&self) -> Vec<Arc<Light>> {
        let ord = &self.settings.light_order;
        let mut v = self.lights.clone();
        v.sort_by_key(|l| ord.iter().position(|id| *id == l.id).unwrap_or(usize::MAX));
        v
    }

    /// The six-dot handle you drag a module or card by. Dragging starts the
    /// move; where it lands is worked out by [`Self::finish_drag`].
    fn grip(&mut self, ui: &mut egui::Ui, list: DragList, key: &str, title: &str) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(14.0, 22.0), Sense::drag());
        let resp = resp.on_hover_cursor(egui::CursorIcon::Grab);
        let active = resp.hovered() || resp.dragged();
        let col = if active { theme::text() } else { theme::caption().gamma_multiply(0.7) };
        for row in 0..3 {
            for c in 0..2 {
                ui.painter().circle_filled(
                    Pos2::new(rect.center().x - 2.5 + c as f32 * 5.0, rect.center().y - 5.0 + row as f32 * 5.0),
                    1.3,
                    col,
                );
            }
        }
        if resp.drag_started() {
            let grab = ui
                .ctx()
                .pointer_interact_pos()
                .map(|p| p - rect.min)
                .unwrap_or_default();
            self.drag = Some(Drag { list, key: key.to_string(), title: title.to_string(), grab });
        }
    }

    fn dragging(&self, list: DragList, key: &str) -> bool {
        self.drag.as_ref().is_some_and(|d| d.list == list && d.key == key)
    }

    /// While something from `list` is being dragged: draw where it would land
    /// and a ghost under the pointer; on release, move it there and save.
    /// `items` are this frame's (key, rect) in display order. In a grid,
    /// positions run left to right along each row.
    fn finish_drag(&mut self, ui: &egui::Ui, list: DragList, items: &[(String, Rect)], grid: bool) {
        let Some(drag) = self.drag.clone() else { return };
        if drag.list != list {
            return;
        }
        let ctx = ui.ctx().clone();
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
        let Some(p) = ctx.pointer_latest_pos() else { return };
        let others: Vec<&(String, Rect)> = items.iter().filter(|(k, _)| *k != drag.key).collect();
        // How many of the others come before the drop point.
        let row_top = others
            .iter()
            .map(|(_, r)| r.top())
            .filter(|t| *t <= p.y)
            .fold(f32::MIN, f32::max);
        let before = |r: &Rect| {
            if grid {
                r.top() < row_top - 0.5 || ((r.top() - row_top).abs() <= 0.5 && r.center().x < p.x)
            } else {
                r.center().y < p.y
            }
        };
        let pos = others.iter().filter(|(_, r)| before(r)).count();

        let fg = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_ghost")));
        // insertion marker
        let accent = Stroke::new(3.0, theme::accent());
        let half = GUTTER / 2.0;
        if let Some((_, r)) = others.get(pos) {
            if grid && (r.top() - row_top).abs() <= 0.5 {
                let x = r.left() - half;
                fg.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], accent);
            } else if grid {
                let prev = pos.checked_sub(1).and_then(|i| others.get(i));
                match prev {
                    Some((_, q)) => {
                        let x = q.right() + half;
                        fg.line_segment([Pos2::new(x, q.top()), Pos2::new(x, q.bottom())], accent);
                    }
                    None => {
                        let x = r.left() - half;
                        fg.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], accent);
                    }
                }
            } else {
                let y = r.top() - half;
                fg.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], accent);
            }
        } else if let Some((_, q)) = others.last() {
            if grid {
                let x = q.right() + half;
                fg.line_segment([Pos2::new(x, q.top()), Pos2::new(x, q.bottom())], accent);
            } else {
                let y = q.bottom() + half;
                fg.line_segment([Pos2::new(q.left(), y), Pos2::new(q.right(), y)], accent);
            }
        }
        // ghost: the header, lifted, following the pointer
        let w = items
            .iter()
            .find(|(k, _)| *k == drag.key)
            .map(|(_, r)| r.width().min(340.0))
            .unwrap_or(240.0);
        let ghost = Rect::from_min_size(p - drag.grab, Vec2::new(w, 34.0));
        fg.rect_filled(ghost.translate(Vec2::new(0.0, 4.0)), Rounding::same(4.0), Color32::from_black_alpha(90));
        fg.add(skin::panel(ghost, theme::panelhi_top(), theme::panelhi_bot(), theme::accent()));
        fg.text(
            Pos2::new(ghost.left() + 16.0, ghost.center().y),
            Align2::LEFT_CENTER,
            &drag.title,
            FontId::proportional(13.0),
            theme::text(),
        );

        if !ctx.input(|i| i.pointer.any_down()) {
            self.drag = None;
            let mut keys: Vec<String> = others.iter().map(|(k, _)| k.clone()).collect();
            keys.insert(pos.min(keys.len()), drag.key.clone());
            match list {
                DragList::Modules => self.settings.module_order = keys,
                DragList::Lights => {
                    self.settings.light_order =
                        keys.iter().filter_map(|k| k.strip_prefix("light:").map(str::to_string)).collect()
                }
                DragList::Groups => {
                    let old = std::mem::take(&mut self.settings.groups);
                    self.settings.groups = keys
                        .iter()
                        .filter_map(|k| k.strip_prefix("group:"))
                        .filter_map(|n| old.iter().find(|g| g.name == n).cloned())
                        .collect();
                }
            }
            self.save_settings();
        }
    }

    /// One section of the main window: a panel whose header carries a drag
    /// grip, a fold chevron and the title. Returns the panel's rect.
    fn module(
        &mut self,
        ui: &mut egui::Ui,
        key: &'static str,
        title: &str,
        badge: Option<String>,
        body: impl FnOnce(&mut Self, &mut egui::Ui),
    ) -> Rect {
        let ckey = format!("mod:{key}");
        let collapsed = self.is_collapsed(&ckey);
        let lifted = self.dragging(DragList::Modules, key);
        let bg = ui.painter().add(egui::Shape::Noop);
        let frame = egui::Frame::none()
            .inner_margin(egui::Margin {
                left: 8.0,
                right: 14.0,
                top: 7.0,
                bottom: if collapsed { 7.0 } else { 14.0 },
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if lifted {
                    ui.multiply_opacity(0.35);
                }
                ui.horizontal(|ui| {
                    self.grip(ui, DragList::Modules, key, title);
                    if fold_bar(ui, title, badge.as_deref(), !collapsed) {
                        self.toggle_collapsed(&ckey);
                    }
                });
                if !collapsed {
                    ui.add_space(8.0);
                    // Body lines up with the title, clear of the grip.
                    egui::Frame::none()
                        .inner_margin(egui::Margin { left: 18.0, ..Default::default() })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            body(self, ui);
                        });
                }
            });
        let rect = frame.response.rect;
        ui.painter().set(
            bg,
            skin::panel(rect, theme::panelhi_top(), theme::panelhi_bot(), theme::edge()),
        );
        rect
    }

    /// Lay `cards` out in an even grid (target ~300px each) and draw them.
    fn card_grid(&mut self, ui: &mut egui::Ui, list: DragList, cards: Vec<Card>, acts: &mut Vec<Act>) {
        if cards.is_empty() {
            return;
        }
        let avail = ui.available_width();
        let cols = (((avail + GUTTER) / (300.0 + GUTTER)).floor() as usize).clamp(1, cards.len());
        let card_w = (avail - GUTTER * (cols as f32 - 1.0)) / cols as f32;
        let mut rects = Vec::new();
        for row in cards.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GUTTER;
                for c in row {
                    let r = ui
                        .allocate_ui_with_layout(
                            Vec2::new(card_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| self.control_card(ui, list, c, acts),
                        )
                        .inner;
                    rects.push((c.key.clone(), r));
                }
            });
            ui.add_space(GUTTER - ui.spacing().item_spacing.y);
        }
        self.finish_drag(ui, list, &rects, true);
    }

    fn light_cards(&self) -> Vec<Card> {
        self.ordered_lights()
            .into_iter()
            .map(|l| Card {
                key: format!("light:{}", l.id),
                title: l.label().to_string(),
                group: None,
                members: vec![l],
            })
            .collect()
    }

    fn group_cards(&self) -> Vec<Card> {
        self.settings
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| Card {
                key: format!("group:{}", g.name),
                title: g.name.clone(),
                group: Some(i),
                members: g
                    .ids
                    .iter()
                    .filter_map(|id| self.lights.iter().find(|l| l.id == *id).cloned())
                    .collect(),
            })
            .collect()
    }

    fn new_group(&mut self, first: Option<&str>) {
        let mut n = self.settings.groups.len() + 1;
        while self.settings.groups.iter().any(|g| g.name == format!("Group {n}")) {
            n += 1;
        }
        let name = format!("Group {n}");
        self.settings.groups.push(LightGroup {
            name: name.clone(),
            ids: first.map(|s| vec![s.to_string()]).unwrap_or_default(),
        });
        self.renaming = Some((format!("group:{name}"), name, false));
        // Make sure it can be seen: the Groups module may be folded.
        self.settings.collapsed.retain(|k| k != "mod:groups");
        self.save_settings();
    }

    /// A light's card, or a group's: the same controls either way, driving
    /// every member at once for a group.
    fn control_card(&mut self, ui: &mut egui::Ui, list: DragList, card: &Card, acts: &mut Vec<Act>) -> Rect {
        let members = &card.members;
        let key = card.key.as_str();
        // The light whose colour the card shows: a lit member if there is one.
        let rep = members.iter().find(|l| l.power()).or(members.first()).cloned();
        let any_on = members.iter().any(|l| l.power());
        let (h, s, b, k) = match &rep {
            Some(l) => {
                let x = l.hsbk();
                (x[0], x[1], x[2], x[3])
            }
            None => (0, 0, 0, 3500),
        };
        let (cr, cg, cb) = display_rgb(h, s, k);
        let hue = Color32::from_rgb(cr, cg, cb);
        let level = b as f32 / 65535.0;
        let lit = ui.ctx().animate_value_with_time(
            egui::Id::new(("lit", key)),
            if any_on { 1.0 } else { 0.0 },
            0.3,
        );
        let glow = lit * (0.35 + 0.65 * level);
        let collapsed = self.is_collapsed(key);
        let lifted = self.dragging(list, key);

        let card_bg = ui.painter().add(egui::Shape::Noop);
        let card_frame = egui::Frame::none()
            .inner_margin(egui::Margin {
                left: 6.0,
                right: 12.0,
                top: 13.0,
                bottom: if collapsed { 10.0 } else { 12.0 },
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if lifted {
                    ui.multiply_opacity(0.35);
                }

                // header: grip | glowing bulb | name + detail | toggle | fold
                ui.horizontal(|ui| {
                    self.grip(ui, list, key, &card.title);
                    let (orect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    paint_bulb(ui.painter(), orect.center(), hue, lit, glow);
                    if card.group.is_some() && members.len() > 1 {
                        // a second bulb peeking out behind: it's a set
                        let c2 = orect.center() + Vec2::new(9.0, 9.0);
                        ui.painter().circle_filled(c2, 7.5, theme::panel());
                        ui.painter().text(
                            c2,
                            Align2::CENTER_CENTER,
                            members.len().to_string(),
                            FontId::proportional(9.0),
                            theme::text(),
                        );
                    }
                    ui.add_space(2.0);

                    let right_w = 70.0;
                    let text_w = (ui.available_width() - right_w).max(40.0);
                    let title_resp = ui
                        .allocate_ui_with_layout(
                            Vec2::new(text_w, 36.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.add_space(1.0);
                                let renaming = self.renaming.as_ref().is_some_and(|(k, _, _)| k == key);
                                if renaming {
                                    let (_, buf, armed) = self.renaming.as_mut().unwrap();
                                    let te = ui.add(
                                        egui::TextEdit::singleline(buf)
                                            .desired_width(text_w - 8.0)
                                            .font(FontId::proportional(13.0)),
                                    );
                                    // Focus once, and bring it on screen; after that
                                    // clicking away or Enter finishes the edit.
                                    if !*armed {
                                        *armed = true;
                                        te.request_focus();
                                        te.scroll_to_me(Some(Align::Center));
                                    } else if te.lost_focus() {
                                        let (_, new, _) = self.renaming.take().unwrap();
                                        if let Some(i) = card.group {
                                            self.rename_group(i, new.trim());
                                        }
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(&card.title).size(14.0).strong().color(theme::text()),
                                    );
                                }
                                let detail = match card.group {
                                    None => {
                                        let l = &members[0];
                                        let state = if l.power() {
                                            format!("{}%", l.brightness_pct().round() as i32)
                                        } else {
                                            "Off".into()
                                        };
                                        format!("{} · {} · {}", state, l.vendor.name(), l.ip)
                                    }
                                    Some(_) => {
                                        let on = members.iter().filter(|l| l.power()).count();
                                        format!(
                                            "{} light{} · {} on",
                                            members.len(),
                                            if members.len() == 1 { "" } else { "s" },
                                            on
                                        )
                                    }
                                };
                                ui.label(RichText::new(detail).size(9.5).color(theme::caption()));
                            },
                        )
                        .response;
                    let title_resp = ui
                        .interact(title_resp.rect, egui::Id::new(("card_title", key)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if collapsed { "Click to expand" } else { "Click to fold" });
                    if title_resp.clicked() && self.renaming.is_none() {
                        self.toggle_collapsed(key);
                    }
                    title_resp.context_menu(|ui| self.card_menu(ui, card));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if chevron(ui, egui::Id::new(("fold", key)), !collapsed).clicked() {
                            self.toggle_collapsed(key);
                        }
                        ui.add_space(4.0);
                        let mut on = match card.group {
                            None => *self.toggles.get(key).unwrap_or(&any_on),
                            Some(_) => any_on,
                        };
                        if !members.is_empty() && toggle(ui, egui::Id::new(("tgl", key)), &mut on) {
                            acts.push(Act::Power(members.clone(), on));
                            for l in members {
                                self.toggles.insert(format!("light:{}", l.id), on);
                            }
                        }
                        self.toggles.insert(key.to_string(), on);
                    });
                });

                if collapsed {
                    return;
                }

                if let Some(gi) = card.group {
                    ui.add_space(6.0);
                    self.group_members_row(ui, gi, members);
                }

                ui.add_space(8.0);
                hairline(ui);
                ui.add_space(10.0);

                let Some(rep) = rep.clone() else {
                    ui.label(
                        RichText::new("Add lights to this group to control them together.")
                            .size(10.5)
                            .color(theme::caption()),
                    );
                    return;
                };

                ui.multiply_opacity(0.55 + 0.45 * lit);

                let (mut bri, mut white) = *self
                    .knobs
                    .get(key)
                    .unwrap_or(&(rep.brightness_pct(), (k as f32).clamp(2500.0, 9000.0)));
                const COL: f32 = 84.0;
                const KGAP: f32 = 18.0;
                let pad = ((ui.available_width() - (COL * 2.0 + KGAP)) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    ui.allocate_ui_with_layout(Vec2::new(COL, 0.0), Layout::top_down(Align::Center), |ui| {
                        let res = knob(
                            ui, &mut bri, 0.0, 100.0, 66.0, theme::accent(), 100.0,
                            |v| format!("{}%", v as i32),
                        );
                        if let Some(v) = res.committed {
                            acts.push(Act::Bri(members.clone(), v));
                        } else if res.wheeled {
                            self.pending.insert(
                                format!("b:{key}"),
                                (Instant::now(), Act::Bri(members.clone(), bri)),
                            );
                        }
                        Self::caption(ui, "BRIGHTNESS");
                    });
                    ui.add_space(KGAP);
                    ui.allocate_ui_with_layout(Vec2::new(COL, 0.0), Layout::top_down(Align::Center), |ui| {
                        let res = knob(
                            ui, &mut white, 2500.0, 9000.0, 66.0, theme::warm(), 3500.0,
                            |v| format!("{}K", v as i32),
                        );
                        if let Some(v) = res.committed {
                            acts.push(Act::White(members.clone(), bri, v));
                        } else if res.wheeled {
                            self.pending.insert(
                                format!("w:{key}"),
                                (Instant::now(), Act::White(members.clone(), bri, white)),
                            );
                        }
                        Self::caption(ui, "WHITE");
                    });
                });
                self.knobs.insert(key.to_string(), (bri, white));

                ui.add_space(12.0);

                let n = theme::PRESETS.len() + 1;
                let dot = 24.0;
                let row_w = ui.available_width();
                let gap = ((row_w - dot * n as f32) / (n as f32 - 1.0)).clamp(2.0, 14.0);
                let lead = ((row_w - (dot * n as f32 + gap * (n as f32 - 1.0))) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.add_space(lead - gap.min(lead));
                    for rgb in theme::PRESETS {
                        let ph = color::rgb_to_hsbk(rgb[0], rgb[1], rgb[2], 3500);
                        let dh = (ph[0] as i32 - h as i32).rem_euclid(65536);
                        let dh = dh.min(65536 - dh);
                        // Whites match whites; colours match on hue, with
                        // slack on saturation (presets aren't fully saturated).
                        let pale = |x: u16| x < 9000;
                        let active = any_on
                            && if pale(ph[1]) || pale(s) {
                                pale(ph[1]) && pale(s)
                            } else {
                                dh < 2600 && (ph[1] as i32 - s as i32).abs() < 20000
                            };
                        let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        if swatch(ui, c, dot, active).clicked() {
                            acts.push(Act::Rgb(members.clone(), rgb));
                        }
                    }
                    let mut rgb = *self.pickers.entry(key.to_string()).or_insert([255, 255, 255]);
                    let wheel = color_wheel(ui, dot);
                    let pid = ui.make_persistent_id(("picker", key));
                    if wheel.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(pid));
                    }
                    egui::popup_below_widget(
                        ui,
                        pid,
                        &wheel,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            ui.set_min_width(200.0);
                            let mut c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                            if egui::color_picker::color_picker_color32(
                                ui,
                                &mut c,
                                egui::color_picker::Alpha::Opaque,
                            ) {
                                rgb = [c.r(), c.g(), c.b()];
                                self.pending.insert(
                                    format!("c:{key}"),
                                    (Instant::now(), Act::Rgb(members.clone(), rgb)),
                                );
                            }
                        },
                    );
                    self.pickers.insert(key.to_string(), rgb);
                });
            });

        let rect = card_frame.response.rect;
        let vivid = 0.35 + 0.65 * (s as f32 / 65535.0);
        let tint = |a: f32| Color32::from_rgba_unmultiplied(cr, cg, cb, (a * glow) as u8);
        let wash = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + rect.height() * 0.45));
        let bar = Rect::from_min_max(
            rect.min + Vec2::new(1.0, 1.0),
            Pos2::new(rect.max.x - 1.0, rect.min.y + 4.0),
        );
        ui.painter().set(
            card_bg,
            egui::Shape::Vec(vec![
                skin::panel(rect, theme::panel_top(), theme::panel_bot(), theme::edge()),
                skin::vgrad(wash, tint(26.0 * vivid), tint(0.0)),
                egui::Shape::rect_filled(
                    bar,
                    Rounding { nw: 2.0, ne: 2.0, sw: 0.0, se: 0.0 },
                    if glow > 0.02 { tint(235.0) } else { theme::track() },
                ),
            ]),
        );
        rect
    }

    /// Right-click menu on a card's name.
    fn card_menu(&mut self, ui: &mut egui::Ui, card: &Card) {
        match card.group {
            None => {
                let id = card.members[0].id.clone();
                let mut changed = false;
                for g in self.settings.groups.iter_mut() {
                    let inside = g.ids.contains(&id);
                    let label = if inside { format!("✓ In {}", g.name) } else { format!("Add to {}", g.name) };
                    if ui.button(label).clicked() {
                        if inside {
                            g.ids.retain(|x| *x != id);
                        } else {
                            g.ids.push(id.clone());
                        }
                        changed = true;
                        ui.close_menu();
                    }
                }
                if !self.settings.groups.is_empty() {
                    ui.separator();
                }
                if ui.button("New group with this light").clicked() {
                    self.new_group(Some(&id));
                    ui.close_menu();
                }
                if changed {
                    self.save_settings();
                }
            }
            Some(i) => {
                if ui.button("Rename").clicked() {
                    self.renaming = Some((card.key.clone(), card.title.clone(), false));
                    ui.close_menu();
                }
                if ui.button("Delete group").clicked() {
                    if i < self.settings.groups.len() {
                        self.settings.groups.remove(i);
                        self.save_settings();
                    }
                    ui.close_menu();
                }
            }
        }
    }

    fn rename_group(&mut self, i: usize, new: &str) {
        if new.is_empty() || self.settings.groups.iter().any(|g| g.name == new) {
            return;
        }
        let Some(g) = self.settings.groups.get_mut(i) else { return };
        let (old_key, new_key) = (format!("group:{}", g.name), format!("group:{new}"));
        g.name = new.to_string();
        for k in self.settings.collapsed.iter_mut() {
            if *k == old_key {
                *k = new_key.clone();
            }
        }
        self.save_settings();
    }

    /// A group's members as removable chips, plus a picker to add more.
    fn group_members_row(&mut self, ui: &mut egui::Ui, gi: usize, members: &[Arc<Light>]) {
        let mut remove: Option<String> = None;
        let mut add: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            ui.add_space(20.0);
            for l in members {
                if self.pill(ui, &format!("{}  ×", l.label()), false)
                    .on_hover_text("Remove from group")
                    .clicked()
                {
                    remove = Some(l.id.clone());
                }
            }
            let ids = self.settings.groups.get(gi).map(|g| g.ids.clone()).unwrap_or_default();
            let others: Vec<Arc<Light>> =
                self.ordered_lights().into_iter().filter(|l| !ids.contains(&l.id)).collect();
            if !others.is_empty() {
                egui::ComboBox::from_id_salt(("add_member", gi))
                    .selected_text("+ Add light")
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for l in &others {
                            if ui.selectable_label(false, l.label()).clicked() {
                                add = Some(l.id.clone());
                            }
                        }
                    });
            }
        });
        let changed = remove.is_some() || add.is_some();
        if let Some(g) = self.settings.groups.get_mut(gi) {
            if let Some(id) = remove {
                g.ids.retain(|x| *x != id);
            }
            if let Some(id) = add {
                g.ids.push(id);
            }
        }
        if changed {
            self.save_settings();
        }
    }

    /// Every scene name selectable in a schedule: built-ins, the user's saved
    /// scenes, and the special "All Off".
    fn all_scene_names(&self) -> Vec<String> {
        let mut v: Vec<String> = SCENES.iter().map(|s| s.name.to_string()).collect();
        v.extend(self.custom_scenes.iter().map(|s| s.name.clone()));
        v.push("All Off".to_string());
        v
    }

    /// The always-on scheduler section: lists existing schedules and an add
    /// row (time knobs, day chips, scene picker) that registers OS tasks.
    fn schedule_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let _ = self.sched_open; // folding is the module's job now

        // existing schedules
        let mut del = None;
        for (i, s) in self.schedules.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}   {}", s.time_str(), s.scene))
                        .size(12.0)
                        .monospace()
                        .color(theme::text()),
                );
                ui.label(RichText::new(s.days_label()).size(10.0).color(theme::muted()));
                if self.pill(ui, "×", false).clicked() {
                    del = Some(i);
                }
            });
        }
        if let Some(i) = del {
            acts.push(Act::DeleteSchedule(i));
        }

        ui.add_space(8.0);
        // add row: HOUR / MIN knobs + scene picker
        ui.horizontal(|ui| {
            nixie::time(ui, "sched", &mut self.sched_hour, &mut self.sched_min);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.add_space(10.0);
                let names = self.all_scene_names();
                egui::ComboBox::from_id_salt("sched_scene")
                    .selected_text(self.sched_scene.clone())
                    .show_ui(ui, |ui| {
                        for name in names {
                            ui.selectable_value(&mut self.sched_scene, name.clone(), name);
                        }
                    });
                Self::caption(ui, "SCENE");
            });
        });
        ui.add_space(6.0);
        // day chips + add
        ui.horizontal(|ui| {
            const ABBR: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
            for i in 0..7 {
                if self.pill(ui, ABBR[i], self.sched_days[i]).clicked() {
                    self.sched_days[i] = !self.sched_days[i];
                }
            }
            ui.add_space(12.0);
            if self.pill(ui, "Add schedule", false).clicked() {
                acts.push(Act::AddSchedule);
            }
        });
        ui.label(
            RichText::new(
                schedule::NOTE,
            )
            .size(9.5)
            .color(theme::caption()),
        );
    }
}

impl eframe::App for VesperApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.place_window(ctx);
        self.drain_messages(ctx);
        self.flush_pending(ctx);

        // Release the audio capture whenever we're not in Music mode (however
        // the mode ended - MotionOff, a scene tap, discovery, etc).
        if self.driver.mode != Some(Mode::Music) && self.music.active() {
            self.music.stop();
        }

        // Close button minimises to the tray instead of quitting (unless the
        // tray's Quit was chosen, which sets really_quit). Not on Linux: many
        // desktops there show no tray icon, and Wayland can't hide a window,
        // so the app could end up running with no way to reach it.
        if cfg!(not(target_os = "linux"))
            && ctx.input(|i| i.viewport().close_requested())
            && !self.really_quit.load(Ordering::Relaxed)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.set_status("Minimised to tray — right-click the tray icon for options.", false);
        }
        if self.driver.mode.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if !self.pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Sleep timer: when it elapses, fade every light off and silence the
        // audio beds. Checked here (not on a thread) and kept ticking by a
        // repaint request so the countdown stays live even when idle.
        if let Some(end) = self.timer_end {
            if Instant::now() >= end {
                self.timer_end = None;
                self.audio.stop();
                self.noise.stop();
                let lights = self.lights.clone();
                self.set_status("Sleep timer: fading everything off …", false);
                self.spawn_cmd(ctx, "Sleep timer: lights off.".into(), move |c| {
                    // 3s fade where the vendor supports it
                    c.each(&lights, |_, l| c.set_power(l, false, 3000));
                });
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }

        // Wake/sunrise alarm: at the set time, start the sunrise ramp.
        if let Some(end) = self.wake_end {
            if Instant::now() >= end {
                self.wake_end = None;
                self.sunrise_stop = Some(self.start_sunrise(ctx, self.wake_rise_min));
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }

        // The moment the splash starts fading, begin assembling the UI beneath
        // it so the two overlap instead of cutting.
        if self.intro_start.is_none() && self.splash.handover() > 0.0 {
            self.intro_start = Some(Instant::now());
        }
        if self
            .intro_start
            .is_some_and(|s| s.elapsed() < Duration::from_millis(1400))
        {
            ctx.request_repaint();
        }

        let mut acts: Vec<Act> = Vec::new();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::bg_bot())
                    .inner_margin(egui::Margin::symmetric(14.0, 12.0)),
            )
            .show(ctx, |ui| {
                // window backdrop: a graphite top-to-bottom gradient behind
                // everything (painted first, so all content lands on top).
                ui.painter()
                    .add(skin::vgrad(ui.clip_rect(), theme::bg_top(), theme::bg_bot()));

                // Scene feedback: the room's new colour washes down the top of
                // the window and fades - a nod that the scene landed, not a
                // flash that demands attention.
                if let Some((t0, col)) = self.scene_flash {
                    let e = t0.elapsed().as_secs_f32();
                    if e >= 1.1 {
                        self.scene_flash = None;
                    } else {
                        let a = (1.0 - e / 1.1).powi(2) * 0.22;
                        let r = ui.clip_rect();
                        let wash = Rect::from_min_max(
                            r.min,
                            Pos2::new(r.max.x, r.min.y + r.height() * 0.45),
                        );
                        ui.painter().add(skin::vgrad(
                            wash,
                            Color32::from_rgba_unmultiplied(
                                col.r(),
                                col.g(),
                                col.b(),
                                (a * 255.0) as u8,
                            ),
                            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 0),
                        ));
                        ctx.request_repaint();
                    }
                }

                // ---- toolbar -------------------------------------------------
                let avail_w = ui.available_width();
                let intro0 = self.intro_alpha(0);
                ui.set_opacity(intro0);
                // Wrapping, not right-aligned: right-to-left pushed the
                // overflow off the left edge instead of onto a second row.
                let toolbar_used = ui.horizontal_wrapped(|ui| {
                    {
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.label(
                                RichText::new("Ves").size(18.0).strong().color(theme::text()),
                            );
                            ui.label(
                                RichText::new("per").size(18.0).strong().color(theme::accent()),
                            );
                        });
                        ui.add_space(6.0);
                        let label = if self.discovering { "Discovering…" } else { "Discover" };
                        if self.pill(ui, label, false).clicked() && !self.discovering {
                            acts.push(Act::Discover);
                        }
                        if self.pill(ui, "+ Hue", false).clicked() {
                            self.dialog = Some(Dialog::Hue);
                        }
                        if self.pill(ui, "+ Nanoleaf", false).clicked() {
                            self.dialog = Some(Dialog::Nanoleaf);
                        }
                        if self.pill(ui, "+ By IP", false).clicked() {
                            self.dialog = Some(Dialog::ByIp);
                        }
                        if self
                            .pill(ui, "?", false)
                            .on_hover_text("How the dials work")
                            .clicked()
                        {
                            self.knob_guide = Some(KnobGuide::new());
                        }
                        // theme picker
                        let before = self.theme_idx;
                        egui::ComboBox::from_id_salt("theme_pick")
                            .selected_text(theme::current().name)
                            .width(96.0)
                            .show_ui(ui, |ui| {
                                for (i, t) in theme::THEMES.iter().enumerate() {
                                    ui.selectable_value(&mut self.theme_idx, i, t.name);
                                }
                            });
                        if self.theme_idx != before {
                            theme::set(self.theme_idx);
                            apply_visuals(ui.ctx());
                            self.save_settings();
                        }
                        ui.min_rect().width()
                    }
                })
                .inner;
                // One-shot layout probe (VESPER_LAYOUT_LOG=<file>): what the
                // rows actually need vs the width they get.
                if let Ok(path) = std::env::var("VESPER_LAYOUT_LOG") {
                    if self.intro_start.is_some() && !self.layout_logged {
                        self.layout_logged = true;
                        let _ = std::fs::write(
                            path,
                            format!(
                                "available width: {avail_w:.0}\ntoolbar needs:   {toolbar_used:.0}\n\
                                 overflow:        {:.0}\n",
                                (toolbar_used - avail_w).max(0.0)
                            ),
                        );
                    }
                }
                ui.add_space(2.0);
                ui.label(
                    RichText::new(&self.status)
                        .size(10.0)
                        .color(if self.status_err { theme::err() } else { theme::muted() }),
                );
                ui.add_space(6.0);

                // Everything below the toolbar scrolls as one. The master
                // panel grows a lot when Noise/Timer are expanded, so if only
                // the lower half scrolled it would push the rest out of the
                // window entirely.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {

                // ---- modules ------------------------------------------------
                // Every section is a module: folds from its header, and can be
                // dragged by its grip to a new place. The order and what's
                // folded are remembered.
                let gap = GUTTER - ui.spacing().item_spacing.y;
                let mut rects: Vec<(String, Rect)> = Vec::new();
                for (i, key) in self.module_keys().into_iter().enumerate() {
                    ui.set_opacity(self.intro_alpha((i + 1).min(3)));
                    let title = MODULES.iter().find(|(k, _)| *k == key).map(|(_, t)| *t).unwrap_or(key);
                    let acts = &mut acts;
                    let rect = match key {
                        "master" => self.module(ui, key, title, None, |s, ui| s.mod_master(ui, acts)),
                        "effects" => {
                            let badge = self.driver.mode.map(|m| m.label().to_string());
                            self.module(ui, key, title, badge, |s, ui| s.mod_effects(ui, acts))
                        }
                        "my_scenes" => {
                            let n = self.custom_scenes.len();
                            let badge = (n > 0).then(|| n.to_string());
                            self.module(ui, key, title, badge, |s, ui| s.mod_my_scenes(ui, acts))
                        }
                        "scenes" => self.module(ui, key, title, None, |s, ui| s.mod_scenes(ui, acts)),
                        "groups" => {
                            let n = self.settings.groups.len();
                            let badge = (n > 0).then(|| n.to_string());
                            self.module(ui, key, title, badge, |s, ui| s.mod_groups(ui, acts))
                        }
                        "lights" => {
                            let on = self.lights.iter().filter(|l| l.power()).count();
                            let badge = (!self.lights.is_empty())
                                .then(|| format!("{on} of {} on", self.lights.len()));
                            self.module(ui, key, title, badge, |s, ui| s.mod_lights(ui, acts))
                        }
                        _ => {
                            let n = self.schedules.len();
                            let badge = (n > 0).then(|| n.to_string());
                            self.module(ui, key, title, badge, |s, ui| s.schedule_ui(ui, acts))
                        }
                    };
                    rects.push((key.to_string(), rect));
                    ui.add_space(gap);
                }
                self.finish_drag(ui, DragList::Modules, &rects, false);
                }); // scroll area
            });

        // The add-a-brand dialog sits above the app but below the splash.
        let mut dlg_acts: Vec<Act> = Vec::new();
        self.dialog_ui(ctx, &mut dlg_acts);
        acts.extend(dlg_acts);
        // The dials guide waits for the splash to finish, so the very first
        // thing a new user sees isn't a pop-up over the launch animation.
        if self.dialog.is_none() && self.splash.handover() >= 1.0 {
            self.knob_guide_ui(ctx);
        }

        for act in acts {
            self.act(ctx, act);
        }

        // Launch animation, painted over the app (which lays itself out and
        // finishes discovery underneath) and cross-fading away.
        self.splash.show(ctx);
    }
}

impl Drop for VesperApp {
    fn drop(&mut self) {
        self.save_settings();
        self.driver.stop_current();
        self.audio.stop();
        self.noise.stop();
        self.music.stop();
    }
}

/// One pass of the rejoin watcher: remembered lights not in `listed` that
/// now answer, plus (when `full`) anything new a discovery turns up.
fn rejoin_pass(ctrl: &Controller, listed: &[String], full: bool) -> Vec<Arc<Light>> {
    let missing: Vec<known::Known> = known::load()
        .into_iter()
        .filter(|k| !listed.contains(&k.id))
        .collect();
    let mut back = if missing.is_empty() {
        Vec::new()
    } else {
        ctrl.reconnect(&missing)
    };
    if full {
        back = merge(back, ctrl.discover());
    }
    // A listed bulb may now hold a missing one's old address.
    back.retain(|l| !listed.contains(&l.id));
    back
}

fn main() -> eframe::Result<()> {
    let root = util::assets_root();

    // Headless diagnostic: `vesper.exe --discover [out.txt]` runs one
    // discovery pass and writes what it found (the GUI subsystem has no
    // console to print to).
    let args: Vec<String> = std::env::args().collect();

    // Headless apply: `vesper.exe --apply "<scene>"` (or "All Off") discovers
    // the lights, applies the scene, and exits. This is what the scheduled
    // Task Scheduler entries run, so schedules fire without the GUI open.
    if args.get(1).map(String::as_str) == Some("--apply") {
        let name = args.get(2).cloned().unwrap_or_default();
        let ctrl = Controller::new(&config::dir());
        let lights = ctrl.discover_with_known(&known::load());
        let n = lights.len();
        if name.eq_ignore_ascii_case("All Off") || name.eq_ignore_ascii_case("off") {
            ctrl.each(&lights, |_, l| ctrl.set_power(l, false, 400));
        } else if let Some(sc) = SCENES.iter().find(|s| s.name == name) {
            apply_scene(&ctrl, &lights, sc, true);
        } else if let Some(cs) =
            custom::load(&config::file("custom_scenes.json")).iter().find(|c| c.name == name)
        {
            custom::apply(&ctrl, &lights, cs, true);
        } else {
            eprintln!("No scene called \"{name}\".");
            std::process::exit(2);
        }
        println!("{name}: sent to {n} light(s).");
        return Ok(());
    }

    // Headless audio-loopback self-test: play a tone and check the music
    // capture's level responds. `vesper.exe --audiocheck [out.txt]`.
    if args.get(1).map(String::as_str) == Some("--audiocheck") {
        use rodio::Source;
        let mut maxv = 0u32;
        let started;
        {
            let (_stream, handle) = rodio::OutputStream::try_default().expect("audio out");
            let sink = rodio::Sink::try_new(&handle).expect("sink");
            sink.append(
                rodio::source::SineWave::new(440.0)
                    .amplify(0.3)
                    .take_duration(Duration::from_secs(3)),
            );
            let mut m = music::Music::new();
            started = m.start();
            let lvl = m.level_handle();
            for _ in 0..28 {
                std::thread::sleep(Duration::from_millis(100));
                maxv = maxv.max(lvl.load(std::sync::atomic::Ordering::Relaxed));
            }
        }
        let path = args.get(2).cloned().unwrap_or_else(|| "audiocheck.txt".into());
        let _ = std::fs::write(
            path,
            format!(
                "loopback stream started: {started}\n\
                 max captured level (0..1000): {maxv}\n\
                 verdict: {}\n",
                if maxv > 20 { "LOOPBACK WORKS" } else { "no signal captured" }
            ),
        );
        return Ok(());
    }

    // Headless check that every noise layer actually reaches the speakers -
    // synthesised and recorded alike - by raising each one alone and watching
    // the loopback capture. `vesper.exe --noisecheck [out.txt]`.
    if args.get(1).map(String::as_str) == Some("--noisecheck") {
        let mut m = music::Music::new();
        let started = m.start();
        let lvl = m.level_handle();
        let mut n = noise::Noise::new(root.join("audio"));
        n.set_master(100.0);
        let mut report = format!("loopback started: {started}\n");
        for k in noise::KINDS {
            n.set_level(k, 100.0);
            std::thread::sleep(Duration::from_millis(400)); // let it spin up
            let mut peak = 0u32;
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(80));
                peak = peak.max(lvl.load(std::sync::atomic::Ordering::Relaxed));
            }
            n.set_level(k, 0.0);
            std::thread::sleep(Duration::from_millis(250)); // let it decay
            report.push_str(&format!(
                "  {:10} {:>5}  {}  {}\n",
                k.label(),
                peak,
                if k.sample_name().is_some() { "recorded " } else { "synth    " },
                if peak > 15 { "AUDIBLE" } else { "SILENT" }
            ));
        }
        n.stop();
        let path = args.get(2).cloned().unwrap_or_else(|| "noisecheck.txt".into());
        let _ = std::fs::write(path, report);
        return Ok(());
    }

    // Headless check of "add by IP": `vesper.exe --probe <ip> [out.txt]`.
    if args.get(1).map(String::as_str) == Some("--probe") {
        let ip = args.get(2).cloned().unwrap_or_default();
        let ctrl = Controller::new(&config::dir());
        let t = Instant::now();
        let found = ctrl.add_by_ip(&ip);
        let out = match &found {
            Some(l) => format!(
                "FOUND {} '{}' at {} in {:?}\n  power={} hsbk={:?}\n",
                l.vendor.name(),
                l.label(),
                l.ip,
                t.elapsed(),
                l.power(),
                l.hsbk()
            ),
            None => format!("nothing answered at {ip} ({:?})\n", t.elapsed()),
        };
        let path = args.get(3).cloned().unwrap_or_else(|| "probe.txt".into());
        let _ = std::fs::write(path, out);
        return Ok(());
    }

    // Headless check that every noise scene is audible, and roughly how loud
    // each sits. `vesper.exe --scenecheck [out.txt]`.
    if args.get(1).map(String::as_str) == Some("--scenecheck") {
        let mut m = music::Music::new();
        let started = m.start();
        let lvl = m.level_handle();
        let mut n = noise::Noise::new(root.join("audio"));
        n.set_master(100.0);
        let mut report = format!("loopback started: {started}\n");
        for sc in noise::SCENES {
            n.apply_scene(sc);
            std::thread::sleep(Duration::from_millis(500));
            let mut peak = 0u32;
            for _ in 0..14 {
                std::thread::sleep(Duration::from_millis(80));
                peak = peak.max(lvl.load(std::sync::atomic::Ordering::Relaxed));
            }
            report.push_str(&format!(
                "  {:14} {:>5}  {}  [{}]\n",
                sc.name,
                peak,
                if peak > 15 { "AUDIBLE" } else { "SILENT " },
                sc.mix
                    .iter()
                    .map(|(k, v)| format!("{} {}", k.label(), *v as i32))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            n.clear();
            std::thread::sleep(Duration::from_millis(300));
        }
        n.stop();
        let path = args.get(2).cloned().unwrap_or_else(|| "scenecheck.txt".into());
        let _ = std::fs::write(path, report);
        return Ok(());
    }

    // Headless check of the audio mixer: does the noise bus dial attenuate
    // independently of the master? `vesper.exe --mixcheck [out.txt]`.
    if args.get(1).map(String::as_str) == Some("--mixcheck") {
        let mut m = music::Music::new();
        let started = m.start();
        let lvl = m.level_handle();
        let mut n = noise::Noise::new(root.join("audio"));
        // Steady tone, kept low enough that the meter doesn't saturate - at
        // full level both 50% and 100% pin it and the test proves nothing.
        n.set_level(noise::NoiseKind::Pink, 30.0);
        // Baseline first: the loopback hears *everything* the PC plays, so
        // without this a reading can't be attributed to us.
        let (base, _) = settled_level(&lvl, 1600, 1200);
        let mut report = format!(
            "loopback started: {started}\nbaseline (nothing from us): {base}\n"
        );
        for (bus, master) in [(100.0, 100.0), (50.0, 100.0), (100.0, 50.0), (0.0, 100.0)] {
            n.set_master(bus * master / 100.0);
            let (mean, _peak) = settled_level(&lvl, 1600, 1200);
            report.push_str(&format!(
                "  bus {bus:>5.0}  master {master:>5.0}  ->  level {mean}\n"
            ));
        }
        n.stop();
        let path = args.get(2).cloned().unwrap_or_else(|| "mixcheck.txt".into());
        let _ = std::fs::write(path, report);
        return Ok(());
    }

    // Headless check of the rejoin watcher: `vesper.exe --rejoin [out.txt]`.
    // Treats the first answering remembered light as "missing" and checks a
    // watcher pass brings it back - while timing a confirmed command to
    // another bulb, which must not stall behind probes of bulbs that are off.
    if args.get(1).map(String::as_str) == Some("--rejoin") {
        let ctrl = Controller::new(&config::dir());
        let live = ctrl.reconnect(&known::load());
        let mut out = format!("{} remembered light(s) answering\n", live.len());
        if let Some((gone, rest)) = live.split_first() {
            let listed: Vec<String> = rest.iter().map(|l| l.id.clone()).collect();
            let (back, took, cmd) = std::thread::scope(|s| {
                let pass = s.spawn(|| {
                    let t = Instant::now();
                    let b = rejoin_pass(&ctrl, &listed, false);
                    (b, t.elapsed())
                });
                // Give the pass time to start probing, then send a command.
                std::thread::sleep(Duration::from_millis(50));
                let cmd = rest.first().map(|l| {
                    let t = Instant::now();
                    let ok = ctrl.lifx.ping_ack(l);
                    (l.label(), ok, t.elapsed())
                });
                let (b, took) = pass.join().unwrap();
                (b, took, cmd)
            });
            out.push_str(&format!(
                "pretended '{}' was missing; pass took {:?} and returned [{}]\n",
                gone.label(),
                took,
                back.iter().map(|l| l.label()).collect::<Vec<_>>().join(", ")
            ));
            if let Some((name, ok, t)) = cmd {
                out.push_str(&format!("command to '{name}' during the pass: ack={ok} in {t:?}\n"));
            }
        }
        let path = args.get(2).cloned().unwrap_or_else(|| "rejoin.txt".into());
        let _ = std::fs::write(path, out);
        return Ok(());
    }

    // Headless check of scene latency without visibly changing anything:
    // `vesper.exe --latency [out.txt]` re-sends every bulb its own colour,
    // twice each (a scene sends colour then power), first one bulb after
    // another as scenes used to, then all at once.
    if args.get(1).map(String::as_str) == Some("--latency") {
        let ctrl = Controller::new(&config::dir());
        let lights: Vec<Arc<Light>> = ctrl
            .reconnect(&known::load())
            .into_iter()
            .filter(|l| l.vendor == crate::light::Vendor::Lifx)
            .collect();
        let mut out = format!("{} LIFX light(s)\n", lights.len());
        // Third round: a bulb that's stopped answering (switched off at the
        // wall since it was listed), mid-list - the case that hurt most.
        let mut with_dead = lights.clone();
        with_dead.insert(
            lights.len() / 2,
            ctrl.lifx.light_for("10.0.0.250", 0x0000_d073_d500_beef),
        );
        for round in 0..3 {
            let lights = if round == 2 { &with_dead } else { &lights };
            let t = Instant::now();
            for l in lights {
                ctrl.lifx.ping_ack(l);
                ctrl.lifx.ping_ack(l);
            }
            let seq = t.elapsed();
            let t = Instant::now();
            let lifx = &ctrl.lifx;
            // (acked, when this bulb was done)
            let res: Vec<(bool, Duration)> = std::thread::scope(|s| {
                let hs: Vec<_> = lights
                    .iter()
                    .map(|l| {
                        s.spawn(move || {
                            let ok = lifx.ping_ack(l) & lifx.ping_ack(l);
                            (ok, t.elapsed())
                        })
                    })
                    .collect();
                hs.into_iter()
                    .map(|h| h.join().unwrap_or((false, Duration::ZERO)))
                    .collect()
            });
            let live_done = res.iter().filter(|r| r.0).map(|r| r.1).max();
            out.push_str(&format!(
                "round {}{}: one at a time {:?} | all at once: answering bulbs done in {:?} \
                 | acked {}/{}\n",
                round + 1,
                if round == 2 { " (+1 dead bulb)" } else { "" },
                seq,
                live_done.unwrap_or_default(),
                res.iter().filter(|r| r.0).count(),
                res.len()
            ));
        }
        let path = args.get(2).cloned().unwrap_or_else(|| "latency.txt".into());
        let _ = std::fs::write(path, out);
        return Ok(());
    }

    if args.get(1).map(String::as_str) == Some("--discover") {
        let ctrl = Controller::new(&config::dir());
        let known = known::load();
        let start = Instant::now();
        let back = ctrl.reconnect(&known);
        let reconnect_took = start.elapsed();
        let start = Instant::now();
        let lights = ctrl.discover();
        let mut out = format!(
            "assets_root: {}\nreconnected {} of {} remembered light(s) in {:?}\n\
             discovered {} light(s) in {:?}\n",
            root.display(),
            back.len(),
            known.len(),
            reconnect_took,
            lights.len(),
            start.elapsed()
        );
        for l in &lights {
            let ack = match l.vendor {
                crate::light::Vendor::Lifx => {
                    let t = Instant::now();
                    let ok = ctrl.lifx.ping_ack(l);
                    format!("ack={} ({}ms)", ok, t.elapsed().as_millis())
                }
                _ => "ack=n/a".to_string(),
            };
            out.push_str(&format!(
                "  {:8} | {:20} | {:15} | on={} | hsbk={:?} | {}\n",
                l.vendor.name(),
                l.label(),
                l.ip,
                l.power(),
                l.hsbk(),
                ack
            ));
        }
        match args.get(2) {
            Some(path) => drop(std::fs::write(path, out)),
            // The Windows build is a GUI program with no console to print to.
            None if cfg!(windows) => drop(std::fs::write("discover_out.txt", out)),
            None => print!("{out}"),
        }
        return Ok(());
    }
    // Past the headless modes: only one GUI at a time. A second launch brings
    // the running one forward (it's probably hidden in the tray, which is
    // exactly when someone clicks the shortcut again) rather than stacking up
    // another tray icon, audio engine and set of commands to the same bulbs.
    if single::already_running("Vesper") {
        return Ok(());
    }

    // Wide enough for the toolbar's full run of buttons (measured at ~578px
    // of content plus margins); everything below wraps or scrolls, so this is
    // a comfortable size rather than a required one.
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([660.0, 900.0])
        .with_min_inner_size([430.0, 380.0])
        .with_title("Vesper")
        // Matches vesper.desktop, so Linux panels show the right icon.
        .with_app_id("vesper");
    if let Some(icon) = load_icon(&root) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        // Don't restore the saved window geometry: if the window was last
        // closed on a monitor that's since been unplugged (or moved partly
        // off-screen), it comes back somewhere you can't reach it.
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Vesper",
        options,
        Box::new(move |cc| Ok(Box::new(VesperApp::new(cc, root)))),
    )
}

/// A thin divider that fades out toward both ends.
fn hairline(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    let e = theme::edge();
    let mut mesh = egui::Mesh::default();
    let clear = Color32::TRANSPARENT;
    let xs = [r.min.x, r.min.x + r.width() * 0.2, r.max.x - r.width() * 0.2, r.max.x];
    let cs = [clear, e, e, clear];
    for (x, c) in xs.iter().zip(cs) {
        mesh.colored_vertex(Pos2::new(*x, r.min.y), c);
        mesh.colored_vertex(Pos2::new(*x, r.max.y), c);
    }
    for i in 0..3u32 {
        let j = i * 2;
        mesh.add_triangle(j, j + 1, j + 2);
        mesh.add_triangle(j + 1, j + 3, j + 2);
    }
    ui.painter().add(egui::Shape::Mesh(mesh));
}

/// A bulb in its current colour: a lit core with a soft halo whose reach
/// follows brightness. Off, it's a dark glass ball.
fn paint_bulb(p: &egui::Painter, c: Pos2, hue: Color32, lit: f32, glow: f32) {
    let core = 11.0;
    for i in (0..8).rev() {
        let t = i as f32 / 8.0;
        let a = (1.0 - t).powi(2) * 34.0 * glow;
        let col = Color32::from_rgba_unmultiplied(hue.r(), hue.g(), hue.b(), a as u8);
        p.circle_filled(c, core + 2.0 + t * 7.0, col);
    }
    let dark = theme::knob_face();
    let mix = |a: u8, b: u8, f: f32| (a as f32 + (b as f32 - a as f32) * f) as u8;
    let f = 0.18 + 0.82 * lit;
    let fill = Color32::from_rgb(mix(dark.r(), hue.r(), f), mix(dark.g(), hue.g(), f), mix(dark.b(), hue.b(), f));
    let shade = Color32::from_rgb(
        (fill.r() as f32 * 0.72) as u8,
        (fill.g() as f32 * 0.72) as u8,
        (fill.b() as f32 * 0.72) as u8,
    );
    p.add(skin::vgrad_circle(c, core, fill, shade));
    // glassy highlight
    p.circle_filled(c + Vec2::new(-3.5, -4.0), 3.2, Color32::from_white_alpha((40.0 + 70.0 * lit) as u8));
    p.circle_stroke(c, core, Stroke::new(1.0, Color32::from_black_alpha(110)));
}

/// A round colour button: lifts on hover, ringed when it's the bulb's colour.
fn swatch(ui: &mut egui::Ui, c: Color32, size: f32, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    let ctr = rect.center() - Vec2::new(0.0, hover);
    let r = size * 0.4 + hover * 1.5;
    p.circle_filled(ctr + Vec2::new(0.0, 1.5), r, Color32::from_black_alpha(90));
    let dk = Color32::from_rgb((c.r() as f32 * 0.75) as u8, (c.g() as f32 * 0.75) as u8, (c.b() as f32 * 0.75) as u8);
    p.add(skin::vgrad_circle(ctr, r, c, dk));
    p.circle_filled(ctr + Vec2::new(-r * 0.3, -r * 0.35), r * 0.28, Color32::from_white_alpha(60));
    if active {
        p.circle_stroke(ctr, r + 2.5, Stroke::new(1.5, theme::text()));
    } else if hover > 0.01 {
        p.circle_stroke(ctr, r + 2.5, Stroke::new(1.0, Color32::from_white_alpha((90.0 * hover) as u8)));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The custom-colour button: a little hue wheel, white at the centre.
fn color_wheel(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let ctr = rect.center() - Vec2::new(0.0, hover);
    let r = size * 0.4 + hover * 1.5;
    let p = ui.painter();
    p.circle_filled(ctr + Vec2::new(0.0, 1.5), r, Color32::from_black_alpha(90));
    p.add(skin::wheel(ctr, r, Color32::WHITE, |t| {
        let (cr, cg, cb) = color::hsv_to_rgb(t, 1.0, 1.0);
        Color32::from_rgb((cr * 255.0) as u8, (cg * 255.0) as u8, (cb * 255.0) as u8)
    }));
    if hover > 0.01 {
        p.circle_stroke(ctr, r + 2.5, Stroke::new(1.0, Color32::from_white_alpha((90.0 * hover) as u8)));
    }
    resp.on_hover_text("Pick any colour").on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Space between every module and card.
const GUTTER: f32 = 10.0;

/// The main window's sections: key (saved in settings) and title.
const MODULES: [(&str, &str); 7] = [
    ("master", "Light & sound"),
    ("effects", "Effects"),
    ("my_scenes", "My scenes"),
    ("scenes", "Scenes"),
    ("groups", "Groups"),
    ("lights", "Lights"),
    ("schedules", "Schedules"),
];

/// Which list a drag is reordering.
#[derive(Clone, Copy, PartialEq, Debug)]
enum DragList {
    Modules,
    Lights,
    Groups,
}

#[derive(Clone)]
struct Drag {
    list: DragList,
    key: String,
    title: String,
    /// Where in the grip the pointer took hold, so the ghost doesn't jump.
    grab: Vec2,
}

/// What a control card shows: one light, or a group of them.
struct Card {
    /// "light:<id>" or "group:<name>" - also its collapse/state key.
    key: String,
    title: String,
    /// Index into the saved groups, for a group card.
    group: Option<usize>,
    /// The lights it drives (a group's members that are on the network now).
    members: Vec<Arc<Light>>,
}

/// A small round fold button: a chevron that points down when open.
fn chevron(ui: &mut egui::Ui, id: egui::Id, open: bool) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(id.with("o"), open, 0.15);
    let p = ui.painter();
    if resp.hovered() {
        p.circle_filled(rect.center(), 10.0, theme::panel().gamma_multiply(0.9));
    }
    let col = if resp.hovered() { theme::text() } else { theme::caption() };
    // rotate a ">" by 90 degrees as it opens
    let a = t * std::f32::consts::FRAC_PI_2;
    let rot = |v: Vec2| Vec2::new(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
    let c = rect.center();
    let pts = [Vec2::new(-2.0, -4.0), Vec2::new(2.5, 0.0), Vec2::new(-2.0, 4.0)];
    let st = Stroke::new(1.8, col);
    p.line_segment([c + rot(pts[0]), c + rot(pts[1])], st);
    p.line_segment([c + rot(pts[1]), c + rot(pts[2])], st);
    resp
}

/// A module's header: chevron, title, optional badge on the right, a rule,
/// and the whole bar clickable to fold. Returns true when clicked.
fn fold_bar(ui: &mut egui::Ui, title: &str, badge: Option<&str>, open: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let id = resp.id;
    let t = ui.ctx().animate_bool_with_time(id.with("o"), open, 0.15);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, Rounding::same(4.0), theme::panel().gamma_multiply(0.6));
    }
    let col = if resp.hovered() { theme::text() } else { theme::caption() };
    let a = t * std::f32::consts::FRAC_PI_2;
    let rot = |v: Vec2| Vec2::new(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
    let c = Pos2::new(rect.left() + 10.0, rect.center().y);
    let st = Stroke::new(1.6, col);
    let pts = [Vec2::new(-1.8, -3.6), Vec2::new(2.2, 0.0), Vec2::new(-1.8, 3.6)];
    p.line_segment([c + rot(pts[0]), c + rot(pts[1])], st);
    p.line_segment([c + rot(pts[1]), c + rot(pts[2])], st);
    let galley = p.layout_no_wrap(
        title.to_uppercase(),
        FontId::proportional(11.5),
        theme::text(),
    );
    let tx = rect.left() + 22.0;
    let tw = galley.size().x;
    p.galley(Pos2::new(tx, rect.center().y - galley.size().y / 2.0), galley, theme::text());
    let mut rule_end = rect.right() - 4.0;
    if let Some(b) = badge {
        let g = p.layout_no_wrap(b.to_string(), FontId::proportional(10.0), theme::caption());
        let bw = g.size().x;
        p.galley(
            Pos2::new(rect.right() - 6.0 - bw, rect.center().y - g.size().y / 2.0),
            g,
            theme::caption(),
        );
        rule_end = rect.right() - 14.0 - bw;
    }
    let rx = tx + tw + 10.0;
    if rule_end > rx {
        p.line_segment(
            [Pos2::new(rx, rect.center().y), Pos2::new(rule_end, rect.center().y)],
            Stroke::new(1.0, theme::edge().gamma_multiply(0.55)),
        );
    }
    resp.clicked()
}

//! The launch chime: a few seconds of bright piano played once, under the
//! splash, when the GUI opens. The file is `audio/startup.ogg` (see
//! CREDITS.md for its source and licence).
//!
//! It plays on its own thread with its own rodio output, so it neither waits
//! on nor disturbs the ambience and noise engines, and the device is released
//! as soon as the chime ends. Any failure (no audio device, missing or bad
//! file) is silent: a startup sound is never worth an error.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use rodio::{Decoder, OutputStream, Sink};

/// The chime sits a little under the scene ambience at the same volume
/// setting, so it greets rather than startles.
const GAIN: f32 = 0.8;

/// Play the chime once, in the background. `volume` is the app's master
/// volume, 0..100; at 0 nothing is played.
pub fn play(audio_dir: &Path, volume: f32) {
    let path = audio_dir.join("startup.ogg");
    let gain = (volume / 100.0).clamp(0.0, 1.0) * GAIN;
    if gain <= 0.0 || !path.is_file() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("startup-sound".into())
        .spawn(move || {
            let Ok((_stream, handle)) = OutputStream::try_default() else {
                return;
            };
            let Ok(file) = File::open(&path) else { return };
            let Ok(decoder) = Decoder::new(BufReader::new(file)) else {
                return;
            };
            let Ok(sink) = Sink::try_new(&handle) else { return };
            sink.set_volume(gain);
            sink.append(decoder);
            // `_stream` must outlive playback; dropping it cuts the sound.
            sink.sleep_until_end();
        });
}

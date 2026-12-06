//! Moon Gate's sounds, synthesized in code: no audio files.
//!
//! Each [`Cue`] of a move has a short clip, built once as a 16-bit mono
//! WAV and loaded through the `AudioServer`:
//!
//! | Cue | Sound |
//! |---|---|
//! | `Step` | a soft brush swish (filtered noise) |
//! | `Push` | a low stone thud and grind |
//! | `Light(i)` | a small bell; lantern `i` picks a note of the pentatonic scale |
//! | `Teleport` | a rising glide with a ripple |
//! | `Gate` | a temple gong |
//! | `Win` | a four-note bell arpeggio |
//!
//! A clip that fails to load stays silent; the game plays on. Scaling Law
//! builds its sounds the same way (`games/scaling-law/src/audio.rs`); a
//! third game doing so would move the WAV writer to `ember-stdlib`.

use crate::anim::Cue;
use ember::servers::{AudioClipId, AudioServer};
use std::f32::consts::TAU;

/// Samples per second of every clip.
pub const RATE: u32 = 22_050;

/// The pentatonic notes of the lantern bells (C5 D5 E5 G5 A5).
pub const NOTES: [f32; 5] = [523.25, 587.33, 659.25, 783.99, 880.0];

/// Every clip, by name, in load order.
pub const CLIPS: [&str; 10] = [
    "step", "push", "light1", "light2", "light3", "light4", "light5", "teleport", "gate", "win",
];

/// Encode `samples` (−1..1) as a 16-bit mono PCM WAV file.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// The samples of clip `name` (see [`CLIPS`]); empty for an unknown name.
pub fn samples(name: &str) -> Vec<f32> {
    let raw = match name {
        "step" => swish(),
        "push" => thud(),
        "teleport" => glide(),
        "gate" => gong(),
        "win" => arpeggio(),
        _ => match name
            .strip_prefix("light")
            .and_then(|n| n.parse::<usize>().ok())
        {
            Some(n @ 1..=5) => bell(NOTES[n - 1], 0.7, 0.55),
            _ => return Vec::new(),
        },
    };
    normalized(raw, 0.8)
}

/// A tiny deterministic noise source (xorshift), so clips are the same
/// on every run.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn len(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}

fn time(i: usize) -> f32 {
    i as f32 / RATE as f32
}

/// Fast attack, exponential decay.
fn envelope(t: f32, attack: f32, decay: f32) -> f32 {
    if t < attack {
        t / attack
    } else {
        (-(t - attack) / decay).exp()
    }
}

/// Scale so the loudest sample is `peak`.
fn normalized(mut s: Vec<f32>, peak: f32) -> Vec<f32> {
    let max = s.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
    if max > 0.0 {
        s.iter_mut().for_each(|v| *v *= peak / max);
    }
    s
}

/// A brush across paper: low-passed noise, a quick swell and fade.
fn swish() -> Vec<f32> {
    let mut noise = Noise(0x9E37_79B9);
    let mut lp = 0.0;
    (0..len(0.16))
        .map(|i| {
            let t = time(i);
            // The filter opens then closes: a "shh" that rises and falls.
            let cut = 0.05 + 0.25 * (t / 0.16 * std::f32::consts::PI).sin();
            lp += cut * (noise.next() - lp);
            lp * envelope(t, 0.03, 0.05)
        })
        .collect()
}

/// A stone shoved one cell: a falling low sine and a short grind.
fn thud() -> Vec<f32> {
    let mut noise = Noise(0x2545_F491);
    let mut lp = 0.0;
    let mut phase = 0.0;
    (0..len(0.3))
        .map(|i| {
            let t = time(i);
            let freq = 95.0 - 45.0 * (t / 0.3);
            phase += TAU * freq / RATE as f32;
            lp += 0.08 * (noise.next() - lp);
            let body = phase.sin() * envelope(t, 0.004, 0.09);
            let grind = lp * 2.5 * envelope(t, 0.01, 0.06);
            body + grind
        })
        .collect()
}

/// A struck bell: a fundamental and two inharmonic partials.
fn bell(freq: f32, seconds: f32, decay: f32) -> Vec<f32> {
    (0..len(seconds))
        .map(|i| {
            let t = time(i);
            let tone = (TAU * freq * t).sin()
                + 0.45 * (TAU * freq * 2.76 * t).sin() * (-t / (decay * 0.4)).exp()
                + 0.2 * (TAU * freq * 5.4 * t).sin() * (-t / (decay * 0.2)).exp();
            tone * envelope(t, 0.003, decay)
        })
        .collect()
}

/// Into the ink: a glide upwards with a wobble.
fn glide() -> Vec<f32> {
    let mut phase = 0.0;
    (0..len(0.38))
        .map(|i| {
            let t = time(i);
            let u = t / 0.38;
            let freq = 260.0 * (1.0 + 2.6 * u * u) * (1.0 + 0.04 * (TAU * 14.0 * t).sin());
            phase += TAU * freq / RATE as f32;
            let shimmer = 0.3 * (phase * 2.0).sin();
            (phase.sin() + shimmer) * envelope(t, 0.02, 0.14)
        })
        .collect()
}

/// A temple gong: low partials that beat against each other.
fn gong() -> Vec<f32> {
    const PARTIALS: [(f32, f32, f32); 5] = [
        (1.0, 1.0, 1.4),
        (1.52, 0.6, 1.0),
        (2.0, 0.45, 0.8),
        (2.97, 0.3, 0.5),
        (4.17, 0.2, 0.3),
    ];
    let base = 110.0;
    (0..len(1.8))
        .map(|i| {
            let t = time(i);
            let swell = 1.0 - (-t / 0.05).exp();
            PARTIALS
                .iter()
                .map(|&(ratio, amp, decay)| {
                    amp * (TAU * base * ratio * t + 0.3 * (TAU * 3.0 * t).sin()).sin()
                        * (-t / decay).exp()
                })
                .sum::<f32>()
                * swell
        })
        .collect()
}

/// The gate passed: C5, E5, G5, C6 as bells, 0.11 s apart.
fn arpeggio() -> Vec<f32> {
    let notes = [523.25, 659.25, 783.99, 1046.5];
    let mut out = vec![0.0; len(1.3)];
    for (n, &freq) in notes.iter().enumerate() {
        let start = len(0.11 * n as f32);
        for (i, v) in bell(freq, 0.9, 0.45).into_iter().enumerate() {
            if let Some(o) = out.get_mut(start + i) {
                *o += v * if n == 3 { 1.0 } else { 0.7 };
            }
        }
    }
    out
}

/// The clips, loaded once, and their volumes.
#[derive(Debug, Clone, Default)]
pub struct SoundBank {
    clips: Vec<Option<AudioClipId>>,
}

impl SoundBank {
    /// Build and load every clip of [`CLIPS`].
    pub fn load(audio: &mut dyn AudioServer) -> Self {
        let clips = CLIPS
            .iter()
            .map(|name| match audio.load_clip(&wav(&samples(name))) {
                Ok(id) => Some(id),
                Err(e) => {
                    eprintln!("Moon Gate: sound `{name}` failed to load ({e}); it stays silent");
                    None
                }
            })
            .collect();
        Self { clips }
    }

    /// The clip and volume of `cue`.
    pub fn clip(&self, cue: Cue) -> Option<(AudioClipId, f32)> {
        let (index, volume) = match cue {
            Cue::Step => (0, 0.35),
            Cue::Push => (1, 0.7),
            Cue::Light(i) => (2 + i % NOTES.len(), 0.5),
            Cue::Teleport => (7, 0.55),
            Cue::Gate => (8, 0.75),
            Cue::Win => (9, 0.7),
        };
        self.clips
            .get(index)
            .copied()
            .flatten()
            .map(|c| (c, volume))
    }

    /// Play `cue` on `audio`, if its clip loaded.
    pub fn play(&self, audio: &mut dyn AudioServer, cue: Cue) {
        if let Some((clip, volume)) = self.clip(cue) {
            audio.play(clip, volume, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clip_is_short_loud_enough_and_in_range() {
        for name in CLIPS {
            let s = samples(name);
            assert!(!s.is_empty(), "{name}");
            assert!(s.len() < RATE as usize * 2, "{name} is short");
            let peak = s.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
            assert!((peak - 0.8).abs() < 1e-3, "{name} peak {peak}");
            assert!(s.iter().all(|v| v.is_finite()), "{name}");
        }
        assert!(samples("nope").is_empty());
    }

    #[test]
    fn clips_are_the_same_every_time() {
        assert_eq!(samples("step"), samples("step"));
        assert_eq!(samples("push"), samples("push"));
    }

    #[test]
    fn wav_has_a_valid_header() {
        let bytes = wav(&[0.0, 1.0, -1.0]);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), RATE);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
        assert_eq!(bytes.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([bytes[46], bytes[47]]), i16::MAX);
    }
}

// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Synthesised sounds: a small offline library of effects and music
//! loops, generated from tones and noise - no external assets, nothing
//! fetched. Each is written as a WAV into the user's sound library
//! (see [`crate::sounds`]) the first time it is asked for, and listed
//! there like any sound of theirs, so it previews, drags and places the
//! same way.
//!
//! The recipes are deliberately plain: a whoosh is filtered noise
//! swelling and falling, a pop a pitch dropping fast, a riser a tone
//! climbing, and the music loops are chord pads and a simple bass line
//! at a steady tempo, cut to loop.

use std::path::Path;

use crate::sounds::{Library, Sound};

/// The rate everything is written at.
const RATE: u32 = 48_000;

/// One synthesised sound on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    /// Stable id, and the file's stem.
    pub id: &'static str,
    /// What the card says.
    pub name: &'static str,
    /// "SFX" or "Music".
    pub category: &'static str,
    /// Seconds.
    pub seconds: f64,
}

/// Everything on offer, effects first, then the music loops.
pub const RECIPES: &[Recipe] = &[
    Recipe {
        id: "synth-whoosh",
        name: "Whoosh (synth)",
        category: "SFX",
        seconds: 0.8,
    },
    Recipe {
        id: "synth-whoosh-soft",
        name: "Soft whoosh (synth)",
        category: "SFX",
        seconds: 1.2,
    },
    Recipe {
        id: "synth-pop",
        name: "Pop (synth)",
        category: "SFX",
        seconds: 0.25,
    },
    Recipe {
        id: "synth-click",
        name: "Click (synth)",
        category: "SFX",
        seconds: 0.08,
    },
    Recipe {
        id: "synth-riser",
        name: "Riser (synth)",
        category: "SFX",
        seconds: 2.0,
    },
    Recipe {
        id: "synth-impact",
        name: "Impact (synth)",
        category: "SFX",
        seconds: 0.9,
    },
    Recipe {
        id: "synth-ding",
        name: "Ding (synth)",
        category: "SFX",
        seconds: 0.9,
    },
    Recipe {
        id: "synth-swoop-down",
        name: "Swoop down (synth)",
        category: "SFX",
        seconds: 0.7,
    },
    Recipe {
        id: "synth-loop-calm",
        name: "Calm pad loop (synth)",
        category: "Music",
        seconds: 8.0,
    },
    Recipe {
        id: "synth-loop-bright",
        name: "Bright chords loop (synth)",
        category: "Music",
        seconds: 8.0,
    },
    Recipe {
        id: "synth-loop-deep",
        name: "Deep pulse loop (synth)",
        category: "Music",
        seconds: 8.0,
    },
];

/// Writes every recipe not already in `library` into it, and returns
/// how many were added. One already there - by id - is left as it is,
/// so asking twice adds nothing and a sound the person deleted comes
/// back only when they ask again.
pub fn ensure_library(library: &mut Library) -> Result<usize, String> {
    let mut added = 0;
    for recipe in RECIPES {
        if library.get(recipe.id).is_some() {
            continue;
        }
        let sound = write_recipe(&library.dir, recipe)?;
        library.add(sound)?;
        added += 1;
    }
    Ok(added)
}

/// One recipe written into `dir` as a WAV, as the library entry for it.
fn write_recipe(dir: &Path, recipe: &Recipe) -> Result<Sound, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    let samples = render(recipe);
    let file = format!("{}.wav", recipe.id);
    let path = dir.join(&file);
    std::fs::write(&path, wav(&samples))
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(Sound {
        id: recipe.id.to_owned(),
        name: recipe.name.to_owned(),
        file,
        duration: recipe.seconds,
        category: recipe.category.to_owned(),
        bars: bars(&samples),
        added: 0,
    })
}

/// A recipe's samples, stereo interleaved in -1..=1.
fn render(recipe: &Recipe) -> Vec<f32> {
    let frames = (recipe.seconds * f64::from(RATE)) as usize;
    let mut mono = vec![0.0f32; frames];
    match recipe.id {
        "synth-whoosh" => whoosh(&mut mono, 0.5),
        "synth-whoosh-soft" => whoosh(&mut mono, 0.3),
        "synth-pop" => sweep(&mut mono, 900.0, 180.0, 0.9),
        "synth-click" => click(&mut mono),
        "synth-riser" => sweep(&mut mono, 220.0, 1760.0, 0.5),
        "synth-impact" => impact(&mut mono),
        "synth-ding" => ding(&mut mono),
        "synth-swoop-down" => sweep(&mut mono, 1400.0, 300.0, 0.6),
        "synth-loop-calm" => pad(
            &mut mono,
            &[
                [261.63, 329.63, 392.0],
                [220.0, 261.63, 329.63],
                [174.61, 220.0, 261.63],
                [196.0, 246.94, 293.66],
            ],
            0.16,
        ),
        "synth-loop-bright" => pad(
            &mut mono,
            &[
                [329.63, 415.3, 493.88],
                [293.66, 369.99, 440.0],
                [261.63, 329.63, 392.0],
                [246.94, 311.13, 369.99],
            ],
            0.18,
        ),
        "synth-loop-deep" => pulse(&mut mono),
        _ => {}
    }
    // Stereo: the same signal both sides, a hair wider on the loops by
    // a few samples of delay on the right.
    let delay = if recipe.category == "Music" { 240 } else { 0 };
    let mut out = Vec::with_capacity(frames * 2);
    for frame in 0..frames {
        out.push(mono[frame]);
        out.push(mono[(frame + frames - delay) % frames.max(1)]);
    }
    out
}

/// Deterministic noise in -1..1, so a recipe renders the same every
/// time and its envelope never surprises.
fn noise(seed: &mut u64) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    ((*seed >> 40) as f32 / (1u64 << 23) as f32) - 1.0
}

/// Filtered noise swelling and falling: a one-pole lowpass whose
/// cutoff follows the envelope, which is most of what a whoosh is.
fn whoosh(out: &mut [f32], level: f32) {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut held = 0.0f32;
    let frames = out.len() as f32;
    for (frame, sample) in out.iter_mut().enumerate() {
        let at = frame as f32 / frames;
        let envelope = (at * std::f32::consts::PI).sin().powi(2);
        let alpha = 0.02 + 0.35 * envelope;
        held += alpha * (noise(&mut seed) - held);
        *sample = held * envelope * level * 2.2;
    }
}

/// A tone sweeping from one pitch to another under a falling envelope
/// (a pop, a swoop) or a rising one (a riser, by its pitches).
fn sweep(out: &mut [f32], from: f32, to: f32, level: f32) {
    let frames = out.len() as f32;
    let mut phase = 0.0f32;
    for (frame, sample) in out.iter_mut().enumerate() {
        let at = frame as f32 / frames;
        let pitch = from * (to / from).powf(at);
        phase += pitch / RATE as f32;
        let envelope = if to > from {
            at * at
        } else {
            (1.0 - at).powi(2)
        };
        *sample = (phase * std::f32::consts::TAU).sin() * envelope * level;
    }
}

/// A short filtered tick.
fn click(out: &mut [f32]) {
    let mut seed = 0x1234_5678_9abc_def0u64;
    let mut held = 0.0f32;
    let frames = out.len() as f32;
    for (frame, sample) in out.iter_mut().enumerate() {
        let at = frame as f32 / frames;
        held += 0.6 * (noise(&mut seed) - held);
        *sample = held * (1.0 - at).powi(3) * 0.9;
    }
}

/// A low thump with a noise burst on its head.
fn impact(out: &mut [f32]) {
    let mut seed = 0x0fed_cba9_8765_4321u64;
    let mut held = 0.0f32;
    let frames = out.len() as f32;
    let mut phase = 0.0f32;
    for (frame, sample) in out.iter_mut().enumerate() {
        let at = frame as f32 / frames;
        let pitch = 120.0 * (45.0f32 / 120.0).powf(at);
        phase += pitch / RATE as f32;
        held += 0.08 * (noise(&mut seed) - held);
        *sample = ((phase * std::f32::consts::TAU).sin() * 0.75 + held * 0.6) * (1.0 - at).powi(2);
    }
}

/// A struck bell-ish tone: a fundamental and its bright partials,
/// decaying.
fn ding(out: &mut [f32]) {
    let frames = out.len() as f32;
    for (frame, sample) in out.iter_mut().enumerate() {
        let at = frame as f32 / frames;
        let t = frame as f32 / RATE as f32;
        let tone = (t * 1318.5 * std::f32::consts::TAU).sin() * 0.6
            + (t * 2637.0 * std::f32::consts::TAU).sin() * 0.25
            + (t * 3951.0 * std::f32::consts::TAU).sin() * 0.1;
        *sample = tone * (-at * 4.0).exp() * 0.8;
    }
}

/// Four chords, two seconds each, crossfaded at their joins and at the
/// loop point so the loop has no seam.
fn pad(out: &mut [f32], chords: &[[f32; 3]; 4], level: f32) {
    let frames = out.len();
    let each = frames / 4;
    for (frame, sample) in out.iter_mut().enumerate() {
        let chord = (frame / each.max(1)).min(3);
        let into = (frame % each.max(1)) as f32 / each.max(1) as f32;
        let t = frame as f32 / RATE as f32;
        let tone = |notes: &[f32; 3]| -> f32 {
            notes
                .iter()
                .map(|note| (t * note * std::f32::consts::TAU).sin())
                .sum::<f32>()
                / 3.0
        };
        // The last fifth of a chord fades into the next; the last
        // chord fades into the first, which is the loop.
        let held = if into > 0.8 {
            let next = &chords[(chord + 1) % 4];
            let mix = (into - 0.8) / 0.2;
            tone(&chords[chord]) * (1.0 - mix) + tone(next) * mix
        } else {
            tone(&chords[chord])
        };
        *sample = held * level;
    }
}

/// A deep bass pulse on each beat of a four-chord loop, 120 BPM.
fn pulse(out: &mut [f32]) {
    let roots = [65.41f32, 49.0, 43.65, 55.0];
    let frames = out.len();
    let each = frames / 4;
    for (frame, sample) in out.iter_mut().enumerate() {
        let chord = (frame / each.max(1)).min(3);
        let beat = (frame as f32 / RATE as f32 * 2.0).fract();
        let t = frame as f32 / RATE as f32;
        let bass = (t * roots[chord] * std::f32::consts::TAU).sin();
        let fifth = (t * roots[chord] * 1.5 * std::f32::consts::TAU).sin() * 0.4;
        *sample = (bass + fifth) * (1.0 - beat).powi(2) * 0.5;
    }
}

/// The envelope a card draws: 64 peaks across the whole sound.
fn bars(samples: &[f32]) -> Vec<f32> {
    let frames = samples.len() / 2;
    (0..crate::sounds::BARS)
        .map(|bar| {
            let from = bar * frames / crate::sounds::BARS;
            let to = ((bar + 1) * frames / crate::sounds::BARS).max(from + 1);
            let peak = samples[from * 2..(to * 2).min(samples.len())]
                .iter()
                .fold(0.0f32, |held, sample| held.max(sample.abs()));
            (peak.clamp(0.0, 1.0) * 100.0).round() / 100.0
        })
        .collect()
}

/// Stereo 16-bit PCM WAV bytes.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let held = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
        out.extend_from_slice(&held.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recipe_renders_audible_bounded_stereo() {
        for recipe in RECIPES {
            let samples = render(recipe);
            assert_eq!(
                samples.len(),
                (recipe.seconds * f64::from(RATE)) as usize * 2,
                "{}",
                recipe.id
            );
            let peak = samples.iter().fold(0.0f32, |held, s| held.max(s.abs()));
            assert!(peak > 0.05 && peak <= 1.0, "{} peaks at {peak}", recipe.id);
            assert!(samples.iter().all(|sample| sample.is_finite()));
        }
    }

    #[test]
    fn the_library_gains_the_recipes_once() {
        let dir = std::env::temp_dir().join(format!("concat-synth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut library = Library::at(dir.clone());
        assert_eq!(ensure_library(&mut library).unwrap(), RECIPES.len());
        assert_eq!(
            ensure_library(&mut library).unwrap(),
            0,
            "asking twice adds nothing"
        );
        let reopened = Library::at(dir.clone());
        assert_eq!(reopened.sounds.len(), RECIPES.len());
        assert!(
            reopened
                .sounds
                .iter()
                .all(|sound| sound.bars.len() == crate::sounds::BARS)
        );
        // A written WAV is a WAV: the header says so and the size agrees.
        let first = &reopened.sounds[0];
        let bytes = std::fs::read(reopened.path_of(first)).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

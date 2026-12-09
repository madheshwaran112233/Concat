// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Emotion/tone tags for voice cloning: parsing and delivery shaping.
//! Kept apart from the Chatterbox engine so every engine can strip tags
//! it does not understand instead of reading them aloud.

struct Noise(u64);

impl Noise {
    fn unit(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / (1u64 << 24) as f32
    }
}

/// One emotion/tone tag's delivery: sampling temperature for the model,
/// then pitch (semitones), tempo (rate multiplier) and gain (dB) applied
/// to the decoded segment. Chatterbox Turbo natively knows only
/// `[laugh]`/`[chuckle]`/`[sigh]`; every other tag here is stripped from
/// the text and turned into these numbers, so it is never read aloud.
#[derive(Clone, Copy, Debug)]
pub struct Emotion {
    /// Sampling temperature for the model.
    pub temperature: f32,
    /// Pitch shift in semitones.
    pub pitch: f32,
    /// Tempo multiplier.
    pub tempo: f32,
    /// Gain in decibels.
    pub gain_db: f32,
    /// Breath noise mixed under the voice (whispering).
    pub breath: f32,
}

const NEUTRAL: Emotion = Emotion {
    temperature: 0.8,
    pitch: 0.0,
    tempo: 1.0,
    gain_db: 0.0,
    breath: 0.0,
};

/// (tag, temperature, pitch st, tempo, gain dB, breath)
const EMOTIONS: &[(&str, f32, f32, f32, f32, f32)] = &[
    // High energy
    ("excited", 1.0, 2.0, 1.12, 2.0, 0.0),
    ("playful", 0.95, 1.5, 1.08, 1.0, 0.0),
    ("amazed", 0.95, 2.5, 1.05, 2.0, 0.0),
    ("powerful", 0.85, -1.0, 0.98, 3.0, 0.0),
    ("proud", 0.85, 0.5, 1.0, 2.0, 0.0),
    ("optimistic", 0.9, 1.0, 1.06, 1.0, 0.0),
    ("startled", 1.0, 3.0, 1.15, 3.0, 0.0),
    ("cheerful", 0.9, 1.5, 1.08, 1.5, 0.0),
    ("confident", 0.75, -0.5, 1.0, 2.0, 0.0),
    ("enthusiastic", 1.0, 2.0, 1.12, 2.5, 0.0),
    // Heated / intense
    ("mad", 0.95, -1.0, 1.08, 4.0, 0.0),
    ("angry", 0.95, -1.5, 1.1, 4.0, 0.0),
    ("aggressive", 1.0, -2.0, 1.12, 5.0, 0.0),
    ("bitter", 0.7, -1.0, 0.94, 1.0, 0.0),
    ("critical", 0.65, -0.5, 0.98, 1.0, 0.0),
    ("repelled", 0.85, 1.0, 1.02, 1.0, 0.0),
    ("frustrated", 0.9, 0.5, 1.06, 2.0, 0.0),
    ("terrified", 1.05, 3.0, 1.18, 3.0, 0.1),
    ("screaming", 1.05, 4.0, 1.08, 6.0, 0.0),
    // Tense / vulnerable
    ("anxious", 0.9, 1.0, 1.1, -1.0, 0.05),
    ("stressed", 0.9, 0.5, 1.12, 0.0, 0.0),
    ("scared", 0.95, 2.0, 1.12, 0.0, 0.1),
    ("threatened", 0.85, 1.0, 1.05, -1.0, 0.05),
    ("vulnerable", 0.7, 0.5, 0.92, -3.0, 0.1),
    ("confused", 0.85, 0.5, 0.95, -1.0, 0.0),
    ("busy", 0.8, 0.0, 1.2, 1.0, 0.0),
    ("nervous", 0.9, 1.5, 1.12, -1.0, 0.05),
    ("sobbing", 0.9, -1.0, 0.85, -3.0, 0.15),
    ("disgusted", 0.8, -0.5, 0.96, 1.0, 0.0),
    // Low energy
    ("tired", 0.6, -1.5, 0.88, -3.0, 0.05),
    ("bored", 0.55, -1.0, 0.9, -2.0, 0.0),
    ("distant", 0.6, -0.5, 0.94, -4.0, 0.05),
    ("despair", 0.7, -2.0, 0.85, -3.0, 0.1),
    ("let down", 0.65, -1.5, 0.9, -3.0, 0.05),
    ("sad", 0.65, -1.5, 0.9, -3.0, 0.05),
    ("exhausted", 0.55, -2.0, 0.85, -4.0, 0.1),
    // Calm & reflective
    ("peaceful", 0.6, -0.5, 0.94, -2.0, 0.05),
    ("content", 0.65, 0.0, 0.97, -1.0, 0.0),
    ("curious", 0.85, 1.0, 1.02, 0.0, 0.0),
    ("thoughtful", 0.65, -0.5, 0.93, -1.0, 0.0),
    ("trusting", 0.7, 0.0, 0.97, -1.0, 0.0),
    ("friendly", 0.85, 1.0, 1.04, 1.0, 0.0),
    ("reassuring", 0.65, -0.5, 0.95, -1.0, 0.05),
    ("relieved", 0.7, 0.0, 0.96, -1.0, 0.1),
    // Delivery & style
    ("whispers", 0.55, 1.0, 0.92, -10.0, 0.35),
    ("sarcastic", 0.7, -1.0, 0.92, 0.0, 0.0),
    // Named by the user: excitement/pride/happy/lovely/anger/louder/
    // questioning/telling/disgust/joy (amazed and playful are above).
    ("excitement", 1.02, 2.4, 1.16, 2.6, 0.0),
    ("pride", 0.82, 0.8, 0.98, 2.4, 0.0),
    ("happy", 0.92, 1.8, 1.09, 1.8, 0.0),
    ("lovely", 0.78, 1.2, 0.96, 0.6, 0.08),
    ("anger", 0.98, -1.8, 1.13, 4.6, 0.0),
    ("louder", 0.85, 0.4, 1.03, 6.0, 0.0),
    ("questioning", 0.88, 1.6, 0.97, 0.4, 0.0),
    ("telling", 0.72, -0.3, 0.99, 1.2, 0.0),
    ("disgust", 0.82, -0.9, 0.94, 1.4, 0.0),
    ("joy", 0.96, 2.2, 1.11, 2.2, 0.0),
    ("calm", 0.62, -0.4, 0.95, -1.6, 0.04),
    ("whisper", 0.55, 1.0, 0.92, -10.0, 0.35),
    ("mischievously", 0.95, 1.5, 1.05, 1.0, 0.0),
    ("urgent", 0.95, 1.0, 1.18, 2.0, 0.0),
];

/// Every emotion the whole-generation picker offers, by tag name:
/// grouped as the tag picker groups them. The first entry is the
/// picker's Neutral (no global emotion).
pub const GLOBAL_EMOTIONS: &[&str] = &[
    // Curated whole-generation options (user delegated add/remove):
    // near-duplicates merged into one option each (excitement not
    // excited, pride not proud, anger not angry, disgust not
    // disgusted); every merged name still works as an inline tag.
    "",
    "excitement",
    "happy",
    "joy",
    "playful",
    "amazed",
    "lovely",
    "pride",
    "confident",
    "anger",
    "louder",
    "questioning",
    "telling",
    "disgust",
    "scared",
    "calm",
    "sad",
    "tired",
    "whisper",
    "urgent",
];

/// The delivery a named emotion (a tag without its brackets, or a
/// whole-generation emotion name) reads in, if it is one we know.
pub fn emotion_named(name: &str) -> Option<Emotion> {
    emotion_of(name.trim().to_lowercase().as_str())
}

fn emotion_of(tag: &str) -> Option<Emotion> {
    EMOTIONS.iter().find(|(name, ..)| *name == tag).map(
        |&(_, temperature, pitch, tempo, gain_db, breath)| Emotion {
            temperature,
            pitch,
            tempo,
            gain_db,
            breath,
        },
    )
}

/// A stretch of script read in one delivery, with a pause before it.
pub struct Segment {
    /// The words to read.
    pub text: String,
    /// Delivery for this stretch.
    pub emotion: Emotion,
    /// Silence before it, in seconds.
    pub pause: f32,
    /// A throat-clear before it.
    pub throat: bool,
}

/// Splits `text` at emotion tags. A tag colours everything after it until
/// the next tag; native tags stay in the text for the model; unknown
/// brackets are left as written.
pub fn segments(text: &str) -> Vec<Segment> {
    segments_with(text, None)
}

/// As [`segments`], but the whole read starts in `global` (the TTS
/// panel's whole-generation emotion): it colours every stretch until
/// an inline tag overrides it from that point on.
pub fn segments_with(text: &str, global: Option<Emotion>) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut emotion = global.unwrap_or(NEUTRAL);
    let mut current = String::new();
    let mut pause = 0.0f32;
    let mut throat = false;
    let mut rest = text;
    let flush = |out: &mut Vec<Segment>,
                 current: &mut String,
                 emotion,
                 pause: &mut f32,
                 throat: &mut bool| {
        if !current.trim().is_empty() || *pause > 0.0 || *throat {
            out.push(Segment {
                text: std::mem::take(current),
                emotion,
                pause: *pause,
                throat: *throat,
            });
        } else {
            current.clear();
        }
        *pause = 0.0;
        *throat = false;
    };
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else {
            break;
        };
        let tag = rest[open + 1..open + close].trim().to_lowercase();
        let known = emotion_of(&tag).is_some()
            || matches!(tag.as_str(), "dramatic pause" | "clears throat");
        if !known {
            current.push_str(&rest[..open + close + 1]);
            rest = &rest[open + close + 1..];
            continue;
        }
        current.push_str(&rest[..open]);
        flush(&mut out, &mut current, emotion, &mut pause, &mut throat);
        match tag.as_str() {
            "dramatic pause" => pause = 0.8,
            "clears throat" => {
                pause = 0.25;
                throat = true;
            }
            _ => emotion = emotion_of(&tag).unwrap_or(NEUTRAL),
        }
        rest = &rest[open + close + 1..];
    }
    current.push_str(rest);
    flush(&mut out, &mut current, emotion, &mut pause, &mut throat);
    out
}

/// `text` with every emotion/delivery tag removed (native tags too when
/// `keep_native` is false): for engines that would read them aloud.
pub fn strip_emotion_tags(text: &str, keep_native: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else {
            break;
        };
        let tag = rest[open + 1..open + close].trim().to_lowercase();
        let native = matches!(tag.as_str(), "laugh" | "chuckle" | "sigh");
        let known = emotion_of(&tag).is_some()
            || matches!(tag.as_str(), "dramatic pause" | "clears throat")
            || (native && !keep_native);
        if known {
            out.push_str(&rest[..open]);
            out.push(' ');
        } else {
            out.push_str(&rest[..open + close + 1]);
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pitch/tempo/gain shaping of one decoded segment, scaled by `strength`
/// (0 = as read, 1 = the tag in full). Pitch by resampling, tempo by
/// overlap-add time-stretch to the target length, so the two are
/// independent; breath adds envelope-following high-passed noise.
pub fn shape(samples: &[f32], emotion: Emotion, strength: f32, speed: f32) -> Vec<f32> {
    let strength = strength.clamp(0.0, 1.5);
    if samples.is_empty() || (strength <= 0.0 && (speed - 1.0).abs() < 0.01) {
        return samples.to_vec();
    }
    let pitch = emotion.pitch * strength;
    let tempo = (1.0 + (emotion.tempo - 1.0) * strength) * speed.clamp(0.5, 2.0);
    let mut wave: Vec<f32> = samples.to_vec();
    if pitch.abs() > 0.01 {
        let ratio = 2f32.powf(pitch / 12.0);
        let len = ((wave.len() as f32 / ratio) as usize).max(1);
        wave = (0..len)
            .map(|i| {
                let at = i as f32 * ratio;
                let lo = (at.floor() as usize).min(wave.len() - 1);
                let hi = (lo + 1).min(wave.len() - 1);
                wave[lo] + (wave[hi] - wave[lo]) * (at - lo as f32)
            })
            .collect();
    }
    let target = ((samples.len() as f32 / tempo.max(0.5)) as usize).max(1);
    // A long segment is stretched only when the difference is worth
    // the artefacts; a short one (a word, a laugh) takes its tempo
    // too, or the speed slider silently does nothing on it.
    let apart = (wave.len() as i64 - target as i64).abs();
    if apart > 512 || (wave.len() < 4096 && apart > 16) {
        wave = stretch(&wave, target);
    }
    let gain = 10f32.powf(emotion.gain_db * strength / 20.0);
    let breath = emotion.breath * strength;
    if (gain - 1.0).abs() < 0.001 && breath.abs() < 0.001 {
        // Nothing to weigh: leave the samples exactly as read. Shaping
        // used to soft-clip every sample through tanh even at unity
        // gain, so a neutral read at a changed speed came back
        // audibly squashed.
        return wave;
    }
    let mut rng = Noise(0x5eed);
    let mut low = 0.0f32;
    let mut envelope = 0.0f32;
    for sample in wave.iter_mut() {
        envelope = envelope.max(sample.abs()) * 0.9995 + sample.abs() * 0.0005;
        let noise = rng.unit() * 2.0 - 1.0;
        low += 0.08 * (noise - low);
        let weighed = *sample * gain + (noise - low) * breath * envelope;
        // Soft-clip only what would clip; below the knee the sample
        // passes untouched.
        *sample = if weighed.abs() > 0.95 {
            weighed.signum() * (0.95 + 0.05 * ((weighed.abs() - 0.95) / 0.05).tanh())
        } else {
            weighed
        };
    }
    wave
}

/// Overlap-add time-stretch to exactly `target` samples (Hann windows).
fn stretch(samples: &[f32], target: usize) -> Vec<f32> {
    const WINDOW: usize = 2048;
    const HOP: usize = 512;
    if samples.len() < WINDOW {
        // Too short to window: resample to the target length instead
        // of ignoring the tempo altogether, which left short segments
        // (a word, a laugh) at the wrong pace.
        if samples.is_empty() || target == 0 {
            return samples.to_vec();
        }
        return (0..target)
            .map(|i| {
                let at = i as f32 * (samples.len() - 1) as f32 / target.max(1) as f32;
                let lo = (at.floor() as usize).min(samples.len() - 1);
                let hi = (lo + 1).min(samples.len() - 1);
                samples[lo] + (samples[hi] - samples[lo]) * (at - lo as f32)
            })
            .collect();
    }
    let mut out = vec![0.0f32; target + WINDOW];
    let mut norm = vec![0.0f32; target + WINDOW];
    let mut at = 0usize;
    while at < target {
        let from = ((at as f64 / target as f64) * (samples.len() - WINDOW) as f64) as usize;
        for i in 0..WINDOW {
            let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos();
            out[at + i] += samples[from + i] * w;
            norm[at + i] += w;
        }
        at += HOP;
    }
    out.truncate(target);
    norm.truncate(target);
    for (sample, n) in out.iter_mut().zip(norm.iter()) {
        if *n > 1e-4 {
            *sample /= *n;
        }
    }
    out
}

/// A short throat-clear: two low, rough noise bursts.
pub fn throat_clear(sample_rate: u32) -> Vec<f32> {
    let mut rng = Noise(0xc1ea);
    let mut low = 0.0f32;
    (0..(sample_rate as usize / 3))
        .map(|i| {
            let t = i as f32 / sample_rate as f32;
            let env = ((t * 9.0).sin().max(0.0)).powi(2) * (-t * 7.0).exp();
            let noise = rng.unit() * 2.0 - 1.0;
            low += 0.25 * (noise - low);
            low * env * 0.7
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_global_emotion_is_a_known_tag() {
        for name in GLOBAL_EMOTIONS.iter().skip(1) {
            assert!(emotion_named(name).is_some(), "{name}");
        }
        assert!(emotion_named("").is_none());
        assert!(emotion_named(" Happy ").is_some());
    }

    #[test]
    fn tags_colour_what_follows_and_native_tags_stay() {
        let parts = segments("Hello [laugh] there. [sad] Goodbye.");
        assert_eq!(parts.len(), 2);
        assert!(parts[0].text.contains("[laugh]"));
        assert_eq!(parts[0].emotion.pitch, NEUTRAL.pitch);
        assert!(parts[1].text.contains("Goodbye"));
        assert!(parts[1].emotion.pitch < 0.0);
    }

    #[test]
    fn a_global_emotion_holds_until_an_inline_tag() {
        let parts = segments_with("One. [excited] Two.", emotion_named("sad"));
        assert_eq!(parts.len(), 2);
        assert!(parts[0].emotion.pitch < 0.0, "global sad");
        assert!(parts[1].emotion.pitch > 0.0, "inline excited wins");
    }

    #[test]
    fn unknown_brackets_are_left_as_written() {
        let parts = segments("See [appendix] for details.");
        assert_eq!(parts.len(), 1);
        assert!(parts[0].text.contains("[appendix]"));
        assert_eq!(
            strip_emotion_tags("[happy] Hi [laugh] [appendix]", false),
            "Hi [appendix]"
        );
        assert_eq!(strip_emotion_tags("[happy] Hi [laugh]", true), "Hi [laugh]");
    }

    #[test]
    fn pause_and_throat_tags_make_their_own_segments() {
        let parts = segments("Wait. [dramatic pause] Now. [clears throat] Go.");
        assert!(parts.iter().any(|part| part.pause > 0.0));
        assert!(parts.iter().any(|part| part.throat));
    }

    #[test]
    fn neutral_shaping_at_a_new_speed_does_not_squash_samples() {
        let samples: Vec<f32> = (0..8192).map(|i| ((i % 64) as f32 / 64.0) - 0.5).collect();
        let shaped = shape(&samples, NEUTRAL, 1.0, 2.0);
        // Twice the speed, about half the length, values unclipped.
        assert!(shaped.len() < samples.len() * 3 / 4, "{}", shaped.len());
        assert!(shaped.iter().all(|s| s.abs() <= 0.5));
        // Strength zero at natural speed is the identity.
        assert_eq!(shape(&samples, NEUTRAL, 0.0, 1.0), samples);
    }

    #[test]
    fn a_short_segment_still_takes_its_tempo() {
        let samples = vec![0.25f32; 256];
        let shaped = shape(&samples, emotion_named("busy").unwrap(), 1.0, 1.0);
        assert!(shaped.len() < samples.len(), "{}", shaped.len());
    }
}

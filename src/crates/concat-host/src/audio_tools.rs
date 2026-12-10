// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! The arithmetic behind the audio tools: ducking keys, filler words,
//! balancing levels and the platforms' loudness targets. Pure functions
//! over seconds and gains; the window turns them into commands, so what
//! is decided here is only the shape of an edit, never the edit itself.

/// A stretch of timeline, `[start, end)` in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// Where it starts.
    pub start: f64,
    /// Where it ends, after `start`.
    pub end: f64,
}

impl Span {
    /// A span, or `None` for one that is empty or not a number.
    pub fn new(start: f64, end: f64) -> Option<Span> {
        (start.is_finite() && end.is_finite() && end > start).then_some(Span { start, end })
    }

    /// How long it is.
    pub fn len(&self) -> f64 {
        self.end - self.start
    }

    /// Whether it is empty.
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// Spans in order, merged where they overlap or come within `gap`
/// seconds of each other.
pub fn merged(spans: &[Span], gap: f64) -> Vec<Span> {
    let mut held: Vec<Span> = spans
        .iter()
        .copied()
        .filter(|span| !span.is_empty())
        .collect();
    held.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut out: Vec<Span> = Vec::new();
    for span in held {
        match out.last_mut() {
            Some(last) if span.start <= last.end + gap.max(0.0) => {
                last.end = last.end.max(span.end);
            }
            _ => out.push(span),
        }
    }
    out
}

/// How far ducking lowers the music, in decibels.
pub const DUCK_DB: f64 = -12.0;
/// How long a duck takes to fall and to come back, in seconds.
pub const DUCK_RAMP: f64 = 0.25;

/// The volume keys that duck a clip under `voice`: `(at, gain)` pairs on
/// the timeline, `base` everywhere but `DUCK_DB` under it while a voice
/// span runs, ramping over [`DUCK_RAMP`] at each edge. Voice spans a
/// ramp apart are one dip, so the music does not pump between words.
/// Only the part of each span over `[from, to)` counts; a span already
/// running at `from` starts ducked, with no ramp in from a level nobody
/// heard. Empty when no voice runs over the clip.
pub fn duck_keys(voice: &[Span], from: f64, to: f64, base: f64) -> Vec<(f64, f64)> {
    if !(from.is_finite() && to.is_finite() && to > from) || base <= 0.0 {
        return Vec::new();
    }
    let ducked = base * 10f64.powf(DUCK_DB / 20.0);
    let spans: Vec<Span> = merged(voice, DUCK_RAMP * 2.0)
        .into_iter()
        .filter_map(|span| Span::new(span.start.max(from), span.end.min(to)))
        .collect();
    if spans.is_empty() {
        return Vec::new();
    }
    let mut keys: Vec<(f64, f64)> = Vec::new();
    let mut put = |at: f64, gain: f64| {
        let at = at.clamp(from, to);
        match keys.last_mut() {
            // Two keys at one instant: the later word wins, so a ramp
            // squeezed against an edge lands on the level it aimed at.
            Some(last) if (last.0 - at).abs() < 1e-9 => last.1 = gain,
            _ => keys.push((at, gain)),
        }
    };
    put(from, if spans[0].start <= from { ducked } else { base });
    for span in &spans {
        if span.start > from {
            put((span.start - DUCK_RAMP).max(from), base);
            put(span.start, ducked);
        }
        if span.end < to {
            put(span.end, ducked);
            put((span.end + DUCK_RAMP).min(to), base);
        }
    }
    put(
        to,
        if spans.last().is_some_and(|span| span.end >= to) {
            ducked
        } else {
            base
        },
    );
    keys
}

/// The words taken out as filler, lowercased and bare of punctuation.
pub const FILLER_WORDS: &[&str] = &["um", "uh", "er", "erm", "uhm", "umm", "uhh", "hmm", "mm"];

/// Whether a transcribed word is filler: `Um,`, `uh…` and `ER` are;
/// `umbrella` and `her` are not.
pub fn is_filler(word: &str) -> bool {
    let bare: String = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    FILLER_WORDS.contains(&bare.as_str())
}

/// The spans of the filler words among `words` - each word's text and
/// when it is said, on the timeline - with `padding` seconds kept at
/// each end of a cut so it does not clip its neighbours. A filler
/// longer than two seconds is left: that is a held note or a mistake in
/// the transcript, not an um.
pub fn filler_spans(words: &[(String, f64, f64)], padding: f64) -> Vec<Span> {
    let spans: Vec<Span> = words
        .iter()
        .filter(|(word, _, _)| is_filler(word))
        .filter_map(|(_, start, end)| Span::new(*start, *end))
        .filter(|span| span.len() <= 2.0)
        .filter_map(|span| Span::new(span.start + padding.max(0.0), span.end - padding.max(0.0)))
        .collect();
    merged(&spans, 0.0)
}

/// The gain that brings a clip measured at `level_db` to `target_db`,
/// held to a sane reach so a silent clip is not amplified into noise:
/// at most +18 dB up, at most -24 dB down, and a clip with no measured
/// level (silence, or nothing read yet) keeps unity.
pub fn balance_gain(level_db: Option<f64>, target_db: f64) -> f64 {
    let Some(level) = level_db.filter(|level| level.is_finite()) else {
        return 1.0;
    };
    let change = (target_db - level).clamp(-24.0, 18.0);
    10f64.powf(change / 20.0)
}

/// The level auto-balance aims every clip at: loud enough to sit with
/// speech recorded near the top, short of clipping.
pub const BALANCE_TARGET_DB: f64 = -16.0;

/// A platform's loudness target, in LUFS integrated. All three sit at
/// -14 today; they are named apart because they need not stay so, and
/// because a person looks for the platform's name, not the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoudnessPreset {
    /// YouTube.
    YouTube,
    /// Instagram.
    Instagram,
    /// TikTok.
    TikTok,
}

impl LoudnessPreset {
    /// Every preset, as the menus list them.
    pub const ALL: [LoudnessPreset; 3] = [
        LoudnessPreset::YouTube,
        LoudnessPreset::Instagram,
        LoudnessPreset::TikTok,
    ];

    /// The integrated loudness it normalises to, LUFS.
    pub fn target_lufs(self) -> f64 {
        match self {
            LoudnessPreset::YouTube | LoudnessPreset::Instagram | LoudnessPreset::TikTok => -14.0,
        }
    }

    /// The audio package that does it.
    pub fn package(self) -> &'static str {
        match self {
            LoudnessPreset::YouTube => "concat.loudness-youtube",
            LoudnessPreset::Instagram => "concat.loudness-instagram",
            LoudnessPreset::TikTok => "concat.loudness-tiktok",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: f64, end: f64) -> Span {
        Span::new(start, end).expect("a span")
    }

    #[test]
    fn ducking_dips_under_voice_and_ramps_back() {
        let keys = duck_keys(&[span(2.0, 4.0)], 0.0, 6.0, 1.0);
        let ducked = 10f64.powf(-12.0 / 20.0);
        assert_eq!(keys.len(), 6, "{keys:?}");
        assert_eq!(keys[0], (0.0, 1.0));
        assert_eq!(keys[1], (1.75, 1.0));
        assert!((keys[2].0 - 2.0).abs() < 1e-9 && (keys[2].1 - ducked).abs() < 1e-9);
        assert!((keys[3].0 - 4.0).abs() < 1e-9 && (keys[3].1 - ducked).abs() < 1e-9);
        assert_eq!(keys[4], (4.25, 1.0));
        assert_eq!(keys[5], (6.0, 1.0));
    }

    #[test]
    fn ducking_merges_close_voice_and_starts_ducked_mid_span() {
        // Two spans a breath apart are one dip.
        let keys = duck_keys(&[span(1.0, 2.0), span(2.3, 3.0)], 0.0, 5.0, 0.8);
        assert_eq!(
            keys.iter().filter(|(_, gain)| *gain < 0.8).count(),
            2,
            "{keys:?}"
        );
        // Voice already running when the music starts: ducked at once.
        let keys = duck_keys(&[span(0.0, 3.0)], 1.0, 5.0, 1.0);
        assert!(keys[0].1 < 1.0, "{keys:?}");
        // No voice over the clip, no keys.
        assert!(duck_keys(&[span(10.0, 11.0)], 0.0, 5.0, 1.0).is_empty());
        assert!(duck_keys(&[], 0.0, 5.0, 1.0).is_empty());
    }

    #[test]
    fn filler_words_are_recognised_bare_of_punctuation_and_case() {
        for word in ["um", "Um,", "uh…", "ER", " erm ", "hmm"] {
            assert!(is_filler(word), "{word}");
        }
        for word in ["umbrella", "her", "summer", ""] {
            assert!(!is_filler(word), "{word}");
        }
    }

    #[test]
    fn filler_spans_keep_padding_and_skip_the_implausible() {
        let words = vec![
            ("hello".to_owned(), 0.0, 0.5),
            ("um".to_owned(), 0.6, 1.0),
            ("uh".to_owned(), 2.0, 5.0),
            ("world".to_owned(), 5.1, 5.6),
        ];
        let spans = filler_spans(&words, 0.05);
        assert_eq!(spans.len(), 1, "{spans:?}");
        assert!((spans[0].start - 0.65).abs() < 1e-9);
        assert!((spans[0].end - 0.95).abs() < 1e-9);
    }

    #[test]
    fn balancing_aims_at_the_target_within_a_sane_reach() {
        assert!((balance_gain(Some(-16.0), BALANCE_TARGET_DB) - 1.0).abs() < 1e-9);
        assert!(balance_gain(Some(-26.0), BALANCE_TARGET_DB) > 3.0);
        // A whisper is lifted by the cap, not by the whole distance.
        let capped = balance_gain(Some(-60.0), BALANCE_TARGET_DB);
        assert!((capped - 10f64.powf(18.0 / 20.0)).abs() < 1e-9);
        assert_eq!(balance_gain(None, BALANCE_TARGET_DB), 1.0);
        assert_eq!(
            balance_gain(Some(f64::NEG_INFINITY), BALANCE_TARGET_DB),
            1.0
        );
    }

    #[test]
    fn the_platforms_all_aim_at_minus_fourteen() {
        for preset in LoudnessPreset::ALL {
            assert_eq!(preset.target_lufs(), -14.0);
            assert!(preset.package().starts_with("concat.loudness-"));
        }
    }
}

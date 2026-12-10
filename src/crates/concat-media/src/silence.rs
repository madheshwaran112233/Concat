// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Silence detection over waveform peaks: the stretches quiet enough,
//! for long enough, to take out.
//!
//! The input is the peaks the timeline already draws ([`Peaks`], a few
//! hundred buckets a second), so analysing a clip costs no second decode.
//! A bucket is silent when its loudest sample sits at or under the
//! threshold; that is a peak test, not an RMS one, so a single click in
//! an otherwise quiet pause keeps the pause. The ranges that come back
//! are in the same seconds the peaks are in - a file's own, for a clip's
//! peaks - for the caller to place on the timeline.

use crate::peaks::Peaks;

/// How a silence is recognised.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilenceOptions {
    /// At or under this level (dBFS, so negative) a bucket is silent.
    pub threshold_db: f32,
    /// The shortest quiet stretch worth removing, in seconds, before
    /// padding is kept back from it.
    pub min_seconds: f64,
    /// Quiet kept at each end of a removed stretch, in seconds, so the
    /// cut does not land hard against a word.
    pub padding_seconds: f64,
}

impl Default for SilenceOptions {
    fn default() -> SilenceOptions {
        SilenceOptions {
            threshold_db: -40.0,
            min_seconds: 0.6,
            padding_seconds: 0.1,
        }
    }
}

/// One quiet stretch to remove: `[start, end)` in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilenceRange {
    /// Where it starts.
    pub start: f64,
    /// Where it ends, after `start`.
    pub end: f64,
}

impl SilenceRange {
    /// How long it is.
    pub fn len(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    /// Whether it is empty.
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// The level a threshold in decibels names, as a sample amplitude.
pub fn threshold_amplitude(threshold_db: f32) -> f32 {
    if !threshold_db.is_finite() {
        return 0.0;
    }
    10f32.powf(threshold_db.clamp(-120.0, 0.0) / 20.0)
}

/// The stretches of `peaks` between `from` and `to` seconds (the file's
/// own time) that are silent under `options`, padding already kept back.
///
/// A stretch touching either bound keeps padding only at the bound it
/// does not touch: leading silence is trimmed to the padding, not left
/// with padding at both ends of nothing. A stretch whose padding would
/// leave less than a twentieth of a second is left alone - the cut would
/// cost more than it saves.
pub fn silent_ranges(
    peaks: &Peaks,
    from: f64,
    to: f64,
    options: SilenceOptions,
) -> Vec<SilenceRange> {
    let audible = audible_ranges(peaks, from, to, options.threshold_db);
    gaps_between(&audible, from, to, options)
}

/// The stretches of `peaks` between `from` and `to` seconds that are
/// louder than `threshold_db`, merged where buckets touch.
pub fn audible_ranges(peaks: &Peaks, from: f64, to: f64, threshold_db: f32) -> Vec<SilenceRange> {
    let count = peaks.len();
    let rate = f64::from(peaks.buckets_per_second);
    if count == 0 || rate <= 0.0 || !from.is_finite() || !to.is_finite() || to <= from {
        return Vec::new();
    }
    let threshold = threshold_amplitude(threshold_db);
    let first = ((from.max(0.0) * rate).floor() as usize).min(count);
    let last = ((to.max(0.0) * rate).ceil() as usize).min(count);
    let mut out: Vec<SilenceRange> = Vec::new();
    for bucket in first..last {
        let level = peaks.max[bucket].max(-peaks.min[bucket]);
        if level <= threshold {
            continue;
        }
        let start = (bucket as f64 / rate).max(from);
        let end = ((bucket + 1) as f64 / rate).min(to);
        match out.last_mut() {
            // Buckets are one pitch apart, so a run of loud ones is one
            // stretch; the hair of float noise at a join is forgiven.
            Some(held) if start <= held.end + 1.0 / rate => held.end = held.end.max(end),
            _ => out.push(SilenceRange { start, end }),
        }
    }
    out
}

/// The gaps in `audible` inside `[from, to)` that are silent under
/// `options`: at least `min_seconds` long before padding, with
/// `padding_seconds` kept back at each end a word stands at. This is
/// the half several clips share - the timeline's silence is the gap in
/// every clip's audible stretches laid together.
pub fn gaps_between(
    audible: &[SilenceRange],
    from: f64,
    to: f64,
    options: SilenceOptions,
) -> Vec<SilenceRange> {
    if !from.is_finite() || !to.is_finite() || to <= from {
        return Vec::new();
    }
    let min = options.min_seconds.max(0.0);
    let padding = options.padding_seconds.max(0.0);
    // The audible stretches, held inside the bounds, in order, merged.
    let mut held: Vec<SilenceRange> = audible
        .iter()
        .filter(|range| range.end > from && range.start < to)
        .map(|range| SilenceRange {
            start: range.start.max(from),
            end: range.end.min(to),
        })
        .collect();
    held.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<SilenceRange> = Vec::new();
    for range in held {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    let mut out = Vec::new();
    let mut cursor = from;
    // Each gap, with whether a word stands at its head and at its tail:
    // padding is kept only where there is something to keep it against.
    let mut gaps: Vec<(f64, f64, bool, bool)> = Vec::new();
    for range in &merged {
        if range.start > cursor {
            gaps.push((cursor, range.start, cursor > from, true));
        }
        cursor = cursor.max(range.end);
    }
    if cursor < to {
        gaps.push((cursor, to, cursor > from, false));
    }
    for (start, end, word_before, word_after) in gaps {
        if end - start < min {
            continue;
        }
        let kept_start = if word_before { start + padding } else { start };
        let kept_end = if word_after { end - padding } else { end };
        // A whole stretch of silence with no word either side is not a
        // pause to shorten; taking it out would take the clip with it.
        if !word_before && !word_after {
            continue;
        }
        if kept_end - kept_start >= 0.05 {
            out.push(SilenceRange {
                start: kept_start,
                end: kept_end,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Peaks at 10 buckets a second from per-bucket levels.
    fn peaks(levels: &[f32]) -> Peaks {
        Peaks {
            min: levels.iter().map(|level| -level).collect(),
            max: levels.to_vec(),
            buckets_per_second: 10.0,
        }
    }

    fn options() -> SilenceOptions {
        SilenceOptions {
            threshold_db: -40.0,
            min_seconds: 0.5,
            padding_seconds: 0.1,
        }
    }

    #[test]
    fn a_pause_between_words_is_found_with_its_padding_kept() {
        // One second loud, one silent, one loud.
        let mut levels = vec![0.5; 10];
        levels.extend([0.0; 10]);
        levels.extend([0.5; 10]);
        let found = silent_ranges(&peaks(&levels), 0.0, 3.0, options());
        assert_eq!(found.len(), 1);
        assert!((found[0].start - 1.1).abs() < 1e-9, "{found:?}");
        assert!((found[0].end - 1.9).abs() < 1e-9, "{found:?}");
    }

    #[test]
    fn a_short_pause_and_a_loud_click_are_left_alone() {
        // A 0.3s pause is under the minimum.
        let mut levels = vec![0.5; 10];
        levels.extend([0.0; 3]);
        levels.extend([0.5; 10]);
        assert!(silent_ranges(&peaks(&levels), 0.0, 2.3, options()).is_empty());
        // One bucket over the threshold splits a long pause in two
        // halves, each still long enough: two ranges, not one.
        let mut levels = vec![0.5; 10];
        levels.extend([0.0; 10]);
        levels.push(0.5);
        levels.extend([0.0; 10]);
        levels.extend([0.5; 10]);
        assert_eq!(silent_ranges(&peaks(&levels), 0.0, 4.1, options()).len(), 2);
    }

    #[test]
    fn the_threshold_is_a_peak_level_in_decibels() {
        assert!((threshold_amplitude(-40.0) - 0.01).abs() < 1e-6);
        assert!((threshold_amplitude(0.0) - 1.0).abs() < 1e-6);
        // Room tone at -46 dB is silence at -40, sound at -50.
        let mut levels = vec![0.5; 10];
        levels.extend([0.005; 10]);
        levels.extend([0.5; 10]);
        assert_eq!(silent_ranges(&peaks(&levels), 0.0, 3.0, options()).len(), 1);
        let strict = SilenceOptions {
            threshold_db: -50.0,
            ..options()
        };
        assert!(silent_ranges(&peaks(&levels), 0.0, 3.0, strict).is_empty());
    }

    #[test]
    fn leading_and_trailing_silence_keep_padding_at_the_word_only() {
        let mut levels = vec![0.0; 10];
        levels.extend([0.5; 10]);
        levels.extend([0.0; 10]);
        let found = silent_ranges(&peaks(&levels), 0.0, 3.0, options());
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0].start - 0.0).abs() < 1e-9 && (found[0].end - 0.9).abs() < 1e-9);
        assert!((found[1].start - 2.1).abs() < 1e-9 && (found[1].end - 3.0).abs() < 1e-9);
    }

    #[test]
    fn an_all_silent_stretch_is_not_a_pause() {
        assert!(silent_ranges(&peaks(&[0.0; 30]), 0.0, 3.0, options()).is_empty());
    }

    #[test]
    fn gaps_are_the_complement_of_every_clips_audible_stretches() {
        // Two clips: one speaks 0-1 and 3-4, the other 1.5-2.5. The
        // timeline is silent 1-1.5 and 2.5-3, each under a 0.6s
        // minimum, so nothing goes; with a shorter minimum both go.
        let audible = [
            SilenceRange {
                start: 0.0,
                end: 1.0,
            },
            SilenceRange {
                start: 3.0,
                end: 4.0,
            },
            SilenceRange {
                start: 1.5,
                end: 2.5,
            },
        ];
        let patient = SilenceOptions {
            min_seconds: 0.6,
            ..options()
        };
        assert!(gaps_between(&audible, 0.0, 4.0, patient).is_empty());
        let keen = SilenceOptions {
            min_seconds: 0.4,
            padding_seconds: 0.0,
            ..options()
        };
        let found = gaps_between(&audible, 0.0, 4.0, keen);
        assert_eq!(found.len(), 2, "{found:?}");
    }

    #[test]
    fn padding_that_would_eat_the_pause_leaves_it() {
        let audible = [
            SilenceRange {
                start: 0.0,
                end: 1.0,
            },
            SilenceRange {
                start: 1.6,
                end: 3.0,
            },
        ];
        let padded = SilenceOptions {
            min_seconds: 0.5,
            padding_seconds: 0.3,
            ..options()
        };
        assert!(gaps_between(&audible, 0.0, 3.0, padded).is_empty());
    }
}

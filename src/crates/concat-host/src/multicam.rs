// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Multicam sync by ear: two recordings of the same moment carry the same
//! loudness shape, so the lag that best lines their waveform envelopes up
//! is the offset between their clocks.
//!
//! The envelopes here are the editor's peak buckets (one peak per bucket,
//! a fixed number per second), not raw samples: coarse, but a clap, a
//! voice or a beat lands in the same bucket in every angle, which is all
//! an editor needs to line angles up before trimming by eye.

/// One angle's alignment against the reference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    /// Seconds to add to the other clip's timeline start so its sound
    /// lands where the reference's does. Positive moves it later.
    pub shift_seconds: f64,
    /// Normalised correlation at the best lag, `0..=1`. Low means the
    /// two envelopes do not really share a shape.
    pub score: f64,
}

/// The shift that lines `other` up with `reference`, both peak envelopes
/// at `buckets_per_second`, searching lags within `max_lag_seconds`.
///
/// `other`'s bucket `i` is heard at the reference's bucket `i + lag` at
/// the best lag, so the other clip must move by `lag` buckets. Returns
/// `None` when either envelope is silent or too short to judge: syncing
/// on nothing would move a clip on a guess.
pub fn align(
    reference: &[f32],
    other: &[f32],
    buckets_per_second: f64,
    max_lag_seconds: f64,
) -> Option<Alignment> {
    if buckets_per_second <= 0.0 || reference.len() < 8 || other.len() < 8 {
        return None;
    }
    let energy = |envelope: &[f32]| envelope.iter().map(|peak| peak * peak).sum::<f32>();
    if energy(reference) <= 1e-9 || energy(other) <= 1e-9 {
        return None;
    }
    let max_lag = (max_lag_seconds.max(0.0) * buckets_per_second).round() as isize;
    let mut best: Option<(isize, f64)> = None;
    for lag in -max_lag..=max_lag {
        // Overlap: other[i] against reference[i + lag].
        let start = (-lag).max(0) as usize;
        let end = (reference.len() as isize - lag).min(other.len() as isize);
        if end <= start as isize + 4 {
            continue;
        }
        let end = end as usize;
        let count = (end - start) as f64;
        let mean_ref = (start..end)
            .map(|i| f64::from(reference[(i as isize + lag) as usize]))
            .sum::<f64>()
            / count;
        let mean_other = (start..end).map(|i| f64::from(other[i])).sum::<f64>() / count;
        let (mut dot, mut norm_ref, mut norm_other) = (0.0, 0.0, 0.0);
        for i in start..end {
            let a = f64::from(reference[(i as isize + lag) as usize]) - mean_ref;
            let b = f64::from(other[i]) - mean_other;
            dot += a * b;
            norm_ref += a * a;
            norm_other += b * b;
        }
        if norm_ref <= 1e-12 || norm_other <= 1e-12 {
            continue;
        }
        let score = dot / (norm_ref.sqrt() * norm_other.sqrt());
        // A longer overlap with the same shape is the surer match, so a
        // hair of preference for coverage breaks ties toward small lags.
        let weighted = score * (0.9 + 0.1 * count / other.len().max(reference.len()) as f64);
        if best.is_none_or(|(_, held)| weighted > held) {
            best = Some((lag, weighted));
        }
    }
    let (lag, score) = best?;
    Some(Alignment {
        shift_seconds: lag as f64 / buckets_per_second,
        score: score.clamp(0.0, 1.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(seed: u32, len: usize) -> Vec<f32> {
        // A lumpy deterministic shape: beats over a bed.
        (0..len)
            .map(|i| {
                // Splitmix-style hash, so different seeds really are
                // unrelated shapes rather than shifted copies.
                let mut x = (i as u32).wrapping_add(seed.wrapping_mul(0x9e3779b9));
                x = (x ^ (x >> 16)).wrapping_mul(0x85ebca6b);
                x = (x ^ (x >> 13)).wrapping_mul(0xc2b2ae35);
                x ^= x >> 16;
                let noise = (x & 0xff) as f32 / 255.0;
                let period = 17 + (seed % 13) as usize;
                let beat = if i % period == (seed % 7) as usize {
                    0.9
                } else {
                    0.0
                };
                0.1 + 0.3 * noise + beat
            })
            .collect()
    }

    #[test]
    fn a_shifted_copy_recovers_its_lag() {
        let reference = envelope(7, 400);
        // The other angle started 1.2 s (60 buckets at 50/s) later in the
        // moment, so its envelope is the reference's tail: to line up it
        // must move 1.2 s earlier... wait, its bucket 0 is the reference's
        // bucket 60, so other[i] = reference[i + 60] and lag = +60 means
        // move later by 1.2 s? No: heard at reference time i + 60 while
        // sitting at timeline i, so it must move later. The studio places
        // clips by their starts, and this is the shift it applies.
        let other: Vec<f32> = reference[60..].to_vec();
        let found = align(&reference, &other, 50.0, 5.0).expect("aligns");
        assert!((found.shift_seconds - 1.2).abs() < 0.03, "{found:?}");
        assert!(found.score > 0.9, "{found:?}");
    }

    #[test]
    fn an_early_copy_moves_the_other_way() {
        let reference = envelope(11, 400);
        let mut other = vec![0.05; 40];
        other.extend_from_slice(&reference[..360]);
        let found = align(&reference, &other, 50.0, 5.0).expect("aligns");
        assert!((found.shift_seconds + 0.8).abs() < 0.03, "{found:?}");
    }

    #[test]
    fn silence_and_stubs_refuse() {
        assert!(align(&[0.0; 100], &envelope(3, 100), 50.0, 5.0).is_none());
        assert!(align(&envelope(3, 100), &[0.0; 100], 50.0, 5.0).is_none());
        assert!(align(&envelope(3, 4), &envelope(3, 4), 50.0, 5.0).is_none());
    }

    #[test]
    fn unrelated_shapes_score_low() {
        let found =
            align(&envelope(1, 400), &envelope(999, 400), 50.0, 2.0).expect("still answers");
        assert!(found.score < 0.6, "{found:?}");
    }
}

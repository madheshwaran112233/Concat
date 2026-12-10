// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Auto-reframe arithmetic: where the subject is, smoothed over time, and
//! the picture offset that keeps it centred in a frame of another shape.
//!
//! Pure arithmetic over masks and fractions, so it is tested without a
//! model. The host finds the masks (the compiled-in selfie person model,
//! offline); this module only reads them.
//!
//! Coordinates are fractions: a centroid `(0.5, 0.5)` is the picture's
//! centre. An offset is the document's own: a share of the frame's width
//! across and of its height down, from centred.

use crate::Mask;

/// The output shapes auto-reframe offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aspect {
    /// 9:16, the upright phone frame.
    Portrait,
    /// 1:1.
    Square,
    /// 4:5, the upright feed frame.
    Feed,
}

impl Aspect {
    /// Width over height.
    pub fn ratio(self) -> f64 {
        match self {
            Aspect::Portrait => 9.0 / 16.0,
            Aspect::Square => 1.0,
            Aspect::Feed => 4.0 / 5.0,
        }
    }

    /// The frame of this shape nearest the size of `width` × `height`:
    /// the shorter side is kept, so 1920×1080 becomes 1080×1920, 1080×1080
    /// or 1080×1350 rather than a small frame. Even sides, as encoders ask.
    pub fn frame(self, width: u32, height: u32) -> (u32, u32) {
        let base = f64::from(width.min(height).max(2));
        let (w, h) = match self {
            Aspect::Portrait => (base, base * 16.0 / 9.0),
            Aspect::Square => (base, base),
            Aspect::Feed => (base, base * 5.0 / 4.0),
        };
        let even = |v: f64| ((v.round() as u32).max(2) / 2) * 2;
        (even(w), even(h))
    }
}

/// Where the subject is in `mask`: the probability-weighted centre as
/// fractions of the picture, and the mean probability as a confidence.
/// `None` when nothing in the mask clears `floor` — no subject found,
/// which the caller answers with the centre, honestly, rather than a
/// guess dressed as a detection.
pub fn centroid(mask: &Mask, floor: u8) -> Option<(f64, f64, f64)> {
    let (w, h) = (f64::from(mask.width()), f64::from(mask.height()));
    let (mut mass, mut x, mut y) = (0.0f64, 0.0f64, 0.0f64);
    for row in 0..mask.height() {
        for col in 0..mask.width() {
            let value = mask.at(i64::from(col), i64::from(row));
            if value < floor {
                continue;
            }
            let weight = f64::from(value - floor);
            mass += weight;
            x += weight * (f64::from(col) + 0.5) / w;
            y += weight * (f64::from(row) + 0.5) / h;
        }
    }
    if mass <= 0.0 {
        return None;
    }
    let confidence = mass / (255.0 * w * h);
    Some((x / mass, y / mass, confidence))
}

/// One sampled instant: seconds into the source, and the subject there
/// when one was found.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sample {
    /// Source seconds.
    pub at: f64,
    /// The centroid, or `None` for no subject in that frame.
    pub centre: Option<(f64, f64)>,
}

/// The samples with gaps filled and jitter smoothed: a missing subject
/// holds the last place seen (the centre before the first), and each
/// step moves at most `max_step` of the frame so a detection flicker
/// does not whip the picture. `smoothing` is the share of the remaining
/// distance each sample closes, 0..=1; 1 is unsmoothed.
pub fn smoothed(samples: &[Sample], smoothing: f64, max_step: f64) -> Vec<(f64, f64, f64)> {
    let alpha = smoothing.clamp(0.05, 1.0);
    let mut held = (0.5, 0.5);
    let mut out = Vec::with_capacity(samples.len());
    for sample in samples {
        let target = sample.centre.unwrap_or(held);
        let step = |from: f64, to: f64| {
            let moved = from + (to - from) * alpha;
            from + (moved - from).clamp(-max_step.abs(), max_step.abs())
        };
        held = (step(held.0, target.0), step(held.1, target.1));
        out.push((sample.at, held.0, held.1));
    }
    out
}

/// Whether any sample found a subject at all.
pub fn found_any(samples: &[Sample]) -> bool {
    samples.iter().any(|sample| sample.centre.is_some())
}

/// The scale that covers a `frame_w` × `frame_h` frame with a
/// `src_w` × `src_h` picture, over the fitted size the document scales
/// from (see `FrameClip`'s fill): 1 when the shapes already agree.
pub fn cover_scale(src_w: f64, src_h: f64, frame_w: f64, frame_h: f64) -> f64 {
    if src_w <= 0.0 || src_h <= 0.0 || frame_w <= 0.0 || frame_h <= 0.0 {
        return 1.0;
    }
    let ratio = (src_w / src_h) / (frame_w / frame_h);
    ratio.max(1.0 / ratio).clamp(0.05, 8.0)
}

/// The picture offset (shares of the frame) that puts a subject at
/// centroid `(cx, cy)` of the source in the frame's centre, plus the
/// person's own `manual` nudge, held so the covering picture never
/// leaves a gap at an edge.
pub fn offset_for(
    cx: f64,
    cy: f64,
    src_w: f64,
    src_h: f64,
    frame_w: f64,
    frame_h: f64,
    manual: (f64, f64),
) -> (f64, f64) {
    if src_w <= 0.0 || src_h <= 0.0 || frame_w <= 0.0 || frame_h <= 0.0 {
        return manual;
    }
    // The covering picture's size as a share of the frame, each way: one
    // way it matches the frame, the other it overflows by the shape ratio.
    let ratio = (src_w / src_h) / (frame_w / frame_h);
    let shown_w = ratio.max(1.0);
    let shown_h = (1.0 / ratio).max(1.0);
    let place = |centre: f64, shown: f64, nudge: f64| {
        let wanted = nudge - (centre.clamp(0.0, 1.0) - 0.5) * shown;
        let slack = (shown - 1.0) / 2.0;
        wanted.clamp(-slack, slack)
    };
    (place(cx, shown_w, manual.0), place(cy, shown_h, manual.1))
}

/// Offset keys thinned for the timeline: the first and last always, and
/// between them only a key that is at least `min_gap` seconds after the
/// last kept or moves the picture by `min_move` of the frame — a key
/// every sampled frame would bury the clip's own keys.
pub fn thin_keys(keys: &[(f64, f64, f64)], min_gap: f64, min_move: f64) -> Vec<(f64, f64, f64)> {
    let mut out: Vec<(f64, f64, f64)> = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let last = index + 1 == keys.len();
        match out.last() {
            None => out.push(*key),
            Some(kept) => {
                let moved = (key.1 - kept.1).abs().max((key.2 - kept.2).abs());
                if last || (key.0 - kept.0 >= min_gap && moved >= min_move) {
                    out.push(*key);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask_with_blob() -> Mask {
        // A blob in the left half: its centre should read left of middle.
        let mut data = vec![0u8; 100 * 100];
        for y in 40..60 {
            for x in 10..30 {
                data[y * 100 + x] = 255;
            }
        }
        Mask::from_bytes(100, 100, data).expect("a mask")
    }

    #[test]
    fn centroid_finds_the_blob_and_blank_is_none() {
        let (x, y, confidence) = centroid(&mask_with_blob(), 32).expect("a subject");
        assert!((x - 0.2).abs() < 0.01, "{x}");
        assert!((y - 0.5).abs() < 0.01, "{y}");
        assert!(confidence > 0.0);
        assert!(centroid(&Mask::filled(8, 8, 0), 32).is_none());
    }

    #[test]
    fn frames_keep_the_short_side() {
        assert_eq!(Aspect::Portrait.frame(1920, 1080), (1080, 1920));
        assert_eq!(Aspect::Square.frame(1920, 1080), (1080, 1080));
        assert_eq!(Aspect::Feed.frame(1920, 1080), (1080, 1350));
    }

    #[test]
    fn cover_and_offset_centre_a_left_subject_without_a_gap() {
        // Landscape into portrait: the picture overflows sideways.
        let scale = cover_scale(1920.0, 1080.0, 1080.0, 1920.0);
        assert!(scale > 3.0, "{scale}");
        let (x, y) = offset_for(0.2, 0.5, 1920.0, 1080.0, 1080.0, 1920.0, (0.0, 0.0));
        assert!(
            x > 0.0,
            "the picture moves right to centre a left subject: {x}"
        );
        assert_eq!(y, 0.0);
        // An extreme centroid stops at the edge, never past it.
        let (edge, _) = offset_for(0.0, 0.5, 1920.0, 1080.0, 1080.0, 1920.0, (0.0, 0.0));
        let slack = ((1920.0 / 1080.0) / (1080.0 / 1920.0) - 1.0) / 2.0;
        assert!((edge - slack).abs() < 1e-9, "{edge} vs {slack}");
        // The manual nudge rides on top, still held to the edge.
        let (nudged, _) = offset_for(0.5, 0.5, 1920.0, 1080.0, 1080.0, 1920.0, (0.1, 0.0));
        assert!((nudged - 0.1).abs() < 1e-9);
    }

    #[test]
    fn smoothing_holds_gaps_and_caps_steps() {
        let samples = [
            Sample {
                at: 0.0,
                centre: Some((0.5, 0.5)),
            },
            Sample {
                at: 0.5,
                centre: None,
            },
            Sample {
                at: 1.0,
                centre: Some((0.9, 0.5)),
            },
        ];
        assert!(found_any(&samples));
        let out = smoothed(&samples, 1.0, 0.1);
        assert_eq!(out[1].1, 0.5, "a gap holds the last place");
        assert!(
            (out[2].1 - 0.6).abs() < 1e-9,
            "one step is capped: {}",
            out[2].1
        );
        assert!(!found_any(&[Sample {
            at: 0.0,
            centre: None
        }]));
    }

    #[test]
    fn thinning_keeps_ends_and_real_moves() {
        let keys = [
            (0.0, 0.0, 0.0),
            (0.2, 0.001, 0.0),
            (0.6, 0.05, 0.0),
            (1.0, 0.051, 0.0),
        ];
        let kept = thin_keys(&keys, 0.5, 0.01);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[0].0, 0.0);
        assert_eq!(kept[2].0, 1.0);
    }
}

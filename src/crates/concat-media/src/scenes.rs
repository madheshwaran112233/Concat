// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Scene changes in a stretch of footage: where one shot cuts to the
//! next, found by watching the footage small.
//!
//! The stretch is decoded at a few dozen pixels a side - a cut changes
//! the whole picture, and that shows at any size - and each frame is
//! summed into a colour histogram and a mean colour. A cut is a frame
//! that differs from the one before it by more than the chosen
//! [`Sensitivity`]'s threshold and
//! is still different from that frame a frame later, which is what
//! tells a cut from a flash: a flash is gone again in the next frame,
//! a new shot is not. Gradual changes - a dissolve, a fade, a slow
//! pan - spread their difference over many frames and are not cuts
//! here; a person splitting by scenes wants the hard cuts.
//!
//! Nothing here knows about clips or timelines. The caller says which
//! stretch of which file, and gets back the source seconds at which
//! new shots begin.

use crate::{DecodeOptions, Decoder, FrameSource};
use concat_core::frame::Frame;
use concat_core::time::Rational;

/// How eager the watching is to call a change a cut. The old single
/// threshold (0.45, now [`Sensitivity::Low`]) only caught cuts between
/// shots sharing almost no colours - a red room to a blue one. Real
/// cuts are usually kinder than that: the same room from another
/// angle, the same palette in an animation, skin and sky in both
/// shots. Those land around 0.2-0.35 on this scale, so Medium - the
/// default - sits at 0.30, and High at 0.18 for footage whose shots
/// look alike. The persistence checks in `cuts` (the new picture must
/// still be there a frame later, and must differ from two frames
/// back) are what keep a flash or a fast pan from counting at the
/// lower thresholds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sensitivity {
    /// Only unmistakable cuts: shots sharing almost no colours.
    Low,
    /// Ordinary hard cuts, including shots of a similar palette.
    #[default]
    Medium,
    /// Subtle cuts between look-alike shots; may also split on a
    /// violent camera move.
    High,
}

impl Sensitivity {
    /// How different two frames must be to count as different shots,
    /// on a scale where 0 is the same picture and 1 shares no colour
    /// at all.
    pub fn threshold(self) -> f32 {
        match self {
            Sensitivity::Low => 0.45,
            Sensitivity::Medium => 0.30,
            Sensitivity::High => 0.18,
        }
    }

    /// The word the menus and the log call it.
    pub fn label(self) -> &'static str {
        match self {
            Sensitivity::Low => "low",
            Sensitivity::Medium => "medium",
            Sensitivity::High => "high",
        }
    }
}

/// The shortest shot, in source seconds, a cut may leave behind. Two
/// cuts closer than this are one cut - the stronger of the two - and
/// no cut is reported this close to either end of the stretch.
const MIN_SCENE: f64 = 0.4;

/// The size frames are decoded at for the watching: wide enough that
/// a cut's new colours fill the histogram, small enough that the
/// summing costs nothing beside the decode.
const WIDTH: u32 = 64;
const HEIGHT: u32 = 36;

/// One frame summed: a 4x4x4 colour histogram, each bin's share of the
/// picture, and the mean colour. The histogram is what a cut moves;
/// the mean catches the cut the histogram cannot see, two shots of
/// the same colours in different light.
#[derive(Clone, PartialEq, Debug)]
struct Signature {
    hist: [f32; 64],
    mean: [f32; 3],
}

impl Signature {
    fn of(frame: &Frame) -> Signature {
        let mut hist = [0f32; 64];
        let mut sum = [0f64; 3];
        let pixels = frame.pixels();
        let count = (pixels.len() / 4).max(1);
        for pixel in pixels.chunks_exact(4) {
            // Each channel is shared between the two bins it lies
            // between, so a colour drifting across a bin edge - a
            // fade, a dissolve - moves the histogram gradually
            // rather than in one jump a cut could be mistaken for.
            let share = |channel: u8| {
                let place = f32::from(channel) / 255.0 * 3.0;
                let low = (place.floor() as usize).min(2);
                (low, place - low as f32)
            };
            let (red, red_share) = share(pixel[0]);
            let (green, green_share) = share(pixel[1]);
            let (blue, blue_share) = share(pixel[2]);
            for (r, rw) in [(red, 1.0 - red_share), (red + 1, red_share)] {
                for (g, gw) in [(green, 1.0 - green_share), (green + 1, green_share)] {
                    for (b, bw) in [(blue, 1.0 - blue_share), (blue + 1, blue_share)] {
                        hist[r * 16 + g * 4 + b] += rw * gw * bw;
                    }
                }
            }
            for (total, channel) in sum.iter_mut().zip(&pixel[..3]) {
                *total += f64::from(*channel);
            }
        }
        for bin in &mut hist {
            *bin /= count as f32;
        }
        Signature {
            hist,
            mean: sum.map(|total| (total / count as f64 / 255.0) as f32),
        }
    }

    /// How different this frame is from `other`: 0 for the same
    /// picture, towards 1 for one sharing neither colours nor light.
    fn difference(&self, other: &Signature) -> f32 {
        let shared: f32 = self
            .hist
            .iter()
            .zip(&other.hist)
            .map(|(a, b)| a.min(*b))
            .sum();
        let light: f32 = self
            .mean
            .iter()
            .zip(&other.mean)
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / 3.0;
        0.75 * (1.0 - shared) + 0.25 * light
    }
}

/// The cuts in a run of frames, as the seconds each new shot begins
/// at: every frame that differs from its predecessor past
/// `threshold` and is still different from that predecessor one
/// frame on. The last frame can be no cut - nothing after it says
/// the change stayed - and neither can one within [`MIN_SCENE`] of
/// the run's ends or of a stronger cut beside it.
fn cuts(frames: &[(f64, Signature)], threshold: f32) -> Vec<f64> {
    let (Some(&(first, _)), Some(&(last, _))) = (frames.first(), frames.last()) else {
        return Vec::new();
    };
    // Candidates with their strength, strongest kept where two fall
    // inside one shortest scene.
    let mut found: Vec<(f64, f32)> = Vec::new();
    for index in 1..frames.len().saturating_sub(1) {
        let (at, frame) = &frames[index];
        let before = &frames[index - 1].1;
        let after = &frames[index + 1].1;
        let strength = frame.difference(before);
        if strength < threshold || after.difference(before) < threshold * 0.8 {
            continue;
        }
        // The frame after a flash differs from the flash and stays
        // different, but it is the shot from before the flash again:
        // a new shot differs from that one too.
        if index >= 2 && frame.difference(&frames[index - 2].1) < threshold * 0.8 {
            continue;
        }
        if *at < first + MIN_SCENE || *at > last - MIN_SCENE {
            continue;
        }
        match found.last_mut() {
            Some((held_at, held)) if *at - *held_at < MIN_SCENE => {
                if strength > *held {
                    *held_at = *at;
                    *held = strength;
                }
            }
            _ => found.push((*at, strength)),
        }
    }
    found.into_iter().map(|(at, _)| at).collect()
}

/// The scene changes in `path` between `from` and `to`, in source
/// seconds, each the first frame of a new shot. Only that stretch is
/// decoded. A stretch shorter than two shortest scenes holds no cut
/// worth the decode and answers empty.
pub fn scene_cuts(path: &str, from: f64, to: f64) -> Result<Vec<f64>, String> {
    scene_cuts_with(path, from, to, Sensitivity::default())
}

/// [`scene_cuts`] at a chosen [`Sensitivity`].
pub fn scene_cuts_with(
    path: &str,
    from: f64,
    to: f64,
    sensitivity: Sensitivity,
) -> Result<Vec<f64>, String> {
    if to - from <= 2.0 * MIN_SCENE || !to.is_finite() || !from.is_finite() {
        return Ok(Vec::new());
    }
    let info = crate::probe(path).map_err(|error| error.to_string())?;
    let video = info.require_video().map_err(|error| error.to_string())?;
    let fps = video.frame_rate.fps().as_f64().max(1.0);
    let mut options = DecodeOptions::default().scaled_to(WIDTH, HEIGHT);
    if from > 0.0 {
        options = options.starting_at(Rational::approximate(from).unwrap_or(Rational::ZERO));
    }
    let mut decoder = Decoder::open(path, &options).map_err(|error| error.to_string())?;
    let mut frames: Vec<(f64, Signature)> = Vec::new();
    let mut produced = 0u64;
    while let Some(frame) = decoder.next_frame().map_err(|error| error.to_string())? {
        // Where this frame is: its own stamp, or its count when the
        // container stamps nothing.
        let at = decoder
            .position()
            .map(|position| position.as_f64())
            .unwrap_or(from + produced as f64 / fps);
        produced += 1;
        if at >= to {
            // One frame past the end is kept: it is the frame that
            // says a cut near the end stayed. `cuts` holds every cut
            // a shortest scene inside the run, so it reports none
            // at or past `to`.
            frames.push((at, Signature::of(&frame)));
            break;
        }
        if at >= from {
            frames.push((at, Signature::of(&frame)));
        }
    }
    if frames.len() < 3 {
        return Err(format!("no frames to watch in {path}"));
    }
    Ok(cuts(&frames, sensitivity.threshold()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(red: u8, green: u8, blue: u8) -> Signature {
        let mut pixels = Vec::new();
        for _ in 0..WIDTH * HEIGHT {
            pixels.extend_from_slice(&[red, green, blue, 255]);
        }
        Signature::of(&Frame::from_rgba(WIDTH, HEIGHT, pixels).expect("a frame"))
    }

    /// A run at ten frames a second, each entry a shot's colour held
    /// for its seconds.
    fn run(shots: &[(f64, Signature)]) -> Vec<(f64, Signature)> {
        let mut frames = Vec::new();
        let mut at = 0.0;
        for (seconds, signature) in shots {
            for _ in 0..(seconds * 10.0) as usize {
                frames.push((at, signature.clone()));
                at += 0.1;
            }
        }
        frames
    }

    #[test]
    fn a_hard_cut_is_found_where_the_new_shot_begins() {
        let frames = run(&[
            (2.0, solid(200, 30, 30)),
            (2.0, solid(30, 30, 200)),
            (2.0, solid(30, 200, 30)),
        ]);
        let found = cuts(&frames, Sensitivity::Medium.threshold());
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0] - 2.0).abs() < 0.05, "{found:?}");
        assert!((found[1] - 4.0).abs() < 0.05, "{found:?}");
    }

    /// A frame of two solid halves, top and bottom: a shot with a
    /// sky and a ground, the way real footage's colours spread over
    /// the histogram instead of sitting in one bin.
    fn halves(top: [u8; 3], bottom: [u8; 3]) -> Signature {
        let mut pixels = Vec::new();
        for row in 0..HEIGHT {
            let colour = if row < HEIGHT / 2 { top } else { bottom };
            for _ in 0..WIDTH {
                pixels.extend_from_slice(&[colour[0], colour[1], colour[2], 255]);
            }
        }
        Signature::of(&Frame::from_rgba(WIDTH, HEIGHT, pixels).expect("a frame"))
    }

    #[test]
    fn a_cut_between_similar_shots_needs_medium_sensitivity() {
        // The same sky over a green field, then over water: a real
        // cut sharing half its colours. At the old single threshold
        // (Low) it was missed entirely, which read as the feature
        // doing nothing; Medium, the default, finds it.
        let frames = run(&[
            (2.0, halves([135, 180, 220], [90, 140, 70])),
            (2.0, halves([135, 180, 220], [60, 90, 160])),
        ]);
        assert!(
            cuts(&frames, Sensitivity::Low.threshold()).is_empty(),
            "low misses it"
        );
        let found = cuts(&frames, Sensitivity::Medium.threshold());
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0] - 2.0).abs() < 0.05, "{found:?}");
        assert_eq!(cuts(&frames, Sensitivity::High.threshold()).len(), 1);
    }

    #[test]
    fn one_shot_holds_no_cut() {
        let frames = run(&[(3.0, solid(120, 120, 120))]);
        assert!(cuts(&frames, Sensitivity::Medium.threshold()).is_empty());
    }

    #[test]
    fn a_flash_is_not_a_cut() {
        let mut frames = run(&[(3.0, solid(40, 40, 40))]);
        frames[15].1 = solid(255, 255, 255);
        assert!(
            cuts(&frames, Sensitivity::Medium.threshold()).is_empty(),
            "{:?}",
            cuts(&frames, Sensitivity::Medium.threshold())
        );
    }

    #[test]
    fn a_gradual_change_is_not_a_cut() {
        // A dissolve spread over two seconds: no one frame differs
        // enough from the last.
        let mut frames = Vec::new();
        for step in 0..40 {
            let level = (step * 255 / 39) as u8;
            frames.push((step as f64 * 0.1, solid(level, level, level)));
        }
        assert!(
            cuts(&frames, Sensitivity::Medium.threshold()).is_empty(),
            "{:?}",
            cuts(&frames, Sensitivity::Medium.threshold())
        );
    }

    #[test]
    fn no_cut_lands_within_a_shortest_scene_of_an_end() {
        let frames = run(&[(0.2, solid(200, 30, 30)), (3.0, solid(30, 30, 200))]);
        assert!(
            cuts(&frames, Sensitivity::Medium.threshold()).is_empty(),
            "{:?}",
            cuts(&frames, Sensitivity::Medium.threshold())
        );
        let frames = run(&[(3.0, solid(200, 30, 30)), (0.2, solid(30, 30, 200))]);
        assert!(
            cuts(&frames, Sensitivity::Medium.threshold()).is_empty(),
            "{:?}",
            cuts(&frames, Sensitivity::Medium.threshold())
        );
    }

    #[test]
    fn cuts_closer_than_a_shortest_scene_are_one() {
        // A shot too short to keep: its two cuts fall inside one
        // shortest scene and come back as one.
        let frames = run(&[
            (2.0, solid(200, 30, 30)),
            (0.2, solid(30, 200, 30)),
            (2.0, solid(30, 30, 200)),
        ]);
        assert_eq!(
            cuts(&frames, Sensitivity::Medium.threshold()).len(),
            1,
            "{:?}",
            cuts(&frames, Sensitivity::Medium.threshold())
        );
    }

    #[test]
    fn scene_cuts_reads_only_the_stretch_asked_for() {
        use concat_core::time::FrameRate;

        use crate::{EncodeOptions, Encoder, FrameSink};

        // Six seconds, three shots of two: red, blue, green.
        let path =
            std::env::temp_dir().join(format!("concat-scenes-test-{}.mp4", std::process::id()));
        let mut encoder =
            Encoder::create(&path, 64, 36, FrameRate::THIRTY, &EncodeOptions::default())
                .expect("encodes");
        for index in 0..180u32 {
            let mut frame = Frame::black(64, 36);
            frame.fill(match index / 60 {
                0 => [200, 30, 30, 255],
                1 => [30, 30, 200, 255],
                _ => [30, 200, 30, 255],
            });
            encoder.write_frame(&frame).expect("writes");
        }
        encoder.finish().expect("finishes");

        let file = path.to_string_lossy();
        let found = scene_cuts(&file, 0.0, 6.0).expect("watches");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0] - 2.0).abs() < 0.1, "{found:?}");
        assert!((found[1] - 4.0).abs() < 0.1, "{found:?}");
        // A stretch inside one shot and the start of the next holds
        // only the cut between them.
        let found = scene_cuts(&file, 2.5, 5.5).expect("watches");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0] - 4.0).abs() < 0.1, "{found:?}");
        let _ = std::fs::remove_file(&path);
    }
}

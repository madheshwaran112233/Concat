// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Local colour and "AI" helpers: pure logic, no network, no model
//! downloads. Everything here runs on data the editor already has -
//! frame statistics, segmentation masks, waveform peaks, scene cuts and
//! caption words - so it works fully offline. Where a feature is an
//! approximation rather than a model (privacy blur, object removal, sky
//! replace, eye contact, Lanczos upscale) the package that draws it says
//! so in its name/description; this module only does the arithmetic.
//!
//! The model catalogue at the bottom lists only models that really exist
//! in this codebase: the vision table (`concat_vision::models::MODELS`,
//! read live so sizes/checksums cannot drift) and the whisper sizes from
//! `concat-speech`'s transcribe table / `models/manifest.toml` (copied
//! with their exact bytes and sha256; the host cannot depend on speech,
//! which depends on the host). RAM/speed/quality are labelled estimates.

use std::collections::HashSet;

// ── colour match ─────────────────────────────────────────────────────

/// Mean and spread of a frame's colour, channels in `0..=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStats {
    /// Per-channel mean, `0..=1`.
    pub mean: [f64; 3],
    /// Per-channel standard deviation.
    pub std_dev: [f64; 3],
    /// Pixels sampled.
    pub pixels: usize,
}

impl FrameStats {
    /// Rec.709 luma of the mean colour.
    pub fn luma_mean(&self) -> f64 {
        0.2126 * self.mean[0] + 0.7152 * self.mean[1] + 0.0722 * self.mean[2]
    }
    fn luma_std(&self) -> f64 {
        0.2126 * self.std_dev[0] + 0.7152 * self.std_dev[1] + 0.0722 * self.std_dev[2]
    }
    fn saturation(&self) -> f64 {
        let mx = self.mean.iter().copied().fold(f64::MIN, f64::max);
        let mn = self.mean.iter().copied().fold(f64::MAX, f64::min);
        if mx <= 1e-6 { 0.0 } else { (mx - mn) / mx }
    }
}

/// Statistics of an RGBA8 frame (alpha ignored), sampled every
/// `stride` pixels so a 4K frame costs a thumbnail's work.
pub fn stats_from_rgba(rgba: &[u8], stride: usize) -> FrameStats {
    let stride = stride.max(1);
    let mut sum = [0f64; 3];
    let mut sum_sq = [0f64; 3];
    let mut n = 0usize;
    for pixel in rgba.chunks_exact(4).step_by(stride) {
        for c in 0..3 {
            let v = f64::from(pixel[c]) / 255.0;
            sum[c] += v;
            sum_sq[c] += v * v;
        }
        n += 1;
    }
    if n == 0 {
        return FrameStats::default();
    }
    let nf = n as f64;
    let mut stats = FrameStats {
        pixels: n,
        ..Default::default()
    };
    for c in 0..3 {
        stats.mean[c] = sum[c] / nf;
        let var = (sum_sq[c] / nf - stats.mean[c] * stats.mean[c]).max(0.0);
        stats.std_dev[c] = var.sqrt();
    }
    stats
}

/// An Adjust-panel grade that moves `source` towards `reference`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchGrade {
    /// Exposure in stops, clamped to the Adjust panel's range.
    pub exposure_ev: f64,
    /// White-balance temperature in kelvin (6500 = as shot).
    pub temperature_k: f64,
    /// Saturation as a signed percent.
    pub saturation_pct: f64,
    /// Contrast as a signed percent.
    pub contrast_pct: f64,
}

/// Match by first/second moments (Reinhard-style, in display space):
/// exposure from mean luma, temperature from the red/blue balance,
/// saturation and contrast from spread ratios. All clamped so a black
/// or blown reference cannot produce a wild grade.
pub fn colour_match(source: &FrameStats, reference: &FrameStats) -> MatchGrade {
    let ratio = |a: f64, b: f64| (a.max(1e-4) / b.max(1e-4)).clamp(0.25, 4.0);
    let exposure_ev = ratio(reference.luma_mean(), source.luma_mean())
        .log2()
        .clamp(-2.0, 2.0);
    // Warmer reference (more red vs blue) -> lower kelvin setting.
    let warmth = ratio(
        reference.mean[0] / reference.mean[2].max(1e-4),
        source.mean[0] / source.mean[2].max(1e-4),
    );
    let temperature_k = (6500.0 / warmth.powf(0.6)).clamp(3200.0, 9500.0);
    let saturation_pct =
        ((ratio(reference.saturation(), source.saturation()) - 1.0) * 70.0).clamp(-60.0, 60.0);
    let contrast_pct =
        ((ratio(reference.luma_std(), source.luma_std()) - 1.0) * 60.0).clamp(-50.0, 50.0);
    MatchGrade {
        exposure_ev,
        temperature_k,
        saturation_pct,
        contrast_pct,
    }
}

// ── motion tracking from segmentation ────────────────────────────────

/// Centroid of a probability mask (`0..=255` bytes, row-major), as
/// shares of width/height, plus coverage (mean probability). `None`
/// when nothing passes `threshold` - a blank mask tracks nothing.
pub fn mask_centroid(
    mask: &[u8],
    width: u32,
    height: u32,
    threshold: u8,
) -> Option<(f64, f64, f64)> {
    if width == 0 || height == 0 || mask.len() < (width * height) as usize {
        return None;
    }
    let (mut sx, mut sy, mut sw) = (0f64, 0f64, 0f64);
    for y in 0..height {
        for x in 0..width {
            let v = mask[(y * width + x) as usize];
            if v >= threshold {
                let w = f64::from(v) / 255.0;
                sx += (f64::from(x) + 0.5) * w;
                sy += (f64::from(y) + 0.5) * w;
                sw += w;
            }
        }
    }
    if sw <= 1e-6 {
        return None;
    }
    Some((
        sx / sw / f64::from(width),
        sy / sw / f64::from(height),
        sw / f64::from(width * height),
    ))
}

/// One tracked position: timeline/content seconds and centroid shares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackPoint {
    /// Seconds.
    pub at: f64,
    /// Centroid across, share of width.
    pub x: f64,
    /// Centroid down, share of height.
    pub y: f64,
}

/// Exponential smoothing so mask jitter does not become keyframe jitter.
/// `alpha` 1 = raw, near 0 = very smooth.
pub fn smooth_track(points: &[TrackPoint], alpha: f64) -> Vec<TrackPoint> {
    let alpha = alpha.clamp(0.01, 1.0);
    let mut out: Vec<TrackPoint> = Vec::with_capacity(points.len());
    for point in points {
        match out.last() {
            None => out.push(*point),
            Some(prev) => out.push(TrackPoint {
                at: point.at,
                x: prev.x + (point.x - prev.x) * alpha,
                y: prev.y + (point.y - prev.y) * alpha,
            }),
        }
    }
    out
}

/// Decimate a track to keyframes: keep a point when it moved at least
/// `min_move` (share of frame) from the last kept one or `max_gap`
/// seconds passed; first and last always kept.
pub fn track_keys(points: &[TrackPoint], min_move: f64, max_gap: f64) -> Vec<TrackPoint> {
    let mut out: Vec<TrackPoint> = Vec::new();
    for point in points {
        let keep = match out.last() {
            None => true,
            Some(last) => {
                (point.x - last.x).hypot(point.y - last.y) >= min_move
                    || point.at - last.at >= max_gap
            }
        };
        if keep {
            out.push(*point);
        }
    }
    if let (Some(last), Some(kept)) = (points.last(), out.last())
        && kept.at != last.at
    {
        out.push(*last);
    }
    out
}

// ── highlight finder ─────────────────────────────────────────────────

/// One candidate window for a highlight, from local signals only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightWindow {
    /// Timeline seconds of the window's start.
    pub at: f64,
    /// Mean loudness in dBFS (`-60` silence .. `0` full scale).
    pub loudness_db: f64,
    /// Scene-change strength in the window, `0..=1`.
    pub scene_change: f64,
    /// Person/face presence share, `0..=1` (mask coverage proxy).
    pub face_presence: f64,
}

/// Score in `0..=1`: loudness dominates, then faces, then cuts.
pub fn highlight_score(window: &HighlightWindow) -> f64 {
    let loud = ((window.loudness_db + 45.0) / 35.0).clamp(0.0, 1.0);
    (0.5 * loud
        + 0.3 * window.face_presence.clamp(0.0, 1.0)
        + 0.2 * window.scene_change.clamp(0.0, 1.0))
    .clamp(0.0, 1.0)
}

/// The best `count` windows, at least `min_gap` seconds apart, in time
/// order. Greedy by score so a loud stretch cannot fill every slot.
pub fn pick_highlights(
    windows: &[HighlightWindow],
    count: usize,
    min_gap: f64,
) -> Vec<(HighlightWindow, f64)> {
    let mut ranked: Vec<(HighlightWindow, f64)> =
        windows.iter().map(|w| (*w, highlight_score(w))).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut picked: Vec<(HighlightWindow, f64)> = Vec::new();
    for candidate in ranked {
        if picked.len() >= count {
            break;
        }
        if picked
            .iter()
            .all(|(held, _)| (held.at - candidate.0.at).abs() >= min_gap)
        {
            picked.push(candidate);
        }
    }
    picked.sort_by(|a, b| a.0.at.total_cmp(&b.0.at));
    picked
}

// ── chapters / scene description ─────────────────────────────────────

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "this", "that", "you", "your", "are", "was", "were", "have",
    "has", "had", "will", "would", "can", "could", "should", "from", "into", "about", "what",
    "when", "where", "which", "there", "their", "them", "then", "than", "but", "not", "all", "any",
    "one", "two", "get", "got", "just", "like", "more", "very", "really", "going", "know", "think",
    "look", "see", "now", "out", "how", "why", "who", "its", "it's", "i'm", "don't", "didn't",
    "that's", "there's",
];

/// Keywords of a caption line: lower-cased words of 3+ letters, minus
/// stopwords, most frequent first, each once.
pub fn keywords(text: &str, max: usize) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for raw in text.split(|c: char| !c.is_alphanumeric() && c != '\'') {
        let word = raw.trim_matches('\'').to_lowercase();
        if word.chars().count() < 3 || STOPWORDS.contains(&word.as_str()) {
            continue;
        }
        match counts.iter_mut().find(|(held, _)| *held == word) {
            Some((_, n)) => *n += 1,
            None => counts.push((word, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    counts.into_iter().take(max).map(|(word, _)| word).collect()
}

fn title_case(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// A chapter name from the words spoken in it; `Chapter N` when the
/// captions say nothing usable. This is keyword extraction, not a
/// language model - the name is only as good as the captions.
pub fn chapter_name(caption_text: &str, index: usize) -> String {
    let words = keywords(caption_text, 3);
    if words.is_empty() {
        format!("Chapter {}", index + 1)
    } else {
        words
            .iter()
            .map(|w| title_case(w))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Chapters from scene cuts plus captions: each cut starts a chapter,
/// named from caption text starting within it (timeline seconds).
/// Returns `(at, name)` in order, first chapter at `start`.
pub fn chapters_from_scenes(
    start: f64,
    cuts: &[f64],
    captions: &[(f64, String)],
) -> Vec<(f64, String)> {
    let mut starts: Vec<f64> = vec![start];
    for cut in cuts {
        if *cut > start + 1.0 && starts.last().is_none_or(|last| cut - last >= 5.0) {
            starts.push(*cut);
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, at)| {
            let until = starts.get(i + 1).copied().unwrap_or(f64::MAX);
            let text: Vec<&str> = captions
                .iter()
                .filter(|(when, _)| *when >= *at && *when < until)
                .map(|(_, text)| text.as_str())
                .collect();
            (*at, chapter_name(&text.join(" "), i))
        })
        .collect()
}

// ── B-roll suggestions ───────────────────────────────────────────────

/// A library clip that might illustrate a caption segment.
#[derive(Clone, Debug, PartialEq)]
pub struct BrollSuggestion {
    /// Library clip name.
    pub name: String,
    /// Match score, higher is better.
    pub score: f64,
}

/// Rank library clips by keyword overlap between the caption segment and
/// the clip's name, preferring clips long enough for `needed_secs`.
/// Local filename matching only - it cannot see inside the clips.
pub fn suggest_broll(
    caption_text: &str,
    library: &[(String, f64)],
    needed_secs: f64,
    max: usize,
) -> Vec<BrollSuggestion> {
    let wanted: HashSet<String> = keywords(caption_text, 12).into_iter().collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<BrollSuggestion> = library
        .iter()
        .filter_map(|(name, duration)| {
            let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
            let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
            let words: HashSet<String> = keywords(&stem.replace(['-', '_'], " "), 16)
                .into_iter()
                .collect();
            let overlap = wanted.intersection(&words).count();
            if overlap == 0 {
                return None;
            }
            let mut score = overlap as f64 / wanted.len() as f64;
            if *duration >= needed_secs && needed_secs > 0.0 {
                score += 0.15;
            }
            Some(BrollSuggestion {
                name: name.clone(),
                score,
            })
        })
        .collect();
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    scored.truncate(max);
    scored
}

// ── lip-sync check ───────────────────────────────────────────────────

/// Pearson correlation of two equal-rate series, `None` when either is
/// flat or too short to mean anything.
pub fn correlation(a: &[f64], b: &[f64]) -> Option<f64> {
    let n = a.len().min(b.len());
    if n < 8 {
        return None;
    }
    let (a, b) = (&a[..n], &b[..n]);
    let mean = |s: &[f64]| s.iter().sum::<f64>() / n as f64;
    let (ma, mb) = (mean(a), mean(b));
    let (mut cov, mut va, mut vb) = (0.0, 0.0, 0.0);
    for i in 0..n {
        cov += (a[i] - ma) * (b[i] - mb);
        va += (a[i] - ma).powi(2);
        vb += (b[i] - mb).powi(2);
    }
    if va <= 1e-12 || vb <= 1e-12 {
        return None;
    }
    Some((cov / (va.sqrt() * vb.sqrt())).clamp(-1.0, 1.0))
}

/// Lip-sync estimate: correlate the audio onset envelope with
/// mouth-region motion over small lags. Returns `(score, lag_samples)`
/// for the best lag; a positive lag means motion follows audio late.
/// A correlation of envelopes, not a phoneme/viseme model.
pub fn lip_sync_score(
    audio_onsets: &[f64],
    mouth_motion: &[f64],
    max_lag: usize,
) -> Option<(f64, i32)> {
    let mut best: Option<(f64, i32)> = None;
    for lag in -(max_lag as i32)..=(max_lag as i32) {
        let (a, b): (&[f64], &[f64]) = if lag >= 0 {
            let lag = lag as usize;
            if lag >= mouth_motion.len() {
                continue;
            }
            (audio_onsets, &mouth_motion[lag..])
        } else {
            let lag = (-lag) as usize;
            if lag >= audio_onsets.len() {
                continue;
            }
            (&audio_onsets[lag..], mouth_motion)
        };
        if let Some(score) = correlation(a, b)
            && best.is_none_or(|(held, _)| score > held)
        {
            best = Some((score, lag));
        }
    }
    best
}

/// Onset envelope from peak amplitudes: positive rises only.
pub fn onset_envelope(peaks: &[f64]) -> Vec<f64> {
    peaks.windows(2).map(|w| (w[1] - w[0]).max(0.0)).collect()
}

// ── model manager catalogue ──────────────────────────────────────────

/// Size level a model is offered at in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelLevel {
    /// Smallest/fastest.
    Small,
    /// Balanced.
    Medium,
    /// Largest/best quality.
    Large,
}

impl ModelLevel {
    /// Level name for Settings.
    pub fn label(self) -> &'static str {
        match self {
            ModelLevel::Small => "Small",
            ModelLevel::Medium => "Medium",
            ModelLevel::Large => "Large",
        }
    }
    /// Level by download size, for models with a single size.
    pub fn for_bytes(bytes: u64) -> ModelLevel {
        match bytes {
            0..=30_000_000 => ModelLevel::Small,
            30_000_001..=200_000_000 => ModelLevel::Medium,
            _ => ModelLevel::Large,
        }
    }
}

/// One downloadable model as Settings lists it. `ram_mb`, `speed` and
/// `quality` are estimates for choosing, marked as such in the UI;
/// `bytes`/`sha256`/`upstream` are the real table values.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogEntry {
    /// Feature the model serves ("Captions", "Background removal", ...).
    pub feature: &'static str,
    /// Size level.
    pub level: ModelLevel,
    /// Library clip name.
    pub name: String,
    /// File name on disk / on the mirror.
    pub file: String,
    /// Download size.
    pub bytes: u64,
    /// Expected digest, when known.
    pub sha256: Option<&'static str>,
    /// Original source URL.
    pub upstream: String,
    /// Estimated RAM while running, MB.
    pub ram_mb: u64,
    /// Estimated speed note ("Fast", "Balanced", "Slow, best quality").
    pub speed: &'static str,
    /// Quality pips, 1..=5.
    pub quality: i32,
    /// Folder under the app data dir the file lives in.
    pub folder: &'static str,
}

/// Whisper sizes exactly as `concat-speech`'s transcribe table and
/// `models/manifest.toml` record them (id, label, bytes, sha256).
const WHISPER: &[(&str, &str, u64, &str, ModelLevel, i32)] = &[
    (
        "tiny.en",
        "Whisper Tiny (English)",
        77_704_715,
        "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f",
        ModelLevel::Small,
        2,
    ),
    (
        "tiny",
        "Whisper Tiny (Multilingual)",
        77_691_713,
        "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
        ModelLevel::Small,
        2,
    ),
    (
        "base.en",
        "Whisper Base (English)",
        147_964_211,
        "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002",
        ModelLevel::Medium,
        3,
    ),
    (
        "base",
        "Whisper Base (Multilingual)",
        147_951_465,
        "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        ModelLevel::Medium,
        3,
    ),
    (
        "small.en",
        "Whisper Small (English)",
        487_614_201,
        "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d",
        ModelLevel::Large,
        4,
    ),
    (
        "small",
        "Whisper Small (Multilingual)",
        487_601_967,
        "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        ModelLevel::Large,
        4,
    ),
];

/// The whisper.cpp commit the digests were taken at (transcribe.rs).
const WHISPER_COMMIT: &str = "5359861c739e955e79d9a303bcbc70fb988958b1";

fn vision_feature(id: concat_vision::ModelId) -> (&'static str, &'static str, i32) {
    use concat_vision::ModelId;
    match id {
        ModelId::Person => ("Background removal (person)", "Balanced", 4),
        ModelId::Object => ("Background removal (object)", "Slow, best quality", 5),
        ModelId::BrushEncoder | ModelId::BrushDecoder => ("Smart brush cutout", "Balanced", 4),
        ModelId::Enhance => ("Enhance / AI upscale", "Balanced", 4),
        ModelId::SpleeterVocals | ModelId::SpleeterAccompaniment => {
            ("Voice isolation (music)", "Balanced", 4)
        }
    }
}

/// Every model Settings can offer, by feature. Vision entries are read
/// from the vision crate's own table; whisper entries mirror speech's.
/// Downloads happen only on an explicit click (the existing fetch path
/// verifies sha256); everything runs offline once installed.
pub fn model_catalog() -> Vec<CatalogEntry> {
    let mut entries: Vec<CatalogEntry> = concat_vision::models::MODELS
        .iter()
        .map(|spec| {
            let (feature, speed, quality) = vision_feature(spec.id);
            CatalogEntry {
                feature,
                level: ModelLevel::for_bytes(spec.bytes),
                name: spec.id.name().to_owned(),
                file: spec.file.to_owned(),
                bytes: spec.bytes,
                sha256: Some(spec.sha256),
                upstream: spec.upstream.to_owned(),
                // Weights plus activations: roughly 3x the file, floor 128 MB.
                ram_mb: (spec.bytes * 3 / 1_000_000).max(128),
                speed,
                quality,
                folder: "cutout-models",
            }
        })
        .collect();
    for (id, label, bytes, sha256, level, quality) in WHISPER {
        entries.push(CatalogEntry {
            feature: "Captions (Whisper)",
            level: *level,
            name: (*label).to_owned(),
            file: format!("ggml-{id}.bin"),
            bytes: *bytes,
            sha256: Some(sha256),
            upstream: format!(
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/{WHISPER_COMMIT}/ggml-{id}.bin"
            ),
            ram_mb: (bytes * 2 / 1_000_000).max(256),
            speed: match level {
                ModelLevel::Small => "Fast",
                ModelLevel::Medium => "Balanced",
                ModelLevel::Large => "Slow, best quality",
            },
            quality: *quality,
            folder: "whisper-models",
        });
    }
    entries
}

/// "178 MB" / "1.2 GB" for a byte count.
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{} MB", bytes / 1_000_000)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

/// The catalogue entry a selected level picks for a feature: the entry
/// at that level, else the nearest level available.
pub fn entry_for_level<'a>(
    entries: &'a [CatalogEntry],
    feature: &str,
    level: ModelLevel,
) -> Option<&'a CatalogEntry> {
    let rank = |l: ModelLevel| -> i32 {
        match l {
            ModelLevel::Small => 0,
            ModelLevel::Medium => 1,
            ModelLevel::Large => 2,
        }
    };
    entries
        .iter()
        .filter(|entry| entry.feature == feature)
        .min_by_key(|entry| (rank(entry.level) - rank(level)).abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(mean: [f64; 3], std_dev: [f64; 3]) -> FrameStats {
        FrameStats {
            mean,
            std_dev,
            pixels: 100,
        }
    }

    #[test]
    fn stats_read_rgba() {
        let frame = [255, 0, 0, 255, 0, 0, 255, 255];
        let s = stats_from_rgba(&frame, 1);
        assert_eq!(s.pixels, 2);
        assert!((s.mean[0] - 0.5).abs() < 1e-9);
        assert!((s.std_dev[0] - 0.5).abs() < 1e-9);
        assert_eq!(stats_from_rgba(&[], 1).pixels, 0);
    }

    #[test]
    fn colour_match_moves_towards_reference_and_clamps() {
        let dark_cool = stats([0.2, 0.25, 0.35], [0.1, 0.1, 0.1]);
        let bright_warm = stats([0.55, 0.45, 0.3], [0.2, 0.18, 0.15]);
        let grade = colour_match(&dark_cool, &bright_warm);
        assert!(grade.exposure_ev > 0.3, "{grade:?}");
        assert!(grade.temperature_k < 6500.0, "{grade:?}");
        assert!(grade.contrast_pct > 0.0, "{grade:?}");
        let same = colour_match(&dark_cool, &dark_cool);
        assert!(same.exposure_ev.abs() < 0.01);
        assert!((same.temperature_k - 6500.0).abs() < 1.0);
        let wild = colour_match(&stats([0.0; 3], [0.0; 3]), &stats([1.0; 3], [0.5; 3]));
        assert!(wild.exposure_ev <= 2.0 && wild.temperature_k >= 3200.0);
    }

    #[test]
    fn centroid_finds_the_subject() {
        // 4x2 mask, subject on the right half.
        let mask = [0, 0, 255, 255, 0, 0, 255, 255];
        let (x, y, coverage) = mask_centroid(&mask, 4, 2, 128).expect("subject");
        assert!((x - 0.75).abs() < 0.01);
        assert!((y - 0.5).abs() < 0.01);
        assert!((coverage - 0.5).abs() < 0.01);
        assert!(mask_centroid(&[0; 8], 4, 2, 128).is_none());
        assert!(mask_centroid(&mask, 0, 2, 128).is_none());
    }

    #[test]
    fn track_smoothing_and_keys() {
        let points: Vec<TrackPoint> = (0..11)
            .map(|i| TrackPoint {
                at: i as f64 * 0.1,
                x: 0.5 + i as f64 * 0.01,
                y: 0.5,
            })
            .collect();
        let smoothed = smooth_track(&points, 0.5);
        assert!(smoothed[10].x < points[10].x);
        let keys = track_keys(&points, 0.025, 10.0);
        assert!(keys.len() < points.len() && keys.len() >= 3);
        assert_eq!(keys.first().unwrap().at, 0.0);
        assert_eq!(keys.last().unwrap().at, 1.0);
    }

    #[test]
    fn highlights_pick_loud_face_windows_apart() {
        let windows = vec![
            HighlightWindow {
                at: 0.0,
                loudness_db: -40.0,
                scene_change: 0.0,
                face_presence: 0.0,
            },
            HighlightWindow {
                at: 10.0,
                loudness_db: -12.0,
                scene_change: 0.5,
                face_presence: 0.9,
            },
            HighlightWindow {
                at: 12.0,
                loudness_db: -11.0,
                scene_change: 0.5,
                face_presence: 0.9,
            },
            HighlightWindow {
                at: 40.0,
                loudness_db: -14.0,
                scene_change: 0.2,
                face_presence: 0.5,
            },
        ];
        let picked = pick_highlights(&windows, 2, 8.0);
        assert_eq!(picked.len(), 2);
        assert!(picked[0].0.at == 10.0 || picked[0].0.at == 12.0);
        assert_eq!(picked[1].0.at, 40.0);
        assert!(highlight_score(&windows[1]) > highlight_score(&windows[0]));
    }

    #[test]
    fn chapters_name_from_captions() {
        let captions = vec![
            (1.0, "today we cook pasta with fresh tomatoes".to_owned()),
            (20.0, "now the garden tour and the roses".to_owned()),
        ];
        let chapters = chapters_from_scenes(0.0, &[18.0], &captions);
        assert_eq!(chapters.len(), 2);
        assert!(chapters[0].1.contains("Pasta") || chapters[0].1.contains("Cook"));
        assert!(chapters[1].1.contains("Garden"));
        assert_eq!(chapter_name("", 2), "Chapter 3");
        assert_eq!(keywords("the cat and the cat sat", 2), vec!["cat", "sat"]);
    }

    #[test]
    fn broll_matches_library_names() {
        let library = vec![
            ("beach-sunset.mp4".to_owned(), 12.0),
            ("city-traffic.mp4".to_owned(), 8.0),
        ];
        let found = suggest_broll("a beach at sunset", &library, 5.0, 3);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "beach-sunset.mp4");
        assert!(suggest_broll("quantum physics", &library, 5.0, 3).is_empty());
    }

    #[test]
    fn lip_sync_correlates_envelopes() {
        let audio: Vec<f64> = (0..40).map(|i| ((i % 8) as f64) / 8.0).collect();
        let mut motion = vec![0.0; 2];
        motion.extend_from_slice(&audio[..38]);
        let (score, lag) = lip_sync_score(&audio, &motion, 4).expect("score");
        assert!(score > 0.9, "{score}");
        assert_eq!(lag, 2);
        assert!(correlation(&[1.0; 16], &audio[..16]).is_none());
        assert_eq!(onset_envelope(&[0.1, 0.5, 0.2]), vec![0.4, 0.0]);
    }

    #[test]
    fn catalogue_is_real_and_levelled() {
        let catalog = model_catalog();
        // 7 vision models + 6 whisper sizes, all with checksums.
        assert_eq!(catalog.len(), 13);
        assert!(
            catalog
                .iter()
                .all(|e| e.sha256.is_some_and(|s| s.len() == 64))
        );
        assert!(catalog.iter().all(|e| e.bytes > 0 && e.ram_mb >= 128));
        let person = catalog
            .iter()
            .find(|e| e.file == "rvm-mobilenetv3.onnx")
            .expect("person model");
        assert_eq!(person.bytes, 14_975_696);
        assert_eq!(person.level, ModelLevel::Small);
        let whisper = entry_for_level(&catalog, "Captions (Whisper)", ModelLevel::Large)
            .expect("large whisper");
        assert!(whisper.file.starts_with("ggml-small"));
        assert_eq!(format_bytes(178_648_008), "178 MB");
        assert_eq!(ModelLevel::for_bytes(500_000_000), ModelLevel::Large);
    }
}

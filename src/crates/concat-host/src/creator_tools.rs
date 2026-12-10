// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Creator batch tools: the pure logic behind platform export presets,
//! a background export queue, export ranges, beat markers, jump-cut
//! punch-in zooms, text-animation and counter/progress/timer generators,
//! original generated stickers, a thumbnail text overlay, an animated
//! GIF writer, and offline glossary caption translation.
//!
//! Everything here is deterministic and window-free so it can be tested
//! without a render. Nothing here touches the network: translation is a
//! small built-in glossary (see [`translate`]) and is labelled as such.

use std::collections::VecDeque;

// ── Platform export presets ─────────────────────────────────────────────

/// One ready-made export shape for a platform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlatformPreset {
    /// Stable id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Frame width.
    pub width: u32,
    /// Frame height.
    pub height: u32,
    /// Frames per second.
    pub fps: u32,
    /// Target video bitrate, kbps (0 for GIF, which has none).
    pub bitrate_kbps: u32,
    /// File extension/container.
    pub container: &'static str,
    /// Animated GIF rather than video.
    pub gif: bool,
}

/// Every platform preset, in picker order.
pub const PLATFORM_PRESETS: &[PlatformPreset] = &[
    PlatformPreset {
        id: "youtube",
        name: "YouTube",
        width: 1920,
        height: 1080,
        fps: 30,
        bitrate_kbps: 8000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "youtube-4k",
        name: "YouTube 4K",
        width: 3840,
        height: 2160,
        fps: 30,
        bitrate_kbps: 40000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "shorts",
        name: "YouTube Shorts",
        width: 1080,
        height: 1920,
        fps: 30,
        bitrate_kbps: 8000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "reels",
        name: "Instagram Reels",
        width: 1080,
        height: 1920,
        fps: 30,
        bitrate_kbps: 6000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "tiktok",
        name: "TikTok",
        width: 1080,
        height: 1920,
        fps: 30,
        bitrate_kbps: 6000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "x",
        name: "X",
        width: 1920,
        height: 1080,
        fps: 30,
        bitrate_kbps: 6000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "x-square",
        name: "X Square",
        width: 1080,
        height: 1080,
        fps: 30,
        bitrate_kbps: 6000,
        container: "mp4",
        gif: false,
    },
    PlatformPreset {
        id: "gif",
        name: "GIF",
        width: 640,
        height: 360,
        fps: 12,
        bitrate_kbps: 0,
        container: "gif",
        gif: true,
    },
];

/// The preset with this id, if any.
pub fn platform_preset(id: &str) -> Option<&'static PlatformPreset> {
    PLATFORM_PRESETS.iter().find(|p| p.id == id)
}

/// The preset's frame fitted to a timeline aspect: vertical presets keep
/// their shape; a landscape timeline exported for Shorts is reframed to
/// the preset's own size (the renderer covers/crops as it does for any
/// size change). Even dimensions always.
pub fn preset_frame(preset: &PlatformPreset) -> (u32, u32) {
    (preset.width & !1, preset.height & !1)
}

// ── Export range ────────────────────────────────────────────────────────

/// A selected span of the timeline to export, seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportRange {
    /// Range start, seconds.
    pub start: f64,
    /// Range end, seconds.
    pub end: f64,
}

impl ExportRange {
    /// Clamped to `[0, duration]`, at least one frame at 30 fps long;
    /// `None` when nothing of it lies on the timeline.
    pub fn clamped(start: f64, end: f64, duration: f64) -> Option<ExportRange> {
        if !start.is_finite() || !end.is_finite() || duration <= 0.0 {
            return None;
        }
        let (lo, hi) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let start = lo.clamp(0.0, duration);
        let end = hi.clamp(0.0, duration);
        (end - start >= 1.0 / 30.0).then_some(ExportRange { start, end })
    }
    /// Range length, seconds.
    pub fn len(&self) -> f64 {
        self.end - self.start
    }
    /// A clip's overlap with the range, shifted so the range starts at
    /// zero: `(new_start, new_duration, source_trim)`, or `None` when
    /// the clip lies wholly outside.
    pub fn clip_overlap(&self, start: f64, duration: f64) -> Option<(f64, f64, f64)> {
        let from = start.max(self.start);
        let to = (start + duration).min(self.end);
        (to > from).then_some((from - self.start, to - from, from - start))
    }
}

// ── Background export queue ─────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Where a queued export stands.
pub enum QueueStatus {
    /// Queued.
    Queued,
    /// Running.
    Running,
    /// Done.
    Done,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

/// One queued export: a label (sequence · preset), its progress and fate.
/// The payload (a flattened request snapshot) is the caller's; the queue
/// only orders, reports and cancels, so editing can go on while it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct QueueJob {
    /// Queue-unique id.
    pub id: u64,
    /// What it is, for display.
    pub label: String,
    /// Its state.
    pub status: QueueStatus,
    /// 0..=1 while running.
    pub progress: f32,
    /// Result or failure message.
    pub message: String,
}

/// A FIFO of exports run one at a time in the background.
#[derive(Clone, Debug, Default)]
pub struct ExportQueue {
    jobs: VecDeque<QueueJob>,
    next_id: u64,
}

impl ExportQueue {
    /// An empty queue.
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds a job; returns its id.
    pub fn enqueue(&mut self, label: impl Into<String>) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.jobs.push_back(QueueJob {
            id,
            label: label.into(),
            status: QueueStatus::Queued,
            progress: 0.0,
            message: String::new(),
        });
        id
    }
    /// Every job, oldest first.
    pub fn jobs(&self) -> impl Iterator<Item = &QueueJob> {
        self.jobs.iter()
    }
    /// The running job, if any.
    pub fn running(&self) -> Option<&QueueJob> {
        self.jobs.iter().find(|j| j.status == QueueStatus::Running)
    }
    /// Queued plus running jobs.
    pub fn pending(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| matches!(j.status, QueueStatus::Queued | QueueStatus::Running))
            .count()
    }
    /// Starts the next queued job when none is running; its id, if any.
    pub fn start_next(&mut self) -> Option<u64> {
        if self.running().is_some() {
            return None;
        }
        let job = self
            .jobs
            .iter_mut()
            .find(|j| j.status == QueueStatus::Queued)?;
        job.status = QueueStatus::Running;
        Some(job.id)
    }
    /// Records a running job's progress.
    pub fn report(&mut self, id: u64, progress: f32) {
        if let Some(job) = self
            .jobs
            .iter_mut()
            .find(|j| j.id == id && j.status == QueueStatus::Running)
        {
            job.progress = progress.clamp(0.0, 1.0);
        }
    }
    /// Marks a job done or failed.
    pub fn finish(&mut self, id: u64, ok: bool, message: impl Into<String>) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            job.status = if ok {
                QueueStatus::Done
            } else {
                QueueStatus::Failed
            };
            job.progress = if ok { 1.0 } else { job.progress };
            job.message = message.into();
        }
    }
    /// Cancels a queued job outright; a running one is marked cancelled
    /// and the caller stops its render through its own flag. Returns
    /// whether the job was the running one.
    pub fn cancel(&mut self, id: u64) -> bool {
        match self.jobs.iter_mut().find(|j| j.id == id) {
            Some(job) if matches!(job.status, QueueStatus::Queued | QueueStatus::Running) => {
                let was_running = job.status == QueueStatus::Running;
                job.status = QueueStatus::Cancelled;
                was_running
            }
            _ => false,
        }
    }
    /// Cancels every queued and running job.
    pub fn cancel_all(&mut self) {
        for job in &mut self.jobs {
            if matches!(job.status, QueueStatus::Queued | QueueStatus::Running) {
                job.status = QueueStatus::Cancelled;
            }
        }
    }
    /// Drops finished jobs, keeping queued and running ones.
    pub fn clear_finished(&mut self) {
        self.jobs
            .retain(|j| matches!(j.status, QueueStatus::Queued | QueueStatus::Running));
    }
}

// ── Beat markers ────────────────────────────────────────────────────────

/// Markers to add from detected beats: `(seconds, name)`, skipping any
/// beat within `near` seconds of an existing marker, capped so a long
/// song cannot flood the timeline. Bars are named as bars.
pub fn beat_markers(
    beats: &[(f64, bool)],
    existing: &[f64],
    near: f64,
    cap: usize,
) -> Vec<(f64, String)> {
    let mut out: Vec<(f64, String)> = Vec::new();
    let (mut beat_no, mut bar_no) = (0usize, 0usize);
    for &(at, bar) in beats {
        if bar {
            bar_no += 1;
        } else {
            beat_no += 1;
        }
        if !at.is_finite() || at < 0.0 || out.len() >= cap {
            continue;
        }
        if existing.iter().any(|e| (e - at).abs() <= near)
            || out.iter().any(|(e, _)| (e - at).abs() <= near)
        {
            continue;
        }
        out.push((
            at,
            if bar {
                format!("Bar {bar_no}")
            } else {
                format!("Beat {}", beat_no + bar_no)
            },
        ));
    }
    out
}

// ── Jump-cut zoom assistant ─────────────────────────────────────────────

/// Punch-in scales for consecutive clips: alternate the clip's own scale
/// and that scale times `punch`, so each cut (or silence-removal join)
/// visibly reframes. `first_punched` starts on the punch instead.
pub fn jump_cut_scales(base_scales: &[f64], punch: f64, first_punched: bool) -> Vec<f64> {
    let punch = if punch.is_finite() {
        punch.clamp(1.0, 2.0)
    } else {
        1.15
    };
    base_scales
        .iter()
        .enumerate()
        .map(|(i, base)| {
            let base = if base.is_finite() && *base > 0.0 {
                *base
            } else {
                1.0
            };
            if (i % 2 == 1) != first_punched {
                base * punch
            } else {
                base
            }
        })
        .collect()
}

// ── Text animation presets & generators ─────────────────────────────────

/// A text entrance, as numbers at progress `t` (0..=1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextAnim {
    /// Opacity 0..=1.
    pub opacity: f64,
    /// Offset as a share of frame height, down positive.
    pub offset_y: f64,
    /// Offset as a share of frame width.
    pub offset_x: f64,
    /// Size multiplier.
    pub scale: f64,
    /// Share of the words shown (typewriter), 0..=1.
    pub reveal: f64,
}

/// Text entrance preset ids.
pub const TEXT_ANIM_PRESETS: &[&str] = &[
    "fade",
    "rise",
    "drop",
    "slide-left",
    "slide-right",
    "pop",
    "bounce",
    "typewriter",
    "zoom",
];

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

/// A preset's numbers at progress `t`.
pub fn text_anim(preset: &str, t: f64) -> TextAnim {
    let t = t.clamp(0.0, 1.0);
    let e = ease_out(t);
    let base = TextAnim {
        opacity: 1.0,
        offset_y: 0.0,
        offset_x: 0.0,
        scale: 1.0,
        reveal: 1.0,
    };
    match preset {
        "fade" => TextAnim { opacity: e, ..base },
        "rise" => TextAnim {
            opacity: e,
            offset_y: 0.06 * (1.0 - e),
            ..base
        },
        "drop" => TextAnim {
            opacity: e,
            offset_y: -0.06 * (1.0 - e),
            ..base
        },
        "slide-left" => TextAnim {
            opacity: e,
            offset_x: -0.08 * (1.0 - e),
            ..base
        },
        "slide-right" => TextAnim {
            opacity: e,
            offset_x: 0.08 * (1.0 - e),
            ..base
        },
        "pop" => TextAnim {
            opacity: e.min(1.0),
            scale: 1.0 - 0.4 * (1.0 - e) + 0.12 * (t * std::f64::consts::PI).sin(),
            ..base
        },
        "bounce" => {
            let y = -0.08 * (1.0 - t) * (t * std::f64::consts::PI * 2.0).sin().abs();
            TextAnim {
                opacity: e,
                offset_y: y,
                ..base
            }
        }
        "typewriter" => TextAnim { reveal: t, ..base },
        "zoom" => TextAnim {
            opacity: e,
            scale: 1.6 - 0.6 * e,
            ..base
        },
        _ => base,
    }
}

/// Characters of `text` a typewriter reveal shows at progress `t`.
pub fn typewriter_text(text: &str, t: f64) -> String {
    let count = text.chars().count();
    let shown = (count as f64 * t.clamp(0.0, 1.0)).round() as usize;
    text.chars().take(shown.min(count)).collect()
}

/// An animated counter's text at progress `t`: counts `from`→`to`,
/// eased, with thousands separators and an optional suffix.
pub fn counter_text(from: f64, to: f64, t: f64, suffix: &str) -> String {
    let value = from + (to - from) * ease_out(t.clamp(0.0, 1.0));
    let whole = value.round() as i64;
    let digits = whole.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}{suffix}", if whole < 0 { "-" } else { "" })
}

/// A timer's text `seconds` in (or counting down when negative time is
/// passed as `total - elapsed` by the caller): `M:SS`, `H:MM:SS` past an hour.
pub fn timer_text(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A progress bar as text blocks plus percent, at progress `t`.
pub fn progress_text(t: f64, cells: usize) -> String {
    let t = t.clamp(0.0, 1.0);
    let filled = (cells as f64 * t).round() as usize;
    format!(
        "{}{} {}%",
        "█".repeat(filled.min(cells)),
        "░".repeat(cells.saturating_sub(filled)),
        (t * 100.0).round() as u32
    )
}

// ── Original generated stickers ─────────────────────────────────────────

/// A generated sticker: an original SVG (shapes and a word), drawn by
/// this code - no third-party artwork.
#[derive(Clone, Debug, PartialEq)]
pub struct Sticker {
    /// Stable id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// The SVG artwork.
    pub svg: String,
}

fn burst_svg(word: &str, fill: &str) -> String {
    let mut points = String::new();
    for i in 0..24 {
        let angle = i as f64 * std::f64::consts::PI / 12.0;
        let r = if i % 2 == 0 { 118.0 } else { 92.0 };
        points.push_str(&format!(
            "{:.1},{:.1} ",
            128.0 + r * angle.cos(),
            128.0 + r * angle.sin()
        ));
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\">\
         <polygon points=\"{points}\" fill=\"{fill}\" stroke=\"#ffffff\" stroke-width=\"8\"/>\
         <text x=\"128\" y=\"146\" text-anchor=\"middle\" font-family=\"sans-serif\" \
         font-weight=\"900\" font-size=\"52\" fill=\"#ffffff\">{word}</text></svg>"
    )
}

fn badge_svg(word: &str, fill: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\">\
         <circle cx=\"128\" cy=\"128\" r=\"112\" fill=\"{fill}\" stroke=\"#ffffff\" stroke-width=\"10\"/>\
         <text x=\"128\" y=\"146\" text-anchor=\"middle\" font-family=\"sans-serif\" \
         font-weight=\"900\" font-size=\"48\" fill=\"#ffffff\">{word}</text></svg>"
    )
}

/// The original generated sticker set.
pub fn generated_stickers() -> Vec<Sticker> {
    vec![
        Sticker { id: "wow", name: "WOW burst", svg: burst_svg("WOW", "#e63946") },
        Sticker { id: "new", name: "NEW burst", svg: burst_svg("NEW", "#2a9d8f") },
        Sticker { id: "sale", name: "SALE burst", svg: burst_svg("SALE", "#f4a261") },
        Sticker { id: "ok", name: "OK badge", svg: badge_svg("OK", "#4361ee") },
        Sticker { id: "yes", name: "YES badge", svg: badge_svg("YES", "#06d6a0") },
        Sticker { id: "no", name: "NO badge", svg: badge_svg("NO", "#6c757d") },
        Sticker {
            id: "heart",
            name: "Heart",
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\">\
                  <path d=\"M128 228C60 170 28 128 28 84c0-32 24-52 50-52 22 0 40 12 50 30 \
                  10-18 28-30 50-30 26 0 50 20 50 52 0 44-32 86-100 144z\" fill=\"#ef476f\" \
                  stroke=\"#ffffff\" stroke-width=\"8\"/></svg>"
                .to_owned(),
        },
        Sticker {
            id: "arrow",
            name: "Arrow",
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\">\
                  <path d=\"M20 108h130V60l86 68-86 68v-48H20z\" fill=\"#ffd60a\" \
                  stroke=\"#ffffff\" stroke-width=\"8\"/></svg>"
                .to_owned(),
        },
        Sticker {
            id: "star",
            name: "Star",
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\">\
                  <path d=\"M128 16l34 74 80 10-58 56 14 80-70-38-70 38 14-80-58-56 80-10z\" \
                  fill=\"#ffb703\" stroke=\"#ffffff\" stroke-width=\"8\"/></svg>"
                .to_owned(),
        },
        Sticker {
            id: "check",
            name: "Check",
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\">\
                  <circle cx=\"128\" cy=\"128\" r=\"112\" fill=\"#06d6a0\" stroke=\"#ffffff\" stroke-width=\"10\"/>\
                  <path d=\"M72 132l38 38 74-84\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"24\" \
                  stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>"
                .to_owned(),
        },
    ]
}

/// Whether a file is a sticker/GIF the library imports as one.
pub fn is_sticker_file(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("gif" | "webp" | "png" | "svg" | "apng")
    )
}

// ── Animated GIF writer ─────────────────────────────────────────────────

/// Writes RGBA frames as a looping animated GIF89a with a fixed 3-3-2
/// palette (256 colours). Frames are `(width, height, rgba)`; all must
/// share the first frame's size. `delay_cs` is per-frame, centiseconds.
pub fn write_gif(frames: &[(u32, u32, &[u8])], delay_cs: u16) -> Option<Vec<u8>> {
    let &(width, height, _) = frames.first()?;
    if width == 0 || height == 0 || width > 0xffff || height > 0xffff {
        return None;
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&(width as u16).to_le_bytes());
    out.extend_from_slice(&(height as u16).to_le_bytes());
    out.extend_from_slice(&[0xf7, 0, 0]); // 256-colour global table
    for i in 0..256u32 {
        let (r, g, b) = ((i >> 5) & 7, (i >> 2) & 7, i & 3);
        out.extend_from_slice(&[
            (r * 255 / 7) as u8,
            (g * 255 / 7) as u8,
            (b * 255 / 3) as u8,
        ]);
    }
    // Loop forever.
    out.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00");
    for &(w, h, rgba) in frames {
        if w != width || h != height || rgba.len() < (w * h * 4) as usize {
            return None;
        }
        out.extend_from_slice(&[0x21, 0xf9, 4, 0]);
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.push(0x2c);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&(width as u16).to_le_bytes());
        out.extend_from_slice(&(height as u16).to_le_bytes());
        out.push(0);
        let indices: Vec<u8> = rgba
            .chunks_exact(4)
            .take((w * h) as usize)
            .map(|px| ((px[0] >> 5) << 5) | ((px[1] >> 5) << 2) | (px[2] >> 6))
            .collect();
        out.push(8); // LZW minimum code size
        let compressed = gif_lzw(&indices);
        for chunk in compressed.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0);
    }
    out.push(0x3b);
    Some(out)
}

/// GIF-variant LZW over 8-bit indices.
fn gif_lzw(indices: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut emit = |out: &mut Vec<u8>, code: u32, size: u32| {
        acc |= code << bits;
        bits += size;
        while bits >= 8 {
            out.push((acc & 0xff) as u8);
            acc >>= 8;
            bits -= 8;
        }
    };
    // Dictionary keyed by (prefix code, next byte).
    let mut dict: std::collections::HashMap<(u32, u8), u32> = std::collections::HashMap::new();
    let (clear, eoi) = (256u32, 257u32);
    let mut next = 258u32;
    let mut size = 9u32;
    emit(&mut out, clear, size);
    let mut prefix: Option<u32> = None;
    for &byte in indices {
        match prefix {
            None => prefix = Some(u32::from(byte)),
            Some(p) => {
                if let Some(&code) = dict.get(&(p, byte)) {
                    prefix = Some(code);
                } else {
                    emit(&mut out, p, size);
                    if next < 4096 {
                        dict.insert((p, byte), next);
                        next += 1;
                        if next - 1 >= (1 << size) && size < 12 {
                            size += 1;
                        }
                    } else {
                        emit(&mut out, clear, size);
                        dict.clear();
                        next = 258;
                        size = 9;
                    }
                    prefix = Some(u32::from(byte));
                }
            }
        }
    }
    if let Some(p) = prefix {
        emit(&mut out, p, size);
    }
    emit(&mut out, eoi, size);
    if bits > 0 {
        out.push((acc & 0xff) as u8);
    }
    out
}

// ── Thumbnail text overlay ──────────────────────────────────────────────

/// Wraps thumbnail text to lines of at most `per_line` characters.
pub fn thumbnail_lines(text: &str, per_line: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > per_line {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines.truncate(3);
    lines
}

/// 5×7 bitmap glyphs (rows of 5 bits) for A–Z, 0–9 and a few marks;
/// anything else draws as a space. Original table, for thumbnails.
fn glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11],
        'X' => [0x11, 0x0a, 0x04, 0x04, 0x04, 0x0a, 0x11],
        'Y' => [0x11, 0x0a, 0x04, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '.' => [0, 0, 0, 0, 0, 0, 0x04],
        ',' => [0, 0, 0, 0, 0, 0x04, 0x08],
        '\'' => [0x04, 0x04, 0x08, 0, 0, 0, 0],
        '-' => [0, 0, 0, 0x1f, 0, 0, 0],
        ':' => [0, 0x04, 0, 0, 0, 0x04, 0],
        '&' => [0x0c, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0d],
        '+' => [0, 0x04, 0x04, 0x1f, 0x04, 0x04, 0],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        _ => [0; 7],
    }
}

/// Draws `text` big and bold (white on a dark plate, bottom-left) onto
/// an RGBA frame in place: a thumbnail from a grabbed frame.
pub fn thumbnail_overlay(rgba: &mut [u8], width: u32, height: u32, text: &str) {
    let lines = thumbnail_lines(text, 16);
    if lines.is_empty() || width < 64 || height < 64 {
        return;
    }
    let scale = ((height / 12).max(2)) as usize;
    let (char_w, line_h) = (6 * scale, 9 * scale);
    let text_w = lines
        .iter()
        .map(|l| l.chars().count() * char_w)
        .max()
        .unwrap_or(0);
    let text_h = lines.len() * line_h;
    let pad = scale * 2;
    let (x0, y1) = (pad, (height as usize).saturating_sub(pad));
    let y0 = y1.saturating_sub(text_h + pad);
    let mut put = |x: usize, y: usize, px: [u8; 4]| {
        if x < width as usize && y < height as usize {
            let at = (y * width as usize + x) * 4;
            if at + 4 <= rgba.len() {
                rgba[at..at + 4].copy_from_slice(&px);
            }
        }
    };
    for y in y0..y1.min(height as usize) {
        for x in x0.saturating_sub(pad / 2)..(x0 + text_w + pad / 2).min(width as usize) {
            put(x, y, [16, 16, 20, 235]);
        }
    }
    for (row, line) in lines.iter().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            let glyph = glyph(ch);
            for (gy, bits) in glyph.iter().enumerate() {
                for gx in 0..5 {
                    if bits & (0x10 >> gx) != 0 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                put(
                                    x0 + col * char_w + gx * scale + dx,
                                    y0 + pad / 2 + row * line_h + gy * scale + dy,
                                    [255, 214, 10, 255],
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

// ── Offline glossary translation ────────────────────────────────────────

/// Languages the built-in glossary covers. Quality is basic: common
/// words and phrases only, word order mostly unchanged, unknown words
/// left as they are. It is a draft aid, not a translation model; no
/// cloud service is ever called.
pub const GLOSSARY_LANGUAGES: &[(&str, &str)] = &[("es", "Spanish"), ("hi", "Hindi")];

#[derive(Clone, Debug, PartialEq)]
/// A glossary translation and its coverage.
pub struct Translation {
    /// Translated text.
    pub text: String,
    /// Words translated / words seen.
    pub covered: usize,
    /// Words seen.
    pub total: usize,
}

impl Translation {
    /// Share of words translated, 0..=1.
    pub fn coverage(&self) -> f64 {
        if self.total == 0 {
            1.0
        } else {
            self.covered as f64 / self.total as f64
        }
    }
}

const ES: &[(&str, &str)] = &[
    ("thank you", "gracias"),
    ("good morning", "buenos días"),
    ("good night", "buenas noches"),
    ("how are you", "cómo estás"),
    ("welcome back", "bienvenido de nuevo"),
    ("subscribe", "suscríbete"),
    ("hello", "hola"),
    ("welcome", "bienvenido"),
    ("today", "hoy"),
    ("tomorrow", "mañana"),
    ("yesterday", "ayer"),
    ("now", "ahora"),
    ("here", "aquí"),
    ("there", "allí"),
    ("this", "esto"),
    ("that", "eso"),
    ("video", "vídeo"),
    ("channel", "canal"),
    ("friend", "amigo"),
    ("friends", "amigos"),
    ("family", "familia"),
    ("home", "casa"),
    ("house", "casa"),
    ("world", "mundo"),
    ("day", "día"),
    ("night", "noche"),
    ("morning", "mañana"),
    ("time", "tiempo"),
    ("people", "gente"),
    ("man", "hombre"),
    ("woman", "mujer"),
    ("child", "niño"),
    ("love", "amor"),
    ("life", "vida"),
    ("good", "bueno"),
    ("great", "genial"),
    ("amazing", "increíble"),
    ("beautiful", "hermoso"),
    ("new", "nuevo"),
    ("big", "grande"),
    ("small", "pequeño"),
    ("first", "primero"),
    ("last", "último"),
    ("next", "siguiente"),
    ("watch", "mira"),
    ("see", "ver"),
    ("look", "mira"),
    ("listen", "escucha"),
    ("come", "ven"),
    ("go", "ve"),
    ("let's", "vamos"),
    ("please", "por favor"),
    ("yes", "sí"),
    ("no", "no"),
    ("and", "y"),
    ("or", "o"),
    ("but", "pero"),
    ("with", "con"),
    ("without", "sin"),
    ("for", "para"),
    ("from", "de"),
    ("in", "en"),
    ("on", "en"),
    ("of", "de"),
    ("to", "a"),
    ("the", "el"),
    ("a", "un"),
    ("an", "un"),
    ("is", "es"),
    ("are", "son"),
    ("was", "era"),
    ("i", "yo"),
    ("you", "tú"),
    ("we", "nosotros"),
    ("they", "ellos"),
    ("my", "mi"),
    ("your", "tu"),
    ("our", "nuestro"),
    ("what", "qué"),
    ("why", "por qué"),
    ("how", "cómo"),
    ("when", "cuándo"),
    ("where", "dónde"),
    ("who", "quién"),
    ("very", "muy"),
    ("much", "mucho"),
    ("more", "más"),
    ("all", "todo"),
    ("every", "cada"),
    ("one", "uno"),
    ("two", "dos"),
    ("three", "tres"),
    ("food", "comida"),
    ("water", "agua"),
    ("music", "música"),
    ("story", "historia"),
    ("game", "juego"),
    ("money", "dinero"),
    ("work", "trabajo"),
    ("school", "escuela"),
    ("city", "ciudad"),
    ("country", "país"),
    ("travel", "viaje"),
];

const HI: &[(&str, &str)] = &[
    ("thank you", "धन्यवाद"),
    ("good morning", "सुप्रभात"),
    ("good night", "शुभ रात्रि"),
    ("how are you", "आप कैसे हैं"),
    ("welcome back", "वापसी पर स्वागत है"),
    ("subscribe", "सब्सक्राइब करें"),
    ("hello", "नमस्ते"),
    ("welcome", "स्वागत है"),
    ("today", "आज"),
    ("tomorrow", "कल"),
    ("yesterday", "कल"),
    ("now", "अब"),
    ("here", "यहाँ"),
    ("there", "वहाँ"),
    ("this", "यह"),
    ("that", "वह"),
    ("video", "वीडियो"),
    ("channel", "चैनल"),
    ("friend", "दोस्त"),
    ("friends", "दोस्तों"),
    ("family", "परिवार"),
    ("home", "घर"),
    ("house", "घर"),
    ("world", "दुनिया"),
    ("day", "दिन"),
    ("night", "रात"),
    ("morning", "सुबह"),
    ("time", "समय"),
    ("people", "लोग"),
    ("man", "आदमी"),
    ("woman", "महिला"),
    ("child", "बच्चा"),
    ("love", "प्यार"),
    ("life", "ज़िंदगी"),
    ("good", "अच्छा"),
    ("great", "बढ़िया"),
    ("amazing", "अद्भुत"),
    ("beautiful", "सुंदर"),
    ("new", "नया"),
    ("big", "बड़ा"),
    ("small", "छोटा"),
    ("first", "पहला"),
    ("last", "आखिरी"),
    ("next", "अगला"),
    ("watch", "देखो"),
    ("see", "देखो"),
    ("look", "देखो"),
    ("listen", "सुनो"),
    ("come", "आओ"),
    ("go", "जाओ"),
    ("let's", "चलो"),
    ("please", "कृपया"),
    ("yes", "हाँ"),
    ("no", "नहीं"),
    ("and", "और"),
    ("or", "या"),
    ("but", "लेकिन"),
    ("with", "साथ"),
    ("without", "बिना"),
    ("for", "लिए"),
    ("from", "से"),
    ("in", "में"),
    ("on", "पर"),
    ("of", "का"),
    ("to", "को"),
    ("the", ""),
    ("a", "एक"),
    ("an", "एक"),
    ("is", "है"),
    ("are", "हैं"),
    ("was", "था"),
    ("i", "मैं"),
    ("you", "आप"),
    ("we", "हम"),
    ("they", "वे"),
    ("my", "मेरा"),
    ("your", "आपका"),
    ("our", "हमारा"),
    ("what", "क्या"),
    ("why", "क्यों"),
    ("how", "कैसे"),
    ("when", "कब"),
    ("where", "कहाँ"),
    ("who", "कौन"),
    ("very", "बहुत"),
    ("much", "बहुत"),
    ("more", "और"),
    ("all", "सब"),
    ("every", "हर"),
    ("one", "एक"),
    ("two", "दो"),
    ("three", "तीन"),
    ("food", "खाना"),
    ("water", "पानी"),
    ("music", "संगीत"),
    ("story", "कहानी"),
    ("game", "खेल"),
    ("money", "पैसा"),
    ("work", "काम"),
    ("school", "स्कूल"),
    ("city", "शहर"),
    ("country", "देश"),
    ("travel", "यात्रा"),
];

/// Translates English caption text with the built-in glossary for `lang`
/// ("es" or "hi"); other languages return the text unchanged with zero
/// coverage. Phrases win over single words; punctuation and line breaks
/// are kept; unknown words stay as written.
pub fn translate(text: &str, lang: &str) -> Translation {
    let table = match lang {
        "es" => ES,
        "hi" => HI,
        _ => {
            return Translation {
                text: text.to_owned(),
                covered: 0,
                total: text.split_whitespace().count(),
            };
        }
    };
    let lookup = |word: &str| table.iter().find(|(en, _)| *en == word).map(|(_, t)| *t);
    let mut out = String::new();
    let (mut covered, mut total) = (0usize, 0usize);
    for line in text.lines() {
        if !out.is_empty() {
            out.push('\n');
        }
        // Tokenise keeping trailing punctuation with its word.
        let words: Vec<&str> = line.split_whitespace().collect();
        let mut i = 0;
        let mut first = true;
        while i < words.len() {
            fn strip(w: &str) -> (&str, &str) {
                let end = w.trim_end_matches(|c: char| ".,!?;:\"'".contains(c));
                (end, &w[end.len()..])
            }
            let (bare, punct) = strip(words[i]);
            // Two-word phrase first.
            let phrase = (i + 1 < words.len()).then(|| {
                let (next, next_punct) = strip(words[i + 1]);
                (
                    format!("{} {}", bare.to_lowercase(), next.to_lowercase()),
                    next_punct,
                )
            });
            let (replacement, used, tail) = match phrase
                .as_ref()
                .and_then(|(p, np)| lookup(p).map(|t| (t.to_owned(), 2usize, *np)))
            {
                Some(found) => found,
                None => match lookup(&bare.to_lowercase()) {
                    Some(t) => (t.to_owned(), 1, punct),
                    None => (bare.to_owned(), 0, punct),
                },
            };
            total += if used == 2 { 2 } else { 1 };
            covered += used;
            if !first {
                out.push(' ');
            }
            first = false;
            if !replacement.is_empty() {
                out.push_str(&replacement);
                out.push_str(tail);
            } else {
                out.push_str(tail);
                first = out.ends_with('\n') || out.is_empty();
            }
            i += used.max(1);
        }
    }
    Translation {
        text: out.trim().to_owned(),
        covered,
        total,
    }
}

/// SRT cues translated cue by cue (timings untouched).
pub fn translate_cues(cues: &[crate::srt::Cue], lang: &str) -> (Vec<crate::srt::Cue>, f64) {
    let (mut covered, mut total) = (0usize, 0usize);
    let out = cues
        .iter()
        .map(|cue| {
            let t = translate(&cue.text, lang);
            covered += t.covered;
            total += t.total;
            crate::srt::Cue {
                text: t.text,
                ..cue.clone()
            }
        })
        .collect();
    (
        out,
        if total == 0 {
            1.0
        } else {
            covered as f64 / total as f64
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_presets_cover_the_named_platforms() {
        for id in ["youtube", "shorts", "reels", "tiktok", "x", "gif"] {
            assert!(platform_preset(id).is_some(), "{id}");
        }
        let shorts = platform_preset("shorts").unwrap();
        assert_eq!(preset_frame(shorts), (1080, 1920));
        assert!(platform_preset("gif").unwrap().gif);
        assert!(platform_preset("nope").is_none());
    }

    #[test]
    fn a_range_clamps_and_overlaps_clips() {
        let range = ExportRange::clamped(8.0, 2.0, 10.0).unwrap();
        assert_eq!((range.start, range.end, range.len()), (2.0, 8.0, 6.0));
        assert_eq!(range.clip_overlap(0.0, 5.0), Some((0.0, 3.0, 2.0)));
        assert_eq!(range.clip_overlap(7.0, 5.0), Some((5.0, 1.0, 0.0)));
        assert_eq!(range.clip_overlap(9.0, 5.0), None);
        assert!(ExportRange::clamped(20.0, 30.0, 10.0).is_none());
    }

    #[test]
    fn the_queue_runs_one_at_a_time_and_cancels() {
        let mut queue = ExportQueue::new();
        let (a, b, c) = (
            queue.enqueue("Seq · YouTube"),
            queue.enqueue("Seq · Shorts"),
            queue.enqueue("Seq · GIF"),
        );
        assert_eq!(queue.start_next(), Some(a));
        assert_eq!(queue.start_next(), None, "one at a time");
        queue.report(a, 0.5);
        assert_eq!(queue.running().unwrap().progress, 0.5);
        assert!(!queue.cancel(b), "queued cancel is not the running one");
        queue.finish(a, true, "done.mp4");
        assert_eq!(queue.start_next(), Some(c));
        assert!(queue.cancel(c));
        assert_eq!(queue.pending(), 0);
        queue.clear_finished();
        assert_eq!(queue.jobs().count(), 0);
    }

    #[test]
    fn beat_markers_skip_existing_and_cap() {
        let beats: Vec<(f64, bool)> = (0..20).map(|i| (i as f64 * 0.5, i % 4 == 0)).collect();
        let marks = beat_markers(&beats, &[0.0, 2.0], 0.05, 5);
        assert_eq!(marks.len(), 5);
        assert!(marks.iter().all(|(at, _)| *at != 0.0 && *at != 2.0));
        assert_eq!(marks[0].1, "Beat 2");
    }

    #[test]
    fn jump_cut_scales_alternate_the_punch() {
        assert_eq!(
            jump_cut_scales(&[1.0, 1.0, 2.0, 1.0], 1.15, false),
            vec![1.0, 1.15, 2.0, 1.15]
        );
        assert_eq!(jump_cut_scales(&[1.0, 1.0], 1.2, true), vec![1.2, 1.0]);
        assert_eq!(jump_cut_scales(&[f64::NAN], 9.0, true), vec![2.0]);
    }

    #[test]
    fn text_animation_and_generators_read_right() {
        assert_eq!(text_anim("fade", 0.0).opacity, 0.0);
        assert_eq!(text_anim("rise", 1.0).offset_y, 0.0);
        assert!(text_anim("pop", 0.5).scale > 1.0);
        assert_eq!(typewriter_text("hello", 0.6), "hel");
        assert_eq!(counter_text(0.0, 10000.0, 1.0, "+"), "10,000+");
        assert_eq!(counter_text(0.0, 100.0, 0.0, ""), "0");
        assert_eq!(timer_text(65.9), "1:05");
        assert_eq!(timer_text(3661.0), "1:01:01");
        assert_eq!(progress_text(0.5, 10), "█████░░░░░ 50%");
        for preset in TEXT_ANIM_PRESETS {
            let end = text_anim(preset, 1.0);
            assert_eq!(
                (end.opacity, end.offset_x, end.offset_y),
                (1.0, 0.0, 0.0),
                "{preset}"
            );
        }
    }

    #[test]
    fn stickers_are_original_svg_and_files_classify() {
        let stickers = generated_stickers();
        assert!(stickers.len() >= 8);
        assert!(stickers.iter().all(|s| s.svg.starts_with("<svg")));
        assert!(is_sticker_file(std::path::Path::new("a.GIF")));
        assert!(is_sticker_file(std::path::Path::new("a.svg")));
        assert!(!is_sticker_file(std::path::Path::new("a.mp4")));
    }

    #[test]
    fn a_gif_writes_and_loops() {
        let red = [255u8, 0, 0, 255].repeat(16);
        let blue = [0u8, 0, 255, 255].repeat(16);
        let gif = write_gif(&[(4, 4, &red), (4, 4, &blue)], 10).unwrap();
        assert!(gif.starts_with(b"GIF89a"));
        assert_eq!(*gif.last().unwrap(), 0x3b);
        assert!(gif.windows(8).any(|w| w == b"NETSCAPE"));
        // A bigger noisy frame exercises dictionary growth past 9 bits.
        let noise: Vec<u8> = (0..64 * 64 * 4).map(|i| ((i * 37) % 256) as u8).collect();
        assert!(write_gif(&[(64, 64, &noise)], 5).is_some());
        assert!(write_gif(&[], 5).is_none());
        assert!(write_gif(&[(4, 4, &red), (2, 2, &blue)], 5).is_none());
    }

    #[test]
    fn thumbnail_overlay_draws_a_plate_and_words() {
        let mut frame = vec![0u8; 320 * 180 * 4];
        thumbnail_overlay(&mut frame, 320, 180, "My amazing video today");
        assert!(frame.chunks_exact(4).any(|px| px == [255, 214, 10, 255]));
        assert_eq!(
            thumbnail_lines("one two three four", 7),
            vec!["one two", "three", "four"]
        );
    }

    #[test]
    fn glossary_translation_is_honest_about_coverage() {
        let es = translate("Hello friends, thank you!", "es");
        assert_eq!(es.text, "hola amigos, gracias!");
        assert_eq!(es.coverage(), 1.0);
        let hi = translate("Welcome to my channel", "hi");
        assert!(hi.text.contains("स्वागत है") && hi.text.contains("चैनल"));
        let partial = translate("Hello zqxjk", "es");
        assert_eq!(partial.text, "hola zqxjk");
        assert_eq!(partial.coverage(), 0.5);
        assert_eq!(translate("Hello", "fr").coverage(), 0.0);
    }
}

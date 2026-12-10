// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Rendering the session to a file.
//!
//! The rendering is `concat-export`'s; what is here is the seam the window
//! uses: the session flattens itself, the window adds the destination and
//! the quality, and the one export that can run at a time reports through a
//! callback and stops through a flag.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use concat_core::Halt;
use concat_export::{ExportChapter, ExportClip, ExportRequest, Reporter, render_on};
pub use concat_media::{ColorRange, RateMode, VideoCodec};
pub use concat_render::WgpuCompositor;

use crate::creator_tools::{self, ExportRange};
use crate::jobs::{Job, SingleFlight};
use crate::session::Session;

/// What the window decides about an export: where it goes, how good it is,
/// and any rasterised titles rejoining as image clips.
#[derive(Clone, Debug, Default)]
pub struct ExportSpec {
    /// The file to write.
    pub output: String,
    /// Constant rate factor; lower is better quality and a bigger file.
    pub crf: u8,
    /// The x264 speed/size preset name, e.g. "medium".
    pub preset: String,
    /// What to encode to.
    pub codec: VideoCodec,
    /// Ten bits a channel rather than eight.
    pub ten_bit: bool,
    /// VBR (the CRF carries the quality) or CBR (the bitrate is the
    /// target). VBR by default, so the sheet's Advanced section being off
    /// means the file is what it always was.
    pub rate_mode: concat_media::RateMode,
    /// Target bitrate in kbps, used when `rate_mode` is CBR.
    pub bitrate_kbps: u32,
    /// The levels the file is written in and tagged with. Video range,
    /// 16-235, unless the sheet's Advanced section says full.
    /// https://github.com/jub0t/Concat/issues/103
    pub color_range: ColorRange,
    /// An HDR timeline written as HDR, its own HLG or PQ, rather than
    /// tone-mapped to SDR. Nothing for an SDR timeline.
    pub hdr: bool,
}

/// One progress report: which frame of how many, in which stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Frames done.
    pub frame: i64,
    /// Frames in total.
    pub total: i64,
    /// What the exporter is doing: "rendering", "mixing audio", "muxing";
    /// "rendering in software" ([`concat_export::RENDERING_IN_SOFTWARE`])
    /// when the hardware encoder stopped part way and the video is being
    /// rendered again from its first frame on the CPU, the frame count
    /// back at nothing.
    pub stage: &'static str,
}

/// The session flattened into a request the engine can render.
pub fn request(session: &Session, spec: &ExportSpec, titles: Vec<ExportClip>) -> ExportRequest {
    request_for(
        &session.document(),
        std::path::Path::new(session.path()),
        spec,
        titles,
    )
}

/// [`request`] from a copy of the edit and its folder rather than the
/// session, for a thread of the export's own: the window hands over a
/// snapshot and goes on answering while the flattening is done. The
/// frame and rate of the sequence showing; an empty request when the
/// document shows none.
pub fn request_for(
    project: &concat_doc::Document<concat_doc::model::Model>,
    project_dir: &std::path::Path,
    spec: &ExportSpec,
    titles: Vec<ExportClip>,
) -> ExportRequest {
    let showing = project.view.showing;
    let frame = showing
        .and_then(|sequence| project.sequences.get(sequence))
        .map_or_else(concat_doc::model::Frame::hd, |sequence| {
            sequence.frame.clone()
        });
    let mut clips = match showing {
        Some(sequence) => concat_export::flatten::clips(project, sequence, Some(project_dir)),
        None => Vec::new(),
    };
    clips.extend(titles);
    let timeline_end = clips
        .iter()
        .map(|clip| clip.start + clip.duration)
        .fold(0.0_f64, f64::max);
    let chapters = showing
        .and_then(|sequence| project.sequences.get(sequence))
        .map(|sequence| {
            let markers: Vec<(f64, &str)> = sequence
                .markers
                .iter()
                .filter_map(|entry| entry.known())
                .map(|marker| (marker.at.display_seconds(), marker.name.as_str()))
                .collect();
            chapters_of(&markers, timeline_end)
        })
        .unwrap_or_default();
    let resume = resume_for(project, &clips);
    let canvas = frame.canvas;
    ExportRequest {
        output: spec.output.clone(),
        width: frame.width.get(),
        height: frame.height.get(),
        rate_num: i64::from(frame.rate.num()),
        rate_den: i64::from(frame.rate.den()),
        crf: spec.crf,
        preset: spec.preset.clone(),
        codec: spec.codec,
        ten_bit: spec.ten_bit,
        rate_mode: spec.rate_mode,
        bitrate_kbps: spec.bitrate_kbps,
        color_range: spec.color_range,
        color_space: concat_export::ColorSpace::of(&frame.color),
        hdr: spec.hdr,
        effect_time_offset: 0.0,
        canvas: [canvas.r, canvas.g, canvas.b, canvas.a],
        clips,
        chapters,
        resume,
    }
}

/// Timeline markers as export chapters: sorted, each ending where the
/// next begins (the last at the timeline's end), blank names numbered.
/// Markers past the end, and duplicates at one instant, are dropped - a
/// chapter of no length is not one a player can show.
pub fn chapters_of(markers: &[(f64, &str)], timeline_end: f64) -> Vec<ExportChapter> {
    let mut sorted: Vec<(f64, &str)> = markers
        .iter()
        .copied()
        .filter(|(at, _)| at.is_finite() && *at >= 0.0 && *at < timeline_end)
        .collect();
    sorted.sort_by(|left, right| left.0.total_cmp(&right.0));
    sorted.dedup_by(|later, earlier| (later.0 - earlier.0).abs() < 0.001);
    sorted
        .iter()
        .enumerate()
        .map(|(index, (at, name))| ExportChapter {
            start: *at,
            end: sorted
                .get(index + 1)
                .map_or(timeline_end, |(next, _)| *next),
            title: if name.trim().is_empty() {
                format!("Chapter {}", index + 1)
            } else {
                name.trim().to_owned()
            },
        })
        .collect()
}

/// What the edit is, so an export of it that stops is taken up where it
/// stopped (see `concat_export::parts`): the project as it would be saved,
/// and every file its clips read by size and time of change, so a file
/// replaced under the same name is not taken for the one already drawn.
/// None when the project will not write, and the export starts over.
fn resume_for(
    project: &concat_doc::Document<concat_doc::model::Model>,
    clips: &[ExportClip],
) -> Option<concat_export::parts::Resume> {
    let mut text = concat_doc::file::write(project);
    let mut paths: Vec<&str> = clips.iter().map(|clip| clip.path.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    for path in paths {
        let stamp = std::fs::metadata(path)
            .map(|meta| (meta.len(), meta.modified().ok()))
            .ok();
        text.push_str(&format!("\n{path} {stamp:?}"));
    }
    Some(concat_export::parts::Resume {
        key: concat_export::parts::digest(&text),
        ..Default::default()
    })
}

/// Restricts a flattened request to `range`: clips outside it go, clips
/// crossing its edges are trimmed (source, fades and animation keys
/// shifted with them), everything moves so the range starts at zero,
/// and chapters follow. Speed-curved clips keep their curve shape over
/// the trimmed span, which is exact only for a whole-clip range.
pub fn apply_range(request: &mut ExportRequest, range: ExportRange) {
    request.clips.retain_mut(|clip| {
        let Some((start, duration, trim)) = range.clip_overlap(clip.start, clip.duration) else {
            return false;
        };
        let old_duration = clip.duration;
        clip.source_start += trim * clip.speed.max(0.0);
        clip.start = start;
        clip.duration = duration;
        clip.fade_in = (clip.fade_in - trim).max(0.0).min(duration);
        clip.fade_out = (clip.fade_out - (old_duration - trim - duration))
            .max(0.0)
            .min(duration);
        if old_duration > 0.0 {
            for key in &mut clip.animation {
                key.at = ((key.at * old_duration - trim) / duration).clamp(0.0, 1.0);
            }
        }
        true
    });
    request.chapters.retain_mut(|chapter| {
        chapter.start -= range.start;
        chapter.end = (chapter.end - range.start).min(range.len());
        chapter.end > chapter.start.max(0.0) && chapter.end > 0.0
    });
    for chapter in &mut request.chapters {
        chapter.start = chapter.start.max(0.0);
    }
}

/// Converts a rendered video file to a looping animated GIF at `fps`
/// (frames capped, so a long timeline cannot make an unbounded file),
/// written to `output`. The video is read back through the normal
/// decoder; the GIF itself is [`creator_tools::write_gif`].
pub fn gif_from_video(video: &str, output: &str, fps: u32) -> Result<String, Halt> {
    use concat_media::{DecodeOptions, Decoder, FrameSource};
    let mut decoder =
        Decoder::open(video, &DecodeOptions::default()).map_err(|e| Halt::Failed(e.to_string()))?;
    let mut frames: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    while frames.len() < 600 {
        match decoder.next_frame() {
            Ok(Some(frame)) => {
                frames.push((frame.width(), frame.height(), frame.pixels().to_vec()))
            }
            Ok(None) => break,
            Err(e) => return Err(Halt::Failed(e.to_string())),
        }
    }
    if frames.is_empty() {
        return Err(Halt::Failed("no frames to write as a GIF".into()));
    }
    let borrowed: Vec<(u32, u32, &[u8])> = frames
        .iter()
        .map(|(w, h, px)| (*w, *h, px.as_slice()))
        .collect();
    let delay = (100 / fps.max(1)).max(2) as u16;
    let gif = creator_tools::write_gif(&borrowed, delay)
        .ok_or_else(|| Halt::Failed("the GIF could not be written".into()))?;
    std::fs::write(output, gif).map_err(|e| Halt::Failed(e.to_string()))?;
    Ok(output.to_owned())
}

/// Renders `request` and returns the path written, reporting through
/// `progress` and stopping at the next frame once `cancel` is set, which
/// ends it with [`Halt::Cancelled`]. Blocks for the whole render: run it on
/// its own thread. Draws on a device of its own; [`run_on`] draws on one
/// the caller lends.
pub fn run(
    request: &ExportRequest,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<String, Halt> {
    run_on(request, None, cancel, progress)
}

/// [`run`] drawing on `compositor` where the caller has one to lend: the
/// window's, a sibling of its monitor's (see `Monitor::sibling`), so the
/// export draws on the device that has drawn the monitor all along rather
/// than opening a second one through the drivers, which on Windows laptops
/// with NVIDIA chips took the app down at the first frame (issue #202).
/// `None` draws as [`run`] does.
pub fn run_on(
    request: &ExportRequest,
    compositor: Option<WgpuCompositor>,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<String, Halt> {
    // What a death part way through needs to be read: what was asked for,
    // which stage it was in, and how far that stage had got. The stages
    // and every quarter of one are a handful of lines an export.
    let fps = request.rate_num as f64 / request.rate_den.max(1) as f64;
    log::info!(
        "export: {}x{} {fps:.3} fps · {}{} · {} kbps · {} clips",
        request.width,
        request.height,
        request.codec.name(),
        if request.ten_bit { " 10-bit" } else { "" },
        request.bitrate_kbps,
        request.clips.len(),
    );
    let mut stage_now = "";
    let mut quarter = 0;
    let mut reached = (0, 0);
    let mut report = |frame: i64, total: i64, stage: &'static str| {
        if stage != stage_now {
            log::info!("export: {stage} · {total} frames");
            stage_now = stage;
            quarter = 0;
        }
        let now = if total > 0 { frame * 4 / total } else { 0 };
        if (1..4).contains(&now) && now > quarter {
            log::info!("export: {stage} · frame {frame} of {total}");
            quarter = now;
        }
        reached = (frame, total);
        progress(Progress {
            frame,
            total,
            stage,
        });
    };
    let result = render_on(
        request,
        compositor,
        Reporter {
            progress: &mut report,
            cancel,
        },
    );
    // How it ended, and where its time went, is the engine's own line
    // (`render_on`); this adds only how far a stopped one had got.
    if result.is_err() {
        let (frame, total) = reached;
        log::info!("export: stopped in {stage_now} at frame {frame} of {total}");
    }
    result
}

/// The slot for the one export that can run at a time - enforced, not
/// documented: a second export while one runs is refused instead of racing
/// the first for its temp files and cancel flag.
#[derive(Clone, Default)]
pub struct Exporter {
    slot: Arc<SingleFlight>,
}

impl Exporter {
    /// An idle exporter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Claims the slot for a new export, whose cancel flag the render polls.
    pub fn begin(&self) -> Result<Job, String> {
        self.slot.begin("export")
    }

    /// Asks the running export to stop at the next frame. Idle is a no-op.
    pub fn cancel(&self) {
        self.slot.cancel();
    }

    /// Whether an export is running.
    pub fn is_busy(&self) -> bool {
        self.slot.is_busy()
    }
}

#[cfg(test)]
mod chapter_tests {
    use super::chapters_of;

    #[test]
    fn markers_become_sorted_numbered_chapters() {
        let chapters = chapters_of(
            &[
                (10.0, "Outro"),
                (0.0, " Intro "),
                (5.0, ""),
                (99.0, "Past"),
                (5.0, "Dupe"),
            ],
            20.0,
        );
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].title, "Intro");
        assert_eq!((chapters[0].start, chapters[0].end), (0.0, 5.0));
        assert_eq!(chapters[1].title, "Chapter 2");
        assert_eq!((chapters[2].start, chapters[2].end), (10.0, 20.0));
        assert!(chapters_of(&[], 20.0).is_empty());
    }
}

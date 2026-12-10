// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Proxies: a smaller copy of a video, written once into the project's
//! cache, with every frame a keyframe, that scrubbing, playback and the
//! filmstrips read instead of the original. How small is the person's
//! choice ([`ProxyResolution`]: a 1080, 720 or 480 short side, never
//! upscaled), and whether one is made at all on import is theirs too;
//! the window asks, or remembers Always or Never.
//!
//! Two costs, one copy. A 4K file decodes at a few frames a second on a
//! laptop without hardware decode; its quarter-size copy at dozens. And a
//! camera's or a phone's file has a keyframe every second or two, so the
//! frame under a scrub is decoded from the keyframe before it through
//! every frame between: on a 1080x1920 phone clip, 440 ms a jump on an
//! i5-6400, which is a scrub that lags the hand. The copy has every frame
//! a keyframe (see `VideoCodec::Mpeg4`), so any frame is one decode - 1.6
//! ms at 540x960 - and every video gets one, whatever its size: the seek
//! is as slow on an HD file as on a 4K one.
//!
//! Written on the scheduler's proxy lane - one at a time, on two threads,
//! so the machine stays usable meanwhile - and adopted into the reader
//! pool as the file's stand-in. A request that asks for the proxy reads
//! it; the resting monitor and the export never do, and see the original.
//! The copy is named after the file's path, size and modification time, so
//! a file replaced on disk gets a fresh one and the old copy is swept with
//! the rest of the cache.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use concat_core::frame::Signal;
use concat_media::decode::{DecodeOptions, Decoder, FrameSource};
use concat_media::{ColorRange, EncodeOptions, Encoder, FrameSink, Priority, RateMode, VideoCodec};

/// The short side a proxy is written at, as Settings and the import
/// question offer it: "720p" is a 720-pixel short side whatever way up
/// the file is, so a portrait phone clip gets 720x1280 and a landscape
/// one 1280x720. Never an upscale: a file whose short side is already
/// at or under the choice keeps its own size (its copy still earns its
/// keep, every frame a keyframe), and 480 is the smallest on offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxyResolution {
    P1080,
    #[default]
    P720,
    P480,
}

impl ProxyResolution {
    /// Every choice, in the order the pickers list them.
    pub const ALL: [ProxyResolution; 3] = [
        ProxyResolution::P1080,
        ProxyResolution::P720,
        ProxyResolution::P480,
    ];

    /// The short side this choice writes, in pixels.
    pub fn short_side(self) -> u32 {
        match self {
            ProxyResolution::P1080 => 1080,
            ProxyResolution::P720 => 720,
            ProxyResolution::P480 => 480,
        }
    }

    /// Where this choice sits in [`ProxyResolution::ALL`]: the row a
    /// picker shows it on.
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|choice| *choice == self)
            .unwrap_or(1)
    }

    /// The choice on a picker's row `index`; `None` for a row there is not.
    pub fn at(index: usize) -> Option<ProxyResolution> {
        Self::ALL.get(index).copied()
    }
}

/// What a proxy is written as, in its name: a copy written to another
/// recipe is another copy. Bumped when the recipe changes, so the copies
/// an earlier build wrote - a keyframe every two seconds, before this -
/// are written again and the old ones swept.
const RECIPE: &str = "intra-2";

/// Whether a `width` by `height` file is worth a proxy: every video with
/// a picture. The seek a proxy saves costs as much on an HD file as on a
/// 4K one; only the decode it saves grows with the size.
pub fn wanted(width: u32, height: u32) -> bool {
    width > 0 && height > 0
}

/// Whether a `width` by `height` file is larger than 1080p, the import
/// question's "only larger than 1080p" line: its short side past 1080,
/// so 1920x1080 itself is not larger and 3840x2160 and 2160x3840 are.
pub fn larger_than_1080p(width: u32, height: u32) -> bool {
    width.min(height) > 1080
}

/// The proxy's size for a `width` by `height` original at `resolution`:
/// the short side brought down to the choice's, the aspect kept, both
/// sides even, and never upscaled - a file already at or under the
/// choice keeps its size, rounded even.
pub fn size_for(width: u32, height: u32, resolution: ProxyResolution) -> (u32, u32) {
    let (width, height) = (width.max(2), height.max(2));
    let short = width.min(height);
    let target = resolution.short_side().min(short);
    let scale = f64::from(target) / f64::from(short);
    let side = |px: u32| (((f64::from(px) * scale).round() as u32) & !1).max(2);
    (side(width), side(height))
}

/// Where the proxy of `media` lives under `project`: named by the file's
/// path, size and modification time, by the range it is read as, since
/// the copy is written from the corrected picture and a correction
/// changed is a different copy, by whether the file is HDR, whose proxy
/// keeps its signal, so the tone-mapped copies earlier builds wrote of
/// one are written again - and by the resolution it is written at, so
/// changing that choice in Settings is a different copy, written again
/// while the old one waits for the sweep. None for a file that cannot
/// be stat'ed, which cannot be read either.
pub fn path_for(
    project: &Path,
    media: &str,
    range: Option<ColorRange>,
    hdr: bool,
    resolution: ProxyResolution,
) -> Option<PathBuf> {
    let meta = std::fs::metadata(media).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    RECIPE.hash(&mut hasher);
    resolution.short_side().hash(&mut hasher);
    media.hash(&mut hasher);
    meta.len().hash(&mut hasher);
    if let Some(range) = range {
        range.name().hash(&mut hasher);
    }
    if hdr {
        "hdr".hash(&mut hasher);
    }
    if let Ok(modified) = meta.modified()
        && let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH)
    {
        since.as_secs().hash(&mut hasher);
    }
    Some(
        project
            .join("cache")
            .join("proxy")
            .join(format!("{:016x}.mp4", hasher.finish())),
    )
}

/// The proxy of `media` under `project`, read as `range` and written
/// at `resolution`, when it has been written - an HDR one or an SDR
/// one, whichever there is: a filmstrip reads either.
pub fn existing(
    project: &Path,
    media: &str,
    range: Option<ColorRange>,
    resolution: ProxyResolution,
) -> Option<PathBuf> {
    [true, false]
        .into_iter()
        .filter_map(|hdr| path_for(project, media, range, hdr, resolution))
        .find(|path| path.is_file())
}

/// Adopts the proxy of `media` into the reader pool when one written
/// at `resolution` is already there, and writes nothing: the Ask and
/// Never import modes still play from a copy that exists, they just do
/// not make a new one. Returns whether there was one to adopt. With
/// none there, any copy adopted at another resolution is forgotten,
/// so a stale size is never read as the chosen one.
pub fn adopt_existing(
    project: &Path,
    media: &str,
    range: Option<ColorRange>,
    hdr: bool,
    resolution: ProxyResolution,
) -> bool {
    let pool = crate::scheduler().pool();
    match path_for(project, media, range, hdr, resolution).filter(|path| path.is_file()) {
        Some(target) => {
            if pool.proxy_of(Path::new(media)).as_deref() != Some(target.as_path()) {
                pool.adopt_proxy(Path::new(media), target);
            }
            true
        }
        None => {
            pool.remove_proxy(Path::new(media));
            false
        }
    }
}

/// Stops reading `media`'s proxy without touching the copy on disk:
/// the per-file "Use proxy" switch off.
pub fn stop_using(media: &str) {
    crate::scheduler().pool().remove_proxy(Path::new(media));
}

/// Deletes the proxy of `media` written at `resolution` - both the HDR
/// and SDR names, so no copy of the chosen size is left behind - and
/// stops reading it. Returns whether a file went. One being written
/// is left alone and says so by returning false with [`progress`]
/// still up; the caller greys the row out meanwhile.
pub fn delete(
    project: &Path,
    media: &str,
    range: Option<ColorRange>,
    resolution: ProxyResolution,
) -> bool {
    stop_using(media);
    let mut removed = false;
    for hdr in [true, false] {
        if let Some(target) = path_for(project, media, range, hdr, resolution)
            && !writing()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .contains(&target)
            && std::fs::remove_file(&target).is_ok()
        {
            removed = true;
        }
    }
    removed
}

/// Sees to it that `media` - `width` by `height`, read as `range` - has
/// a proxy when it is worth one: an existing copy is adopted into the
/// reader pool at once; otherwise one is queued to be written on the
/// proxy lane and adopted when done. Asking again while it is being
/// written is free. Returns whether the file has, or will have, a proxy.
pub fn ensure(
    project: &Path,
    media: &str,
    width: u32,
    height: u32,
    range: Option<ColorRange>,
    hdr: bool,
    resolution: ProxyResolution,
) -> bool {
    if !wanted(width, height) {
        return false;
    }
    let Some(target) = path_for(project, media, range, hdr, resolution) else {
        return false;
    };
    let pool = crate::scheduler().pool();
    if target.is_file() {
        if pool.proxy_of(Path::new(media)).as_deref() != Some(target.as_path()) {
            pool.adopt_proxy(Path::new(media), target);
        }
        return true;
    }
    let writing = writing();
    {
        let mut writing = writing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !writing.insert(target.clone()) {
            return true;
        }
    }
    let source = media.to_owned();
    let size = size_for(width, height, resolution);
    set_progress(&source, Some(0.0));
    crate::scheduler().submit(Priority::Proxy, move || {
        let written = write(&source, &target, size, range);
        set_progress(&source, None);
        match written {
            Ok(()) => {
                crate::scheduler()
                    .pool()
                    .adopt_proxy(Path::new(&source), target.clone());
                log::info!("{source}: proxy written to {}", target.display());
            }
            Err(error) => log::warn!("{source}: no proxy: {error}"),
        }
        writing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&target);
    });
    true
}

/// The proxies being written now, by target, so one is never queued
/// twice and a sweep leaves it for its writer to finish.
fn writing() -> &'static Mutex<HashSet<PathBuf>> {
    static WRITING: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    WRITING.get_or_init(|| Mutex::new(HashSet::new()))
}

/// How far each file's proxy is, 0 to 1, by the file's path: queued at 0,
/// moved on as its frames are written, gone once it is there or has
/// failed. What a card says while a scrub over the file still lags.
fn preparing() -> &'static Mutex<std::collections::HashMap<String, f32>> {
    static PREPARING: OnceLock<Mutex<std::collections::HashMap<String, f32>>> = OnceLock::new();
    PREPARING.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// How far the proxy of the file at `media` is, 0 to 1, while it is queued
/// or being written; None once it is there, or for a file that gets none.
pub fn progress(media: &str) -> Option<f32> {
    preparing()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(media)
        .copied()
}

/// Whether any proxy is queued or being written: while one is, a window
/// showing [`progress`] has something to redraw.
pub fn any_preparing() -> bool {
    !preparing()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_empty()
}

fn set_progress(media: &str, done: Option<f32>) {
    let mut preparing = preparing()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match done {
        Some(fraction) => {
            preparing.insert(media.to_owned(), fraction.clamp(0.0, 1.0));
        }
        None => {
            preparing.remove(media);
        }
    }
}

/// Removes the proxies under `project` that `keep` does not name: the
/// copies of media no longer in the project, or read as a range they no
/// longer are. Nothing else sweeps this folder, and there is a proxy of
/// every video the project ever held (audit 2026-09-23, #15). One being written is left for its writer.
/// Returns how many files went.
pub fn sweep(project: &Path, keep: &HashSet<PathBuf>) -> usize {
    let dir = project.join("cache").join("proxy");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let writing = writing()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "mp4")
            && !keep.contains(&path)
            && !writing.contains(&path)
            && std::fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Writes the proxy of `source`, read as `range`, at `size` to `target`:
/// the working codec (see [`VideoCodec::WORKING`]), two threads, in
/// software, into a temporary name
/// that is moved into place only when whole, so a copy that is there is a
/// copy that is complete. The copy is tagged video range and converted to
/// match, so it is read as it is and needs no correction of its own. An
/// HDR source's copy keeps its signal - HEVC in ten bits, HLG or PQ as the
/// source is, on the hardware encoder where there is one - so an HDR
/// timeline plays it as the original draws when paused.
pub fn write(
    source: &str,
    target: &Path,
    (width, height): (u32, u32),
    range: Option<ColorRange>,
) -> Result<(), String> {
    let info = concat_media::probe(source).map_err(|error| error.to_string())?;
    let (rate, signal) = info
        .video
        .as_ref()
        .map(|video| (video.frame_rate, video.signal))
        .ok_or_else(|| "no video stream".to_owned())?;
    let hdr = matches!(signal, Signal::Hlg | Signal::Pq);
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    // Written beside the target under a name the muxer still knows the
    // format of, and moved into place only when whole.
    let partial = target.with_extension("part.mp4");
    let options = DecodeOptions::default()
        .scaled_to(width, height)
        .in_software()
        .threaded(2)
        .in_range(range)
        .deep(hdr);
    let mut decoder = Decoder::open(source, &options).map_err(|error| error.to_string())?;
    let encoding = EncodeOptions {
        codec: if hdr {
            VideoCodec::Hevc
        } else {
            VideoCodec::WORKING
        },
        preset: "veryfast".to_owned(),
        crf: 23,
        // A proxy is a working copy: the CRF says how good, and no
        // bitrate target ever applies to it.
        rate_mode: RateMode::Vbr,
        bitrate_kbps: 0,
        ten_bit: false,
        color_range: ColorRange::Limited,
        // HEVC in ten bits costs the CPU far more than H.264 does; the
        // media engine does it for nothing where there is one.
        hardware: hdr,
        threads: 2,
        software_only: false,
    };
    let mut encoder = if hdr {
        Encoder::create_hdr(&partial, width, height, rate, &encoding, signal)
    } else {
        Encoder::create(&partial, width, height, rate, &encoding)
    }
    .map_err(|error| error.to_string())?;
    // How many frames to expect, for the card's progress; a file whose
    // length is unknown says nothing until it is done.
    let expected = info
        .duration
        .map(|duration| duration.as_f64() * rate.fps().as_f64())
        .filter(|frames| *frames >= 1.0);
    let result = (|| {
        let mut written = 0u64;
        while let Some(frame) = decoder.next_frame().map_err(|error| error.to_string())? {
            encoder
                .write_frame(&frame)
                .map_err(|error| error.to_string())?;
            written += 1;
            // A percent at a time: the lock is shared with the window,
            // which reads it on every publish of the bin.
            if let Some(expected) = expected
                && written.is_multiple_of((expected / 100.0).ceil().max(1.0) as u64)
            {
                set_progress(source, Some((written as f64 / expected) as f32));
            }
        }
        encoder.finish().map_err(|error| error.to_string())
    })();
    // Windows will not rename or delete a file something still holds open,
    // and a finished encoder keeps its output open until it is dropped.
    drop(encoder);
    drop(decoder);
    match result {
        Ok(()) => std::fs::rename(&partial, target)
            .map_err(|error| format!("{}: {error}", target.display())),
        Err(error) => {
            let _ = std::fs::remove_file(&partial);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An HDR file's proxy keeps its signal: HEVC, HLG as the file is,
    /// its grey coming back as the same signal - under a name of its own,
    /// so the tone-mapped copy an earlier build wrote is written again.
    #[test]
    fn an_hdr_file_gets_an_hdr_proxy() {
        use concat_core::frame::{Depth, Frame};
        use concat_core::time::FrameRate;
        if !VideoCodec::Hevc.available() {
            eprintln!("no HEVC encoder in the linked FFmpeg; skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("concat-proxy-hdr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let media = dir.join("iphone.mp4");
        let value = (0.6f64 * 65_535.0).round() as u16;
        {
            let encoder = Encoder::create_hdr(
                &media,
                640,
                360,
                FrameRate::THIRTY,
                &EncodeOptions {
                    codec: VideoCodec::Hevc,
                    preset: "ultrafast".to_owned(),
                    hardware: false,
                    ..EncodeOptions::default()
                },
                Signal::Hlg,
            );
            let mut encoder = match encoder {
                Ok(encoder) => encoder,
                Err(error) if VideoCodec::Hevc.ten_bit_only_on_hardware() => {
                    eprintln!("no ten-bit HEVC encoder opens here ({error}); skipped");
                    return;
                }
                Err(error) => panic!("encodes: {error}"),
            };
            let pixel: Vec<u8> = [value, value, value, u16::MAX]
                .iter()
                .flat_map(|channel| channel.to_le_bytes())
                .collect();
            let frame = Frame::from_rgba64(640, 360, pixel.repeat(640 * 360), Signal::Hlg)
                .expect("a deep frame");
            for _ in 0..6 {
                encoder.write_frame(&frame).expect("writes");
            }
            encoder.finish().expect("finishes");
        }
        let source = media.to_string_lossy().into_owned();
        let project = dir.join("project");
        let target =
            path_for(&project, &source, None, true, ProxyResolution::P720).expect("a path");
        assert_ne!(
            Some(&target),
            path_for(&project, &source, None, false, ProxyResolution::P720).as_ref()
        );
        write(&source, &target, (320, 180), None).expect("writes the proxy");
        let info = concat_media::probe(&target).expect("probes");
        let video = info.video.expect("has pictures");
        assert_eq!((video.codec.as_str(), video.signal), ("hevc", Signal::Hlg));
        let mut decoder =
            Decoder::open(&target, &DecodeOptions::default().deep(true)).expect("opens");
        let frame = decoder.next_frame().expect("decodes").expect("a frame");
        assert_eq!(frame.depth(), Depth::Sixteen);
        let at = ((90 * 320 + 160) * 8) as usize;
        let got = u16::from_le_bytes([frame.pixels()[at], frame.pixels()[at + 1]]);
        assert!(
            got.abs_diff(value) < 1_000,
            "the HLG grey {value} came back {got}"
        );
        assert_eq!(
            existing(&project, &source, None, ProxyResolution::P720),
            Some(target)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_video_with_a_picture_gets_a_proxy() {
        assert!(wanted(1920, 1080));
        assert!(wanted(1080, 1920));
        assert!(wanted(1280, 720));
        assert!(wanted(3840, 2160));
        assert!(!wanted(0, 0));
    }

    /// A proxy's every frame is a keyframe, so a scrub anywhere in it is
    /// one decode, never a walk from a keyframe seconds back.
    #[test]
    fn a_proxy_has_every_frame_a_keyframe() {
        use concat_core::frame::Frame;
        use concat_core::time::FrameRate;
        let dir = std::env::temp_dir().join(format!("concat-proxy-intra-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let media = dir.join("phone.mp4");
        {
            let mut encoder = Encoder::create(
                &media,
                320,
                576,
                FrameRate::THIRTY,
                &EncodeOptions {
                    codec: VideoCodec::Mpeg4,
                    preset: "ultrafast".to_owned(),
                    hardware: false,
                    ..EncodeOptions::default()
                },
            )
            .expect("encodes");
            for index in 0..90u8 {
                let mut frame = Frame::black(320, 576);
                frame.fill([index.wrapping_mul(3), 40, 160, 255]);
                encoder.write_frame(&frame).expect("writes");
            }
            encoder.finish().expect("finishes");
        }
        let source = media.to_string_lossy().into_owned();
        let target = dir.join("proxy.mp4");
        write(
            &source,
            &target,
            size_for(320, 576, ProxyResolution::P480),
            None,
        )
        .expect("writes the proxy");
        let info = concat_media::probe(&target).expect("probes");
        let video = info.video.expect("has pictures");
        assert_eq!(
            video.keyframes.len(),
            90,
            "every one of the 90 frames is a keyframe"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_proxy_takes_the_chosen_short_side_and_never_upscales() {
        use ProxyResolution::{P480, P720, P1080};
        // Landscape: the short side is the height, whichever is chosen.
        assert_eq!(size_for(3840, 2160, P1080), (1920, 1080));
        assert_eq!(size_for(3840, 2160, P720), (1280, 720));
        assert_eq!(size_for(3840, 2160, P480), (852, 480));
        assert_eq!(size_for(7680, 4320, P1080), (1920, 1080));
        // A tall file keeps its way up: the short side is the width.
        assert_eq!(size_for(2160, 3840, P720), (720, 1280));
        assert_eq!(size_for(2160, 3840, P480), (480, 852));
        // Already at or under the choice: its own size, never upscaled -
        // and 480 is the floor on offer, not a size forced on smaller files.
        assert_eq!(size_for(1920, 1080, P1080), (1920, 1080));
        assert_eq!(size_for(1280, 720, P1080), (1280, 720));
        assert_eq!(size_for(640, 480, P720), (640, 480));
        assert_eq!(size_for(640, 360, P480), (640, 360));
        // Odd sizes come out even, and nothing is ever under two.
        let (w, h) = size_for(3841, 2161, P720);
        assert!(w % 2 == 0 && h % 2 == 0);
        assert_eq!(size_for(1, 1, P480), (2, 2));
        // The pickers' rows round-trip.
        for choice in ProxyResolution::ALL {
            assert_eq!(ProxyResolution::at(choice.index()), Some(choice));
        }
        assert_eq!(ProxyResolution::at(3), None);
        assert_eq!(ProxyResolution::default(), P720);
    }

    #[test]
    fn larger_than_1080p_is_a_short_side_past_1080() {
        assert!(!larger_than_1080p(1920, 1080));
        assert!(!larger_than_1080p(1080, 1920));
        assert!(!larger_than_1080p(1280, 720));
        assert!(larger_than_1080p(3840, 2160));
        assert!(larger_than_1080p(2160, 3840));
        assert!(larger_than_1080p(2560, 1440));
    }

    /// A proxy written at 720p from a 1440p file is 1280x720, is
    /// adopted by the pool, and serves a moving request while the paused
    /// one still reads the original.
    #[test]
    fn a_written_proxy_is_read_for_a_moving_picture_only() {
        use concat_core::frame::Frame;
        use concat_core::time::FrameRate;
        let dir = std::env::temp_dir().join(format!("concat-proxy-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let media = dir.join("big.mp4");
        {
            let mut encoder = Encoder::create(
                &media,
                2560,
                1440,
                FrameRate::THIRTY,
                &EncodeOptions {
                    preset: "ultrafast".to_owned(),
                    hardware: false,
                    ..EncodeOptions::default()
                },
            )
            .expect("encodes");
            for index in 0..6u8 {
                let mut frame = Frame::black(2560, 1440);
                frame.fill([index * 40, 20, 200, 255]);
                encoder.write_frame(&frame).expect("writes");
            }
            encoder.finish().expect("finishes");
        }
        let project = dir.join("project");
        let source = media.to_string_lossy().into_owned();
        assert!(
            ensure(
                &project,
                &source,
                2560,
                1440,
                None,
                false,
                ProxyResolution::P720
            ),
            "worth a proxy"
        );
        crate::scheduler().drain();
        let proxy = existing(&project, &source, None, ProxyResolution::P720)
            .expect("the proxy was written");
        let info = concat_media::probe(&proxy).expect("probes");
        let video = info.video.expect("has pictures");
        assert_eq!((video.width, video.height), (1280, 720));
        let pool = crate::scheduler().pool();
        assert_eq!(
            pool.proxy_of(Path::new(&source)).as_deref(),
            Some(proxy.as_path())
        );
        // Second time round: nothing to write, still adopted.
        assert!(ensure(
            &project,
            &source,
            2560,
            1440,
            None,
            false,
            ProxyResolution::P720
        ));
        let time = FrameRate::THIRTY.time_of_frame(2);
        let moving = pool
            .frame(&concat_media::FrameRequest::new(&source, time, 480, 270).from_proxy(true))
            .expect("reads the proxy");
        assert_eq!((moving.width(), moving.height()), (480, 270));
        let paused = pool
            .frame(&concat_media::FrameRequest::new(&source, time, 480, 270))
            .expect("reads the original");
        assert_eq!((paused.width(), paused.height()), (480, 270));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_proxy_path_follows_the_file_and_changes_when_the_file_does() {
        let dir = std::env::temp_dir().join(format!("concat-proxy-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let media = dir.join("clip.mp4");
        std::fs::write(&media, b"one").expect("writes");
        let project = dir.join("project");
        let first = path_for(
            &project,
            &media.to_string_lossy(),
            None,
            false,
            ProxyResolution::P720,
        )
        .expect("a path");
        assert!(first.starts_with(project.join("cache").join("proxy")));
        assert!(
            existing(
                &project,
                &media.to_string_lossy(),
                None,
                ProxyResolution::P720
            )
            .is_none()
        );
        // Read as another range, the file is another proxy too: the copy
        // holds the corrected picture.
        let full = path_for(
            &project,
            &media.to_string_lossy(),
            Some(ColorRange::Full),
            false,
            ProxyResolution::P720,
        )
        .expect("a path");
        assert_ne!(first, full, "a file read as full range is another proxy");
        // Written at another resolution, it is another proxy too: changing
        // the choice regenerates rather than reading the old size.
        let smaller = path_for(
            &project,
            &media.to_string_lossy(),
            None,
            false,
            ProxyResolution::P480,
        )
        .expect("a path");
        assert_ne!(first, smaller, "another resolution is another proxy");
        std::fs::write(&media, b"one more byte").expect("writes");
        let second = path_for(
            &project,
            &media.to_string_lossy(),
            None,
            false,
            ProxyResolution::P720,
        )
        .expect("a path");
        assert_ne!(first, second, "a changed file is another proxy");
        assert!(
            path_for(
                &project,
                &dir.join("missing.mp4").to_string_lossy(),
                None,
                false,
                ProxyResolution::P720
            )
            .is_none()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sweep_keeps_what_is_named_and_what_is_being_written() {
        let scratch =
            std::env::temp_dir().join(format!("concat-proxy-sweep-{}", std::process::id()));
        let dir = scratch.join("cache").join("proxy");
        std::fs::create_dir_all(&dir).expect("a proxy folder");
        let kept = dir.join("1111111111111111.mp4");
        let stale = dir.join("2222222222222222.mp4");
        let busy = dir.join("3333333333333333.mp4");
        let partial = dir.join("4444444444444444.mp4.part");
        for file in [&kept, &stale, &busy, &partial] {
            std::fs::write(file, b"x").expect("writes");
        }
        writing()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(busy.clone());
        let keep: HashSet<PathBuf> = [kept.clone()].into_iter().collect();
        assert_eq!(sweep(&scratch, &keep), 1);
        assert!(kept.is_file() && busy.is_file() && partial.is_file());
        assert!(!stale.is_file());
        writing()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&busy);
        let _ = std::fs::remove_dir_all(&scratch);
    }
}

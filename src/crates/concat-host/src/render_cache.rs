// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! The render cache: a stretch of the timeline rendered once to a file
//! in the project's cache, played back in place of the clips it covers
//! while the edit it was rendered from stands.
//!
//! The file lives at `<project>/cache/render/<hash>.mp4` with a small
//! sidecar beside it naming the range and the hash of the document it
//! was rendered from. The hash is of the whole document as it would be
//! saved - conservative on purpose: any edit at all makes the cache
//! stale, because working out which edits touch the range is exactly
//! the kind of cleverness that plays a wrong frame. Undoing back to the
//! rendered document makes it current again, since the hash matches
//! once more.
//!
//! Playback substitution is [`substitute`]: the flattened clips with
//! everything inside the range replaced by the one cached clip, and
//! clips running past an edge trimmed to the part outside. The export
//! never substitutes - it renders the edit itself.

use std::path::{Path, PathBuf};

use concat_export::{ClipKind, ExportClip};
use serde::{Deserialize, Serialize};

/// The most the render cache may hold before the oldest files go:
/// two gigabytes, a few minutes of timeline at cache quality.
pub const CACHE_CAP_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// What a cached range is, as its sidecar records it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedRange {
    /// Where the range starts on the timeline, in seconds.
    pub start: f64,
    /// Where it ends.
    pub end: f64,
    /// The hash of the document it was rendered from; see [`doc_hash`].
    pub hash: String,
    /// The rendered file's name inside the cache folder.
    pub file: String,
    /// The file's size when it was written.
    pub bytes: u64,
}

impl CachedRange {
    /// How long the range is.
    pub fn len(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    /// Whether it is empty.
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// Where a project's render cache lives.
pub fn dir(project: &Path) -> PathBuf {
    project.join("cache").join("render")
}

/// The hash a document is cached under: FNV-1a over the document as it
/// would be saved, the range, and the frame it was rendered at. Not a
/// security hash - a name that changes when the edit does.
pub fn doc_hash(document_text: &str, start: f64, end: f64, width: u32, height: u32) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut fold = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    fold(document_text.as_bytes());
    fold(&start.to_bits().to_le_bytes());
    fold(&end.to_bits().to_le_bytes());
    fold(&width.to_le_bytes());
    fold(&height.to_le_bytes());
    format!("{hash:016x}")
}

/// The file a range with this hash is rendered to.
pub fn file_for(project: &Path, hash: &str) -> PathBuf {
    dir(project).join(format!("{hash}.mp4"))
}

fn sidecar(project: &Path) -> PathBuf {
    dir(project).join("range.json")
}

/// The cached range a project holds, when its sidecar reads and its
/// file is there. Whether it is still the edit's is the caller's hash
/// to compare.
pub fn load(project: &Path) -> Option<CachedRange> {
    let bytes = std::fs::read(sidecar(project)).ok()?;
    let cached: CachedRange = serde_json::from_slice(&bytes).ok()?;
    if cached.is_empty() || !is_plain_name(&cached.file) {
        return None;
    }
    dir(project).join(&cached.file).is_file().then_some(cached)
}

/// Records `cached` as the project's range, through a temporary file
/// and a rename so a crash mid-write leaves the last one whole.
pub fn store(project: &Path, cached: &CachedRange) -> Result<(), String> {
    let folder = dir(project);
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("could not create {}: {error}", folder.display()))?;
    let bytes = serde_json::to_vec_pretty(cached).map_err(|error| error.to_string())?;
    let partial = folder.join("range.json.partial");
    std::fs::write(&partial, bytes)
        .and_then(|()| std::fs::rename(&partial, sidecar(project)))
        .map_err(|error| format!("could not write the render cache index: {error}"))
}

/// Everything the cache holds, in bytes: the rendered files, not the
/// sidecar.
pub fn size(project: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir(project)) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "mp4")
        })
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

/// Clears the cache: every rendered file and the sidecar. Returns how
/// many bytes went.
pub fn clear(project: &Path) -> u64 {
    let held = size(project);
    if let Ok(entries) = std::fs::read_dir(dir(project)) {
        for entry in entries.filter_map(Result::ok) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    held
}

/// Keeps the cache under `cap` bytes by deleting the oldest rendered
/// files first, never `keep` - the range playback is reading. Returns
/// how many bytes went.
pub fn prune(project: &Path, cap: u64, keep: Option<&Path>) -> u64 {
    let folder = dir(project);
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return 0;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "mp4"))
        .filter_map(|path| {
            let meta = std::fs::metadata(&path).ok()?;
            Some((
                meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                meta.len(),
                path,
            ))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, bytes, _)| bytes).sum();
    if total <= cap {
        return 0;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut gone = 0;
    for (_, bytes, path) in files {
        if total <= cap {
            break;
        }
        if keep.is_some_and(|keep| keep == path) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= bytes;
            gone += bytes;
        }
    }
    gone
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && name != "." && name != ".."
}

/// The flattened clips with the cached range played from `file` instead
/// of the clips it covers: clips inside the range go, clips running
/// past an edge keep the part outside (their source moved on by what
/// the range took, at their own speed), and the cached clip stands on
/// top of the stack for the range's whole length, picture and sound
/// together as rendered.
pub fn substitute(clips: Vec<ExportClip>, cached: &CachedRange, file: &Path) -> Vec<ExportClip> {
    let (start, end) = (cached.start, cached.end);
    let top = clips.iter().map(|clip| clip.track + 1).max().unwrap_or(0);
    let mut out: Vec<ExportClip> = Vec::with_capacity(clips.len() + 1);
    for clip in clips {
        let clip_end = clip.start + clip.duration;
        if clip_end <= start || clip.start >= end {
            out.push(clip);
            continue;
        }
        // The part before the range.
        if clip.start < start {
            let mut head = clip.clone();
            head.duration = start - clip.start;
            head.fade_out = 0.0;
            out.push(head);
        }
        // The part after it, its source moved on past the range.
        if clip_end > end {
            let mut tail = clip;
            let taken = end - tail.start;
            tail.start = end;
            tail.duration = clip_end - end;
            tail.source_start += taken * tail.speed.abs().max(0.01);
            tail.fade_in = 0.0;
            out.push(tail);
        }
    }
    out.push(ExportClip {
        path: file.to_string_lossy().into_owned(),
        has_audio: Some(true),
        ..ExportClip::blank(ClipKind::Video, start, end - start, top)
    });
    out
}

/// The clips of a range alone, moved to zero: what rendering the cache
/// renders. Clips are trimmed to the range the way [`substitute`]
/// trims what it leaves outside it.
pub fn range_clips(clips: Vec<ExportClip>, start: f64, end: f64) -> Vec<ExportClip> {
    let mut out = Vec::new();
    for clip in clips {
        let clip_end = clip.start + clip.duration;
        if clip_end <= start || clip.start >= end {
            continue;
        }
        let mut held = clip;
        if held.start < start {
            let taken = start - held.start;
            held.source_start += taken * held.speed.abs().max(0.01);
            held.duration -= taken;
            held.start = start;
            held.fade_in = 0.0;
        }
        if held.start + held.duration > end {
            held.duration = end - held.start;
            held.fade_out = 0.0;
        }
        held.start -= start;
        if held.duration > 0.0 {
            out.push(held);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(start: f64, duration: f64, track: usize) -> ExportClip {
        ExportClip {
            path: format!("clip-{start}.mp4"),
            has_audio: Some(true),
            ..ExportClip::blank(ClipKind::Video, start, duration, track)
        }
    }

    fn cached() -> CachedRange {
        CachedRange {
            start: 2.0,
            end: 5.0,
            hash: "abc".into(),
            file: "abc.mp4".into(),
            bytes: 10,
        }
    }

    #[test]
    fn substitution_replaces_the_range_and_trims_the_edges() {
        let clips = vec![clip(0.0, 10.0, 0), clip(3.0, 1.0, 1), clip(8.0, 1.0, 0)];
        let out = substitute(clips, &cached(), Path::new("/p/cache/render/abc.mp4"));
        // Head, tail, the clip after, and the cache on top.
        assert_eq!(out.len(), 4);
        let spans: Vec<(f64, f64)> = out.iter().map(|c| (c.start, c.duration)).collect();
        assert!(spans.contains(&(0.0, 2.0)));
        assert!(spans.contains(&(5.0, 5.0)));
        assert!(spans.contains(&(8.0, 1.0)));
        assert!(spans.contains(&(2.0, 3.0)));
        let cache = out.last().expect("the cache");
        assert_eq!(cache.track, 2, "on top of the stack");
        assert_eq!(cache.has_audio, Some(true));
        // The tail's source moved on by the range it lost.
        let tail = out.iter().find(|c| c.start == 5.0).expect("the tail");
        assert!((tail.source_start - 5.0).abs() < 1e-9);
    }

    #[test]
    fn range_clips_are_the_range_alone_from_zero() {
        let clips = vec![clip(0.0, 10.0, 0), clip(20.0, 1.0, 0)];
        let out = range_clips(clips, 2.0, 5.0);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].start, out[0].duration), (0.0, 3.0));
        assert!((out[0].source_start - 2.0).abs() < 1e-9);
    }

    #[test]
    fn the_hash_changes_with_the_document_and_the_range() {
        let base = doc_hash("edit", 0.0, 5.0, 1920, 1080);
        assert_eq!(base, doc_hash("edit", 0.0, 5.0, 1920, 1080));
        assert_ne!(base, doc_hash("edit!", 0.0, 5.0, 1920, 1080));
        assert_ne!(base, doc_hash("edit", 0.0, 6.0, 1920, 1080));
        assert_ne!(base, doc_hash("edit", 0.0, 5.0, 1280, 720));
    }

    #[test]
    fn the_cache_round_trips_prunes_and_clears() {
        let project =
            std::env::temp_dir().join(format!("concat-render-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&project);
        std::fs::create_dir_all(dir(&project)).unwrap();
        std::fs::write(file_for(&project, "abc"), vec![0u8; 100]).unwrap();
        std::fs::write(file_for(&project, "old"), vec![0u8; 100]).unwrap();
        store(&project, &cached()).unwrap();
        assert_eq!(load(&project), Some(cached()));
        assert_eq!(size(&project), 200);
        // Under a 150-byte cap one file goes, never the kept one.
        let gone = prune(&project, 150, Some(&file_for(&project, "abc")));
        assert_eq!(gone, 100);
        assert!(file_for(&project, "abc").is_file());
        assert_eq!(clear(&project), 100);
        assert_eq!(load(&project), None);
        let _ = std::fs::remove_dir_all(&project);
    }
}

// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Project history, crash recovery and whole-project backup.
//!
//! Autosave already rewrites the manifest in place; this module keeps
//! timestamped copies of that manifest under `<project>/history/` so an
//! earlier state can be restored, remembers that a run was in progress
//! (a marker a clean exit removes, so a leftover marker means the last
//! run ended uncleanly), and packs a project plus the media it points
//! at outside its folder into one `.zip` whose manifest names the
//! packed copies (`media/<file>`, resolved against the project folder
//! the way template bundles' relative paths are).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::projects::manifest_path;

/// Versions kept per project; older ones are pruned on each snapshot.
pub const KEEP_VERSIONS: usize = 30;
const HISTORY: &str = "history";
const MARKER: &str = "running.json";

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// One kept version of a project's manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// The snapshot file inside `<project>/history/`.
    pub file: PathBuf,
    /// When it was taken, milliseconds since the epoch.
    pub taken_at: u64,
    /// Why: "autosave", "manual", "pre-restore", "crash-recovery", ...
    pub label: String,
}

fn history_dir(project: &Path) -> PathBuf {
    project.join(HISTORY)
}

/// `<millis>-<label>.json`; the label is kept to filename-safe words.
fn version_name(taken_at: u64, label: &str) -> String {
    let label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let label = label.trim_matches('-');
    format!(
        "{taken_at:013}-{}.json",
        if label.is_empty() { "snapshot" } else { label }
    )
}

fn parse_version(file: PathBuf) -> Option<Version> {
    let name = file.file_name()?.to_str()?;
    let stem = name.strip_suffix(".json")?;
    let (millis, label) = stem.split_once('-')?;
    Some(Version {
        taken_at: millis.parse().ok()?,
        label: label.to_owned(),
        file,
    })
}

/// Every kept version, newest first.
pub fn versions(project: &Path) -> Vec<Version> {
    let mut found: Vec<Version> = std::fs::read_dir(history_dir(project))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .filter_map(parse_version)
                .collect()
        })
        .unwrap_or_default();
    found.sort_by(|a, b| b.taken_at.cmp(&a.taken_at).then(b.file.cmp(&a.file)));
    found
}

/// Copies the manifest as it stands into history. `None` when the
/// newest kept version already holds exactly these bytes (an autosave
/// of an unchanged document is not a new version). Prunes to
/// [`KEEP_VERSIONS`], never the one just written.
pub fn snapshot(project: &Path, label: &str) -> Result<Option<Version>, String> {
    snapshot_at(project, label, now_millis())
}

fn snapshot_at(project: &Path, label: &str, taken_at: u64) -> Result<Option<Version>, String> {
    let manifest = manifest_path(project);
    let bytes = std::fs::read(&manifest)
        .map_err(|error| format!("could not read {}: {error}", manifest.display()))?;
    if let Some(newest) = versions(project).first()
        && std::fs::read(&newest.file).is_ok_and(|kept| kept == bytes)
    {
        return Ok(None);
    }
    let dir = history_dir(project);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    // Two snapshots in one millisecond (a restore's pre-restore copy
    // and the restore itself) must not overwrite each other.
    let mut at = taken_at;
    let mut file = dir.join(version_name(at, label));
    while file.exists() {
        at += 1;
        file = dir.join(version_name(at, label));
    }
    write_atomic(&file, &bytes)?;
    let version = Version {
        file,
        taken_at: at,
        label: label.to_owned(),
    };
    for old in versions(project).into_iter().skip(KEEP_VERSIONS) {
        let _ = std::fs::remove_file(&old.file);
    }
    Ok(Some(version))
}

/// Puts a kept version back as the manifest. The state being replaced
/// is snapshotted first (`pre-restore`), so a restore is itself
/// undoable from history. The caller must reopen/reload the project
/// afterwards; nothing here touches an open session.
pub fn restore(project: &Path, version: &Version) -> Result<(), String> {
    if version.file.parent() != Some(history_dir(project).as_path()) {
        return Err(format!(
            "{} is not a version of this project",
            version.file.display()
        ));
    }
    let bytes = std::fs::read(&version.file)
        .map_err(|error| format!("could not read {}: {error}", version.file.display()))?;
    // Refuse to install something that is not a manifest at all.
    serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|error| {
        format!(
            "{} is not a readable project: {error}",
            version.file.display()
        )
    })?;
    let _ = snapshot(project, "pre-restore");
    write_atomic(&manifest_path(project), &bytes)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("json.part");
    std::fs::write(&temporary, bytes)
        .map_err(|error| format!("could not write {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("could not replace {}: {error}", path.display())
    })
}

// ── crash recovery ───────────────────────────────────────────────────

/// What a run leaves in the config folder while it has a project open.
/// A clean close removes it; finding one at launch means the run that
/// wrote it did not close cleanly (crash, kill, power loss).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunMarker {
    pub pid: u32,
    /// The open project's folder, empty on the launch screen.
    pub project: String,
    pub started_at: u64,
}

/// Records this run as in progress with `project` open ("" for none).
pub fn mark_running(config: &Path, project: &str) {
    let marker = RunMarker {
        pid: std::process::id(),
        project: project.to_owned(),
        started_at: now_millis(),
    };
    if let Ok(bytes) = serde_json::to_vec(&marker) {
        let _ = std::fs::create_dir_all(config);
        let _ = write_atomic(&config.join(MARKER), &bytes);
    }
}

/// This run closed cleanly: no recovery to offer next launch. Only
/// removes a marker this process wrote, so a second window's marker
/// is never cleared by the first one's clean exit.
pub fn mark_clean(config: &Path) {
    if let Some(marker) = read_marker(config)
        && marker.pid == std::process::id()
    {
        let _ = std::fs::remove_file(config.join(MARKER));
    }
}

fn read_marker(config: &Path) -> Option<RunMarker> {
    serde_json::from_slice(&std::fs::read(config.join(MARKER)).ok()?).ok()
}

/// The previous run's marker, when it ended uncleanly with a project
/// open. A marker from this process, or with no project, offers
/// nothing. Note a second still-running window's marker also reads
/// this way; the caller checks the project is not held elsewhere
/// before offering, which is the same lock opening it would take.
pub fn unclean_run(config: &Path) -> Option<RunMarker> {
    let marker = read_marker(config)?;
    (marker.pid != std::process::id() && !marker.project.is_empty()).then_some(marker)
}

// ── backup zip ───────────────────────────────────────────────────────

/// What a backup packed, for the notice that reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupReport {
    pub files: usize,
    pub bytes: u64,
    /// Media the manifest names that were not on disk to pack.
    pub missing: Vec<String>,
}

/// Packs the project folder (minus `cache/`, which is regenerable)
/// and every file in `external` (media living outside the folder)
/// into a stored (uncompressed) zip at `destination`. External files
/// land under `media/`, and the packed manifest is rewritten to name
/// those copies, so the unzipped folder opens as a self-contained
/// project. Name collisions under `media/` get a numeric suffix.
pub fn backup_zip(
    project: &Path,
    external: &[PathBuf],
    destination: &Path,
) -> Result<BackupReport, String> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    collect(project, project, &mut entries)?;
    entries.sort();
    let manifest = manifest_path(project);
    let manifest_name = manifest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "concat.json".to_owned());

    // External media: dedupe by source, assign packed names.
    let mut report = BackupReport::default();
    let mut packed: Vec<(String, PathBuf)> = Vec::new();
    let mut rewrites: Vec<(String, String)> = Vec::new();
    let mut used: Vec<String> = entries.iter().map(|(name, _)| name.clone()).collect();
    for source in external {
        let raw = source.to_string_lossy().into_owned();
        if rewrites.iter().any(|(from, _)| from == &raw) {
            continue;
        }
        if source.starts_with(project) {
            continue; // already packed with the folder
        }
        if !source.is_file() {
            report.missing.push(raw);
            continue;
        }
        let base = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "media".to_owned());
        let mut name = format!("media/{base}");
        let mut n = 2;
        while used.contains(&name) {
            let (stem, ext) = match base.rsplit_once('.') {
                Some((stem, ext)) => (stem.to_owned(), format!(".{ext}")),
                None => (base.clone(), String::new()),
            };
            name = format!("media/{stem}-{n}{ext}");
            n += 1;
        }
        used.push(name.clone());
        rewrites.push((raw, name.clone()));
        packed.push((name, source.clone()));
    }

    let file = std::fs::File::create(destination)
        .map_err(|error| format!("could not create {}: {error}", destination.display()))?;
    let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
    for (name, path) in entries.iter().chain(packed.iter()) {
        if *name == manifest_name {
            let text = std::fs::read(path)
                .map_err(|error| format!("could not read {}: {error}", path.display()))?;
            let rewritten = rewrite_manifest(&text, &rewrites);
            zip.add(name, &rewritten)?;
            report.bytes += rewritten.len() as u64;
        } else {
            let bytes = std::fs::read(path)
                .map_err(|error| format!("could not read {}: {error}", path.display()))?;
            report.bytes += bytes.len() as u64;
            zip.add(name, &bytes)?;
        }
        report.files += 1;
    }
    zip.finish()?;
    Ok(report)
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("could not read {}: {error}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Regenerable artwork/proxies; a backup is the edit + media.
            if dir == root && entry.file_name() == "cache" {
                continue;
            }
            collect(root, &path, out)?;
        } else if path.is_file()
            && !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".part"))
        {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            out.push((relative.to_string_lossy().replace('\\', "/"), path.clone()));
        }
    }
    Ok(())
}

/// The manifest with each packed file's old path replaced by its
/// packed name, wherever a string value equals it exactly.
fn rewrite_manifest(bytes: &[u8], rewrites: &[(String, String)]) -> Vec<u8> {
    if rewrites.is_empty() {
        return bytes.to_vec();
    }
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return bytes.to_vec();
    };
    fn walk(value: &mut serde_json::Value, rewrites: &[(String, String)]) {
        match value {
            serde_json::Value::String(text) => {
                if let Some((_, to)) = rewrites.iter().find(|(from, _)| from == text) {
                    *text = to.clone();
                }
            }
            serde_json::Value::Array(items) => {
                items.iter_mut().for_each(|item| walk(item, rewrites))
            }
            serde_json::Value::Object(map) => {
                map.values_mut().for_each(|item| walk(item, rewrites))
            }
            _ => {}
        }
    }
    walk(&mut value, rewrites);
    serde_json::to_vec_pretty(&value).unwrap_or_else(|_| bytes.to_vec())
}

/// A minimal stored-entry ZIP writer: local headers, central
/// directory, CRC-32. No compression — media does not deflate, and a
/// backup that every unzip can read beats a smaller one.
struct ZipWriter<W: Write> {
    out: W,
    offset: u64,
    central: Vec<(String, u32, u32, u64)>, // name, crc, size, local offset
    count: u16,
}

impl<W: Write> ZipWriter<W> {
    fn new(out: W) -> Self {
        Self {
            out,
            offset: 0,
            central: Vec::new(),
            count: 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.out
            .write_all(bytes)
            .map_err(|error| format!("could not write the backup: {error}"))?;
        self.offset += bytes.len() as u64;
        Ok(())
    }

    fn add(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let size = u32::try_from(bytes.len())
            .map_err(|_| format!("{name} is too large for a backup zip"))?;
        let crc = crc32(bytes);
        let local = self.offset;
        self.write(&0x0403_4b50u32.to_le_bytes())?;
        self.write(&20u16.to_le_bytes())?; // version needed
        self.write(&0x0800u16.to_le_bytes())?; // UTF-8 names
        self.write(&0u16.to_le_bytes())?; // stored
        self.write(&0u16.to_le_bytes())?; // time
        self.write(&0x21u16.to_le_bytes())?; // date: 1980-01-01
        self.write(&crc.to_le_bytes())?;
        self.write(&size.to_le_bytes())?;
        self.write(&size.to_le_bytes())?;
        self.write(&(name.len() as u16).to_le_bytes())?;
        self.write(&0u16.to_le_bytes())?; // extra
        self.write(name.as_bytes())?;
        self.write(bytes)?;
        self.central.push((name.to_owned(), crc, size, local));
        self.count += 1;
        Ok(())
    }

    fn finish(mut self) -> Result<(), String> {
        let start = self.offset;
        for (name, crc, size, local) in std::mem::take(&mut self.central) {
            self.write(&0x0201_4b50u32.to_le_bytes())?;
            self.write(&20u16.to_le_bytes())?; // made by
            self.write(&20u16.to_le_bytes())?; // needed
            self.write(&0x0800u16.to_le_bytes())?;
            self.write(&0u16.to_le_bytes())?;
            self.write(&0u16.to_le_bytes())?;
            self.write(&0x21u16.to_le_bytes())?;
            self.write(&crc.to_le_bytes())?;
            self.write(&size.to_le_bytes())?;
            self.write(&size.to_le_bytes())?;
            self.write(&(name.len() as u16).to_le_bytes())?;
            self.write(&0u16.to_le_bytes())?; // extra
            self.write(&0u16.to_le_bytes())?; // comment
            self.write(&0u16.to_le_bytes())?; // disk
            self.write(&0u16.to_le_bytes())?; // internal attrs
            self.write(&0u32.to_le_bytes())?; // external attrs
            self.write(&(local as u32).to_le_bytes())?;
            self.write(name.as_bytes())?;
        }
        let count = self.central_count();
        self.write(&0x0605_4b50u32.to_le_bytes())?;
        self.write(&0u16.to_le_bytes())?;
        self.write(&0u16.to_le_bytes())?;
        self.write(&count.to_le_bytes())?;
        self.write(&count.to_le_bytes())?;
        self.write(&((self.offset - start) as u32).to_le_bytes())?;
        self.write(&(start as u32).to_le_bytes())?;
        self.write(&0u16.to_le_bytes())?;
        self.out
            .flush()
            .map_err(|error| format!("could not write the backup: {error}"))
    }

    fn central_count(&self) -> u16 {
        self.count
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("concat-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn project(name: &str, manifest: &str) -> PathBuf {
        let root = scratch(name);
        std::fs::write(root.join("concat.json"), manifest).expect("manifest");
        root
    }

    #[test]
    fn snapshots_dedupe_prune_and_restore() {
        let root = project("versions", "{\"v\":1}");
        let first = snapshot_at(&root, "autosave", 1_000)
            .expect("snapshot")
            .expect("first");
        assert_eq!(first.label, "autosave");
        // Unchanged bytes are not a new version.
        assert!(
            snapshot_at(&root, "autosave", 2_000)
                .expect("again")
                .is_none()
        );
        std::fs::write(root.join("concat.json"), "{\"v\":2}").expect("edit");
        snapshot_at(&root, "manual", 3_000).expect("second");
        let listed = versions(&root);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].taken_at, 3_000, "newest first");
        // Restore the older; the replaced state is kept as pre-restore.
        restore(&root, &listed[1]).expect("restore");
        assert_eq!(
            std::fs::read_to_string(root.join("concat.json")).expect("read"),
            "{\"v\":1}"
        );
        // What it replaced (v2) is still in history - as the manual
        // version, since a pre-restore copy of identical bytes dedupes.
        assert_eq!(versions(&root).len(), 2);
        // A version from elsewhere is refused.
        let foreign = Version {
            file: PathBuf::from("/elsewhere/history/1-autosave.json"),
            taken_at: 1,
            label: "autosave".into(),
        };
        assert!(restore(&root, &foreign).is_err());
    }

    #[test]
    fn pruning_keeps_the_newest_versions() {
        let root = project("prune", "{\"v\":0}");
        for at in 0..(KEEP_VERSIONS as u64 + 5) {
            std::fs::write(root.join("concat.json"), format!("{{\"v\":{at}}}")).expect("edit");
            snapshot_at(&root, "autosave", 10_000 + at).expect("snapshot");
        }
        let listed = versions(&root);
        assert_eq!(listed.len(), KEEP_VERSIONS);
        assert_eq!(listed[0].taken_at, 10_000 + KEEP_VERSIONS as u64 + 4);
    }

    #[test]
    fn an_unclean_run_is_offered_and_a_clean_one_is_not() {
        let config = scratch("marker");
        assert!(unclean_run(&config).is_none());
        // Another process's marker with a project: unclean.
        let marker = RunMarker {
            pid: std::process::id() + 1,
            project: "/projects/film".into(),
            started_at: 42,
        };
        std::fs::write(
            config.join(MARKER),
            serde_json::to_vec(&marker).expect("encode"),
        )
        .expect("write");
        assert_eq!(unclean_run(&config), Some(marker));
        // Our own marker is just us running; clean removes only ours.
        mark_running(&config, "/projects/film");
        assert!(unclean_run(&config).is_none());
        mark_clean(&config);
        assert!(!config.join(MARKER).exists());
        // No project open offers nothing.
        mark_running(&config, "");
        assert!(unclean_run(&config).is_none());
    }

    #[test]
    fn backup_packs_media_and_rewrites_the_manifest() {
        let root = project("backup", "{\"media\":[{\"path\":\"/elsewhere/clip.mp4\"}]}");
        std::fs::create_dir_all(root.join("cache")).expect("cache");
        std::fs::write(root.join("cache/art.jpg"), "regenerable").expect("art");
        std::fs::create_dir_all(root.join("audio")).expect("audio");
        std::fs::write(root.join("audio/voice.wav"), "voice").expect("voice");
        let outside = scratch("backup-media");
        let clip = outside.join("clip.mp4");
        std::fs::write(&clip, "picture").expect("clip");
        let destination = scratch("backup-out").join("film.zip");
        let report = backup_zip(
            &root,
            &[
                PathBuf::from("/elsewhere/clip.mp4"),
                clip.clone(),
                PathBuf::from("/gone/missing.mov"),
            ],
            &destination,
        )
        .expect("backup");
        // The manifest's named path is missing on disk; the real file
        // packs under media/. (Callers pass the paths the document
        // holds, so in practice the two are the same path.)
        assert_eq!(report.missing.len(), 2);
        assert_eq!(report.files, 3, "manifest, voice, clip; no cache");
        let zip = std::fs::read(&destination).expect("zip");
        let text = String::from_utf8_lossy(&zip);
        assert!(text.contains("media/clip.mp4"), "packed name in zip");
        assert!(text.contains("audio/voice.wav"));
        assert!(!text.contains("cache/art.jpg"), "cache stays out");
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"), "end record");
    }

    #[test]
    fn the_manifest_rewrite_names_packed_copies() {
        let manifest = br#"{"media":[{"path":"/a/clip.mp4"},{"path":"/b/other.mp4"}]}"#;
        let rewritten =
            rewrite_manifest(manifest, &[("/a/clip.mp4".into(), "media/clip.mp4".into())]);
        let text = String::from_utf8(rewritten).expect("utf8");
        assert!(text.contains("\"media/clip.mp4\""), "{text}");
        assert!(text.contains("\"/b/other.mp4\""), "unpacked paths stay");
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }
}

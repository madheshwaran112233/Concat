// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! Colour and local-AI clip actions: copy grade, before/after compare,
//! colour match, motion tracking from cutout masks, highlight/chapter/
//! B-roll markers, and a lip-sync check. All arithmetic is in
//! `concat_host::colour_ai`; everything runs on local data (frames,
//! masks, peaks, captions) - no network, no model download. Where a
//! signal is a proxy (mask coverage for face presence, envelope
//! correlation for lip sync) the notice says so.

use concat_host::colour_ai as ca;
use concat_media::FrameSource;

use super::*;

/// Packages that count as "the grade" for copy/compare.
const GRADE_PACKAGES: &[&str] = &[
    "concat.adjust",
    "concat.color-wheels",
    "concat.curves",
    "concat.hsl-qualifier",
    "concat.skin-tone-protection",
    "concat.hdr-to-sdr",
    "concat.film-print-warm",
    "concat.film-print-cool",
    "concat.film-faded-print",
    "concat.film-noir-print",
];

fn is_grade(package: &str) -> bool {
    GRADE_PACKAGES.contains(&package)
}

impl Studio {
    /// Caption/title words on the timeline: `(start secs, text)`.
    fn caption_words(&self) -> Vec<(f64, String)> {
        let mut words: Vec<(f64, String)> = doc_view::items(self.doc())
            .into_iter()
            .filter_map(|(_, clip)| match &clip.content {
                Content::Title(title) if !title.content.trim().is_empty() => {
                    Some((doc_view::secs(clip.start), title.content.clone()))
                }
                _ => None,
            })
            .collect();
        words.sort_by(|a, b| a.0.total_cmp(&b.0));
        words
    }

    fn add_markers(&mut self, markers: &[(f64, String)]) {
        let Some(sequence) = doc_view::showing(self.doc()) else {
            return;
        };
        let commands: Vec<Command> = markers
            .iter()
            .map(|(at, name)| Command::AddMarker {
                sequence,
                at: doc_view::tick(*at),
                name: name.clone(),
                color: None,
            })
            .collect();
        if !commands.is_empty() {
            self.flush_commit();
            self.apply(Command::Batch { commands });
        }
    }

    /// Copy this clip's grade to the other selected clips, or to every
    /// other picture clip when nothing else is selected. Existing grade
    /// packages on a target are replaced; other effects stay.
    pub(super) fn copy_grade(&mut self, id: &str) {
        let Some(source) = self.clip(id).cloned() else {
            return;
        };
        let grade: Vec<Effect> = doc_view::chain_owned(&source.effects)
            .into_iter()
            .filter(|effect| is_grade(&effect.package))
            .collect();
        if grade.is_empty() {
            self.notify(&t("studio.copyGradeNone"), false);
            return;
        }
        let selected: Vec<String> = self
            .selection
            .iter()
            .filter(|held| held.as_str() != id)
            .cloned()
            .collect();
        let targets: Vec<(ItemId, Item)> = doc_view::items(self.doc())
            .into_iter()
            .filter(|(item_id, clip)| {
                item_id.to_string() != id
                    && matches!(self.kind(clip), Kind::Video | Kind::Image)
                    && !self.lane_locked(clip.lane)
                    && (selected.is_empty() || selected.contains(&item_id.to_string()))
            })
            .map(|(item_id, clip)| (item_id, clip.clone()))
            .collect();
        if targets.is_empty() {
            self.notify(&t("studio.copyGradeNoTargets"), false);
            return;
        }
        let commands: Vec<Command> = targets
            .iter()
            .map(|(item_id, clip)| {
                let mut effects: Vec<Effect> = doc_view::chain_owned(&clip.effects)
                    .into_iter()
                    .filter(|effect| !is_grade(&effect.package))
                    .collect();
                effects.extend(grade.iter().cloned());
                Command::UpdateClip {
                    item: *item_id,
                    patch: ItemPatch {
                        effects: Some(effects),
                        ..ItemPatch::default()
                    },
                }
            })
            .collect();
        let count = commands.len();
        self.flush_commit();
        self.apply(Command::Batch { commands });
        self.notify(&tf("studio.copyGradeDone", &[&count]), false);
    }

    /// Before/after compare: switch the clip's grade packages off (the
    /// "before") or back on. One undoable edit; split-view compare is
    /// the grade packages' own bypass plus this toggle.
    pub(super) fn compare_grade(&mut self, id: &str) {
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            return;
        };
        let mut effects = doc_view::chain_owned(&clip.effects);
        if !effects.iter().any(|effect| is_grade(&effect.package)) {
            self.notify(&t("studio.copyGradeNone"), false);
            return;
        }
        let any_on = effects
            .iter()
            .any(|effect| is_grade(&effect.package) && effect.enabled);
        for effect in &mut effects {
            if is_grade(&effect.package) {
                effect.enabled = !any_on;
            }
        }
        self.flush_commit();
        self.apply(Command::UpdateClip {
            item,
            patch: ItemPatch {
                effects: Some(effects),
                ..ItemPatch::default()
            },
        });
        if any_on {
            self.notify(&t("studio.compareBefore"), false);
        } else {
            self.notify(&t("studio.compareAfter"), false);
        }
    }

    /// Colour match this clip to the previous picture clip: decode a
    /// mid-clip frame of each, compare statistics, write the grade into
    /// the clip's Adjust link.
    pub(super) fn colour_match_previous(&mut self, id: &str) {
        let Some(clip) = self.clip(id).cloned() else {
            return;
        };
        let mut visual: Vec<(ItemId, Item)> = doc_view::items(self.doc())
            .into_iter()
            .filter(|(_, other)| matches!(self.kind(other), Kind::Video | Kind::Image))
            .map(|(item_id, other)| (item_id, other.clone()))
            .collect();
        visual.sort_by_key(|(_, other)| other.start);
        let Some(at) = visual
            .iter()
            .position(|(item_id, _)| item_id.to_string() == id)
        else {
            return;
        };
        if at == 0 {
            self.notify(&t("studio.colourMatchNoReference"), false);
            return;
        }
        let reference = visual[at - 1].1.clone();
        let frame_of = |studio: &Studio, item: &Item| -> Option<(String, f64)> {
            let media = doc_view::media_of(studio.doc(), item)?;
            let (from, span) = doc_view::covered(item)?;
            let mid = doc_view::secs(from) + doc_view::dur_secs(span).abs() / 2.0;
            Some((media.path.clone(), mid.max(0.0)))
        };
        let (Some(source), Some(reference)) = (frame_of(self, &clip), frame_of(self, &reference))
        else {
            self.notify(&t("studio.colourMatchFailed"), true);
            return;
        };
        let item_id = id.to_owned();
        self.notify(&t("studio.colourMatchLooking"), false);
        spawn_long_in_project(
            move || {
                let stats = |path: &str, at: f64| -> Result<ca::FrameStats, String> {
                    let options = concat_media::DecodeOptions::default()
                        .starting_at(
                            concat_core::time::Rational::approximate(at)
                                .unwrap_or(concat_core::time::Rational::ZERO),
                        )
                        .scaled_to(160, 90)
                        .limited_to(1);
                    let mut decoder = concat_media::Decoder::open(path, &options)
                        .map_err(|error| error.to_string())?;
                    let frame = decoder
                        .next_frame()
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| "no frame".to_owned())?;
                    Ok(ca::stats_from_rgba(frame.pixels(), 2))
                };
                let source_stats = stats(&source.0, source.1)?;
                let reference_stats = stats(&reference.0, reference.1)?;
                Ok::<ca::MatchGrade, String>(ca::colour_match(&source_stats, &reference_stats))
            },
            move |studio, _, _, result| match result {
                Ok(grade) => studio.colour_match_landed(&item_id, grade),
                Err(_) => studio.notify(&t("studio.colourMatchFailed"), true),
            },
        );
    }

    fn colour_match_landed(&mut self, id: &str, grade: ca::MatchGrade) {
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            return;
        };
        let mut effects = doc_view::chain_owned(&clip.effects);
        let adjust = match effects
            .iter_mut()
            .find(|effect| effect.package == "concat.adjust")
        {
            Some(held) => held,
            None => {
                effects.push(doc_view::new_effect("concat.adjust"));
                effects.last_mut().expect("just pushed")
            }
        };
        for (key, value) in [
            ("exposure", grade.exposure_ev),
            ("temperature", grade.temperature_k),
            ("saturation", grade.saturation_pct),
            ("contrast", grade.contrast_pct),
        ] {
            adjust
                .params
                .insert(key.to_owned(), model::Param::fixed(Some(value)));
        }
        self.flush_commit();
        self.apply(Command::UpdateClip {
            item,
            patch: ItemPatch {
                effects: Some(effects),
                ..ItemPatch::default()
            },
        });
        self.notify(&t("studio.colourMatchDone"), false);
    }

    /// Motion tracking: follow the cutout subject's centroid with
    /// position keys, so the clip pans with the subject. Needs cutout
    /// masks; without a cutout it turns one on and asks to run again
    /// once analysis lands.
    pub(super) fn track_subject(&mut self, id: &str) {
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            return;
        };
        let Some(cutout) = clip.picture.cutout.clone() else {
            self.flush_commit();
            self.apply(Command::SetClipCutout {
                item,
                cutout: Some(model::Cutout {
                    mode: model::CutoutMode::Auto,
                    subject: model::Subject::Person,
                    feather: 0.01,
                    strokes: Vec::new(),
                }),
            });
            self.notify(&t("studio.trackNeedsCutout"), false);
            return;
        };
        let (Some(session), Some(media)) =
            (self.session.as_ref(), doc_view::media_of(self.doc(), &clip))
        else {
            self.notify(&t("studio.trackNoMasks"), false);
            return;
        };
        let Some((from, span)) = doc_view::covered(&clip) else {
            self.notify(&t("studio.trackNoMasks"), false);
            return;
        };
        let (from_s, span_s) = (doc_view::secs(from), doc_view::dur_secs(span));
        let speed = if span_s.abs() > 1e-6 {
            span_s.abs() / doc_view::len_secs(clip.len).max(1e-6)
        } else {
            1.0
        };
        let store = concat_vision::MaskStore::open(&concat_vision::mask_dir(
            std::path::Path::new(session.path()),
            &media.path,
            &cutout.subject,
        ));
        let mut points: Vec<ca::TrackPoint> = Vec::new();
        let steps = 60usize;
        for i in 0..=steps {
            let source_at = from_s + span_s * (i as f64 / steps as f64);
            if let Some(mask) = store.mask_at(source_at)
                && let Some((x, y, _)) =
                    ca::mask_centroid(mask.bytes(), mask.width(), mask.height(), 128)
            {
                points.push(ca::TrackPoint {
                    at: (source_at - from_s).abs() / speed,
                    x,
                    y,
                });
            }
        }
        if points.len() < 3 {
            self.notify(&t("studio.trackNoMasks"), false);
            return;
        }
        let keys = ca::track_keys(&ca::smooth_track(&points, 0.45), 0.008, 2.0);
        let (base_x, base_y) = (keys[0].x, keys[0].y);
        let start_content = doc_view::content_at(&clip, clip.start);
        let mut commands = vec![
            Command::ClearClipKeys {
                item,
                property: KeyProperty::OffsetX,
            },
            Command::ClearClipKeys {
                item,
                property: KeyProperty::OffsetY,
            },
        ];
        for key in &keys {
            let at = start_content + doc_view::dur(key.at);
            commands.push(Command::SetClipKey {
                item,
                property: KeyProperty::OffsetX,
                at,
                value: clip.picture.offset_x.value - (key.x - base_x),
                ease: model::Ease::LINEAR,
            });
            commands.push(Command::SetClipKey {
                item,
                property: KeyProperty::OffsetY,
                at,
                value: clip.picture.offset_y.value - (key.y - base_y),
                ease: model::Ease::LINEAR,
            });
        }
        let count = keys.len();
        self.flush_commit();
        self.apply(Command::Batch { commands });
        self.notify(&tf("studio.trackDone", &[&count]), false);
    }

    /// Loudness windows over a clip from its waveform peaks, plus
    /// caption presence; scene/face signals join where available.
    fn highlight_windows(&self, clip: &Item) -> Vec<ca::HighlightWindow> {
        let start = doc_view::secs(clip.start);
        let len = doc_view::len_secs(clip.len).max(0.0);
        let captions = self.caption_words();
        let mut windows = Vec::new();
        let window = 4.0f64;
        let mut at = 0.0;
        while at < len {
            let timeline_at = start + at;
            let face = if captions
                .iter()
                .any(|(when, _)| *when >= timeline_at && *when < timeline_at + window)
            {
                0.7
            } else {
                0.0
            };
            windows.push(ca::HighlightWindow {
                at: timeline_at,
                loudness_db: self.window_loudness_db(clip, at, window),
                scene_change: 0.0,
                face_presence: face,
            });
            at += window;
        }
        windows
    }

    fn window_loudness_db(&self, clip: &Item, offset: f64, window: f64) -> f64 {
        let key = match &clip.content {
            Content::Media(cut) => art_key(&cut.media.to_string(), cut.stream),
            _ => return -45.0,
        };
        let Some(peaks) = self.peaks.get(&key) else {
            return -45.0;
        };
        let Some((from, span)) = doc_view::covered(clip) else {
            return -45.0;
        };
        let speed = if doc_view::len_secs(clip.len) > 1e-6 {
            doc_view::dur_secs(span).abs() / doc_view::len_secs(clip.len)
        } else {
            1.0
        };
        let finest = peaks.finest();
        let rate = f64::from(finest.buckets_per_second);
        if rate <= 0.0 || finest.is_empty() {
            return -45.0;
        }
        let first = ((doc_view::secs(from) + offset * speed).max(0.0) * rate) as usize;
        let last = (((doc_view::secs(from) + (offset + window) * speed).max(0.0)) * rate) as usize;
        let (first, last) = (first.min(finest.len()), last.min(finest.len()));
        if last <= first {
            return -45.0;
        }
        let mean: f64 = (first..last)
            .map(|bucket| f64::from(finest.max[bucket].max(-finest.min[bucket])))
            .sum::<f64>()
            / (last - first) as f64;
        if mean > 1e-6 {
            (20.0 * mean.log10()).clamp(-60.0, 0.0)
        } else {
            -60.0
        }
    }

    /// AI highlight finder (local): score 4-second windows by loudness
    /// and caption presence, mark the best five.
    pub(super) fn find_highlights(&mut self, id: &str) {
        let Some(clip) = self.clip(id).cloned() else {
            return;
        };
        let windows = self.highlight_windows(&clip);
        let picked = ca::pick_highlights(&windows, 5, 8.0);
        if picked.is_empty() {
            self.notify(&t("studio.highlightsNone"), false);
            return;
        }
        let markers: Vec<(f64, String)> = picked
            .iter()
            .enumerate()
            .map(|(i, (window, score))| {
                (
                    window.at,
                    format!("Highlight {} ({:.0}%)", i + 1, score * 100.0),
                )
            })
            .collect();
        let count = markers.len();
        self.add_markers(&markers);
        self.notify(&tf("studio.highlightsDone", &[&count]), false);
    }

    /// Auto chapters: scene cuts in this clip become chapter markers,
    /// named from caption keywords. Watching is the scene detector's.
    pub(super) fn auto_chapters(&mut self, id: &str) {
        let Some(clip) = self.clip(id).cloned() else {
            return;
        };
        let (Some(media), Some((from, span))) = (
            doc_view::media_of(self.doc(), &clip),
            doc_view::covered(&clip),
        ) else {
            self.notify(&t("studio.chaptersFailed"), true);
            return;
        };
        if media.path.is_empty() || media.placeholder {
            self.notify(&t("studio.chaptersFailed"), true);
            return;
        }
        let path = media.path.clone();
        let (from_s, to_s) = (
            doc_view::secs(from),
            doc_view::secs(from) + doc_view::dur_secs(span),
        );
        let (lo, hi) = (from_s.min(to_s), from_s.max(to_s));
        let start = doc_view::secs(clip.start);
        let speed = if doc_view::len_secs(clip.len) > 1e-6 {
            doc_view::dur_secs(span).abs() / doc_view::len_secs(clip.len)
        } else {
            1.0
        };
        let captions = self.caption_words();
        self.notify(&t("studio.chaptersLooking"), false);
        spawn_long_in_project(
            move || {
                concat_media::scenes::scene_cuts_with(
                    &path,
                    lo,
                    hi,
                    concat_media::scenes::Sensitivity::Medium,
                )
            },
            move |studio, _, _, found| match found {
                Ok(cuts) => {
                    let timeline_cuts: Vec<f64> = cuts
                        .iter()
                        .map(|cut| start + (cut - lo) / speed.max(1e-6))
                        .collect();
                    let chapters = ca::chapters_from_scenes(start, &timeline_cuts, &captions);
                    let count = chapters.len();
                    studio.add_markers(&chapters);
                    studio.notify(&tf("studio.chaptersDone", &[&count]), false);
                }
                Err(_) => studio.notify(&t("studio.chaptersFailed"), true),
            },
        );
    }

    /// Auto B-roll suggestions: for each caption segment, mark the
    /// library clip whose name best matches its keywords.
    pub(super) fn suggest_broll_markers(&mut self, id: &str) {
        let Some(clip) = self.clip(id).cloned() else {
            return;
        };
        let library: Vec<(String, f64)> = doc_view::bin(self.doc())
            .filter(|(_, media)| !media.path.is_empty())
            .map(|(_, media)| {
                (
                    media.name.clone(),
                    media.length.map_or(0.0, doc_view::len_secs),
                )
            })
            .collect();
        let start = doc_view::secs(clip.start);
        let end = doc_view::end_s(&clip);
        let mut markers: Vec<(f64, String)> = Vec::new();
        for (at, text) in self.caption_words() {
            if at < start || at > end {
                continue;
            }
            if let Some(best) = ca::suggest_broll(&text, &library, 4.0, 1)
                .into_iter()
                .next()
            {
                markers.push((at, format!("B-roll: {}", best.name)));
            }
        }
        if markers.is_empty() {
            self.notify(&t("studio.brollNone"), false);
            return;
        }
        let count = markers.len();
        self.add_markers(&markers);
        self.notify(&tf("studio.brollDone", &[&count]), false);
    }

    /// Lip-sync check: correlate the audio onset envelope with subject
    /// mask motion (centroid movement). Needs peaks and cutout masks;
    /// reports a score and lag, changes nothing.
    pub(super) fn lip_sync_check(&mut self, id: &str) {
        let Some(clip) = self.clip(id).cloned() else {
            return;
        };
        let Some(cutout) = clip.picture.cutout.clone() else {
            self.notify(&t("studio.lipSyncNeedsCutout"), false);
            return;
        };
        let (Some(session), Some(media), Some((from, span))) = (
            self.session.as_ref(),
            doc_view::media_of(self.doc(), &clip),
            doc_view::covered(&clip),
        ) else {
            self.notify(&t("studio.lipSyncNoData"), false);
            return;
        };
        let store = concat_vision::MaskStore::open(&concat_vision::mask_dir(
            std::path::Path::new(session.path()),
            &media.path,
            &cutout.subject,
        ));
        let (from_s, span_s) = (doc_view::secs(from), doc_view::dur_secs(span));
        let steps = 120usize;
        let mut centroids: Vec<Option<(f64, f64)>> = Vec::new();
        for i in 0..=steps {
            let at = from_s + span_s * (i as f64 / steps as f64);
            centroids.push(
                store
                    .mask_at(at)
                    .and_then(|mask| {
                        ca::mask_centroid(mask.bytes(), mask.width(), mask.height(), 128)
                    })
                    .map(|(x, y, _)| (x, y)),
            );
        }
        let motion: Vec<f64> = centroids
            .windows(2)
            .map(|w| match (w[0], w[1]) {
                (Some(a), Some(b)) => (b.0 - a.0).hypot(b.1 - a.1) * 20.0,
                _ => 0.0,
            })
            .collect();
        let len = doc_view::len_secs(clip.len).max(0.1);
        let peaks: Vec<f64> = (0..steps)
            .map(|i| {
                let db = self.window_loudness_db(
                    &clip,
                    len * i as f64 / steps as f64,
                    len / steps as f64,
                );
                10f64.powf(db / 20.0)
            })
            .collect();
        let onsets = ca::onset_envelope(&peaks);
        match ca::lip_sync_score(&onsets, &motion, 6) {
            Some((score, lag)) => {
                let lag_ms = (f64::from(lag) * len / steps as f64 * 1000.0).round() as i64;
                self.notify(
                    &tf(
                        "studio.lipSyncScore",
                        &[&format!("{:.0}", score * 100.0), &lag_ms],
                    ),
                    false,
                );
            }
            None => self.notify(&t("studio.lipSyncNoData"), false),
        }
    }
}

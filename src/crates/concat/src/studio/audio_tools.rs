// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! The audio tools on the clip menu: removing silences and filler
//! words, ducking music under voice, balancing levels, one-click
//! preset chains, and the render cache.
//!
//! Analysis reads the waveform peaks the timeline already holds, so
//! nothing is decoded twice; a clip whose peaks have not arrived yet
//! says so rather than guessing. Every edit lands as one command (or
//! one batch), so one undo takes it back whole.

use concat_host::audio_tools::{self, Span};
use concat_host::render_cache::{self, CachedRange};
use concat_media::silence::{self, SilenceOptions, SilenceRange};

use super::*;

/// The peaks key a clip's waveform is held under, as the bin keys it.
fn peaks_key(clip: &Item) -> Option<String> {
    match &clip.content {
        Content::Media(cut) => Some(art_key(&cut.media.to_string(), cut.stream)),
        _ => None,
    }
}

/// Whether a clip sounds in the mix: it has sound, is not muted, and
/// its lane is not muted.
fn sounding(studio: &Studio, clip: &Item) -> bool {
    doc_view::has_sound(studio.doc(), clip)
        && !clip.sound.muted
        && doc_view::lane(studio.doc(), clip.lane).is_none_or(|lane| !lane.muted)
        && matches!(studio.kind(clip), Kind::Audio | Kind::Video)
}

/// What an analysis found: the ranges, and whether every clip it read
/// had peaks to read.
pub(super) struct SilenceFound {
    pub ranges: Vec<(f64, f64)>,
    pub ready: bool,
}

impl Studio {
    /// Jump-cut zoom assistant: alternate a punch-in scale across
    /// consecutive clips so each cut (or silence-removal join) visibly
    /// reframes. The selection when it holds more than one picture
    /// clip, else every picture clip on the menu clip's lane, in time
    /// order. Existing scale keys on those clips are replaced, in one
    /// undoable batch.
    pub(super) fn jump_cut_zoom(&mut self, id: &str) {
        let Some(menu_clip) = self.clip(id).cloned() else {
            return;
        };
        let mut targets: Vec<(ItemId, Item)> = doc_view::items(self.doc())
            .into_iter()
            .filter(|(_, clip)| matches!(self.kind(clip), Kind::Video))
            .filter(|(item_id, clip)| {
                if self.selection.len() > 1 {
                    self.selection.contains(&item_id.to_string())
                } else {
                    clip.lane == menu_clip.lane
                }
            })
            .filter(|(_, clip)| !self.lane_locked(clip.lane))
            .map(|(item_id, clip)| (item_id, clip.clone()))
            .collect();
        targets.sort_by_key(|(_, clip)| clip.start);
        if targets.len() < 2 {
            self.notify(&t("studio.jumpCutZoomNone"), false);
            return;
        }
        let bases: Vec<f64> = targets
            .iter()
            .map(|(_, clip)| clip.picture.scale.value)
            .collect();
        let scales = concat_host::creator_tools::jump_cut_scales(&bases, 1.15, false);
        let mut commands = Vec::new();
        for ((item_id, clip), scale) in targets.iter().zip(scales) {
            commands.push(Command::ClearClipKeys {
                item: *item_id,
                property: KeyProperty::Scale,
            });
            for at in [
                doc_view::content_at(clip, clip.start),
                doc_view::content_at(clip, doc_view::end(clip)),
            ] {
                commands.push(Command::SetClipKey {
                    item: *item_id,
                    property: KeyProperty::Scale,
                    at,
                    value: scale,
                    ease: model::Ease::LINEAR,
                });
            }
        }
        let count = targets.len();
        self.flush_commit();
        self.apply(Command::Batch { commands });
        self.notify(&tf("studio.jumpCutZoomDone", &[&count]), false);
    }

    // ── silence ──

    /// The clips a silence removal reads: the named ones, or every
    /// sounding clip on the timeline.
    fn silence_clips(&self, items: &[String], timeline: bool) -> Vec<(String, Item)> {
        if timeline {
            return self
                .clips()
                .into_iter()
                .filter(|(_, clip)| sounding(self, clip))
                .map(|(id, clip)| (id, clip.clone()))
                .collect();
        }
        items
            .iter()
            .filter_map(|id| Some((id.clone(), self.clip(id)?.clone())))
            .filter(|(_, clip)| sounding(self, clip))
            .collect()
    }

    /// The silent ranges in the named clips (or the timeline), under
    /// `options`. The timeline's silence is where every sounding clip
    /// is quiet at once; a selection's is where the selected clips are,
    /// held inside their own spans so the gap between two clips far
    /// apart is not taken for a pause in either.
    pub(super) fn silence_found(
        &self,
        items: &[String],
        timeline: bool,
        options: SilenceOptions,
    ) -> SilenceFound {
        let clips = self.silence_clips(items, timeline);
        if clips.is_empty() {
            return SilenceFound {
                ranges: Vec::new(),
                ready: true,
            };
        }
        let mut audible: Vec<SilenceRange> = Vec::new();
        let mut ready = true;
        for (_, clip) in &clips {
            let (Some(speed), Some((from, span))) =
                (doc_view::constant_speed(clip), doc_view::covered(clip))
            else {
                // A speed curve or a reverse: its source-to-timeline
                // map is not the one division this placement does.
                ready = false;
                continue;
            };
            let speed = speed.display();
            if speed <= 0.0 {
                ready = false;
                continue;
            }
            let Some(peaks) = peaks_key(clip).and_then(|key| self.peaks.get(&key)) else {
                ready = false;
                continue;
            };
            let from = doc_view::secs(from);
            let to = from + doc_view::dur_secs(span);
            let start = doc_view::start_s(clip);
            for range in silence::audible_ranges(peaks.finest(), from, to, options.threshold_db) {
                audible.push(SilenceRange {
                    start: start + (range.start - from) / speed,
                    end: start + (range.end - from) / speed,
                });
            }
        }
        let bounds = (
            clips
                .iter()
                .map(|(_, clip)| doc_view::start_s(clip))
                .fold(f64::INFINITY, f64::min),
            clips
                .iter()
                .map(|(_, clip)| doc_view::end_s(clip))
                .fold(f64::NEG_INFINITY, f64::max),
        );
        let mut ranges: Vec<(f64, f64)> =
            silence::gaps_between(&audible, bounds.0, bounds.1, options)
                .into_iter()
                .map(|range| (range.start, range.end))
                .collect();
        if !timeline {
            // Held inside the selected clips' own spans.
            let spans: Vec<(f64, f64)> = clips
                .iter()
                .map(|(_, clip)| (doc_view::start_s(clip), doc_view::end_s(clip)))
                .collect();
            ranges = ranges
                .into_iter()
                .flat_map(|(start, end)| {
                    spans.iter().filter_map(move |(from, to)| {
                        let held = (start.max(*from), end.min(*to));
                        (held.1 - held.0 >= 0.05).then_some(held)
                    })
                })
                .collect();
            ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
            ranges.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
        }
        SilenceFound { ranges, ready }
    }

    /// Opens the silence sheet on the menu clip (or the selection it is
    /// part of), or on the whole timeline.
    pub(super) fn open_silence(&mut self, id: &str, timeline: bool) {
        self.flush_commit();
        self.request_media_art();
        let items = if timeline {
            Vec::new()
        } else if self.selection.len() > 1 && self.selection.iter().any(|held| held == id) {
            self.selection.clone()
        } else {
            vec![id.to_owned()]
        };
        let options = SilenceOptions::default();
        self.confirm = Some(Confirm::RemoveSilences {
            items,
            timeline,
            threshold_db: options.threshold_db,
            min_seconds: options.min_seconds as f32,
            padding_seconds: options.padding_seconds as f32,
        });
    }

    /// The silence sheet's controls moved.
    pub fn confirm_silence(&mut self, threshold_db: f32, min_seconds: f32, padding_seconds: f32) {
        if let Some(Confirm::RemoveSilences {
            threshold_db: held_threshold,
            min_seconds: held_min,
            padding_seconds: held_padding,
            ..
        }) = &mut self.confirm
        {
            *held_threshold = threshold_db.clamp(-80.0, -10.0);
            *held_min = min_seconds.clamp(0.1, 5.0);
            *held_padding = padding_seconds.clamp(0.0, 1.0);
        }
    }

    /// The silence sheet accepted: the ranges out, one undo.
    pub(super) fn remove_silences(
        &mut self,
        items: &[String],
        timeline: bool,
        options: SilenceOptions,
    ) {
        let found = self.silence_found(items, timeline, options);
        if !found.ready {
            self.notify(&t("studio.silenceNotReady"), false);
            return;
        }
        if found.ranges.is_empty() {
            self.notify(&t("studio.silenceNone"), false);
            return;
        }
        let total: f64 = found.ranges.iter().map(|(start, end)| end - start).sum();
        let count = found.ranges.len();
        // The named clips and anything tied to them - a detached sound
        // is cut with its picture, or the two would drift apart.
        let mut named: Vec<ItemId> = Vec::new();
        if !timeline {
            for id in items {
                if let Some(item) = doc_view::parse::<ItemId>(id) {
                    named.push(item);
                    named.extend(self.doc().items.index().tied_to(item));
                }
            }
            named.sort();
            named.dedup();
        }
        self.apply(Command::RippleRemoveRanges {
            items: named,
            ranges: found
                .ranges
                .iter()
                .map(|(start, end)| (doc_view::tick(*start), doc_view::tick(*end)))
                .collect(),
            all_lanes: timeline,
        });
        self.notify(
            &tf("studio.silenceRemoved", &[&count, &format!("{total:.1}")]),
            false,
        );
    }

    // ── filler words ──

    /// Takes the filler words out of the captions' timed words, ripple
    /// cutting every lane so picture, sound and captions stay together.
    pub(super) fn remove_fillers(&mut self) {
        self.flush_commit();
        let mut words: Vec<(String, f64, f64)> = Vec::new();
        for (_, clip) in self.clips() {
            let Some(title) = doc_view::title(clip) else {
                continue;
            };
            if title.words.is_empty() {
                continue;
            }
            let chars: Vec<char> = title.content.chars().collect();
            let base = doc_view::start_s(clip) - doc_view::secs(clip.offset);
            for word in &title.words {
                let text: String = chars
                    .iter()
                    .skip(word.from as usize)
                    .take((word.to.saturating_sub(word.from)) as usize)
                    .collect();
                words.push((text, base + word.start, base + word.end));
            }
        }
        if words.is_empty() {
            self.notify(&t("studio.fillerNoCaptions"), false);
            return;
        }
        let spans = audio_tools::filler_spans(&words, 0.03);
        if spans.is_empty() {
            self.notify(&t("studio.fillerNone"), false);
            return;
        }
        let count = spans.len();
        self.apply(Command::RippleRemoveRanges {
            items: Vec::new(),
            ranges: spans
                .iter()
                .map(|span| (doc_view::tick(span.start), doc_view::tick(span.end)))
                .collect(),
            all_lanes: true,
        });
        self.notify(&tf("studio.fillerRemoved", &[&count]), false);
    }

    // ── ducking and balancing ──

    /// Ducks the menu clip under the voice: the captions' spans where
    /// there are captions, else the other sounding clips over it.
    pub(super) fn duck_under_voice(&mut self, id: &str) {
        self.flush_commit();
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            return;
        };
        if self.lane_locked(clip.lane) {
            self.notify(&t("studio.audioLocked"), false);
            return;
        }
        let (from, to) = (doc_view::start_s(&clip), doc_view::end_s(&clip));
        let mut voice: Vec<Span> = self
            .clips()
            .into_iter()
            .filter(|(_, other)| {
                doc_view::title(other).is_some_and(|title| !title.words.is_empty())
            })
            .filter_map(|(_, other)| Span::new(doc_view::start_s(other), doc_view::end_s(other)))
            .collect();
        if voice.is_empty() {
            voice = self
                .clips()
                .into_iter()
                .filter(|(other_id, other)| {
                    other_id != id && other.lane != clip.lane && sounding(self, other)
                })
                .filter_map(|(_, other)| {
                    Span::new(doc_view::start_s(other), doc_view::end_s(other))
                })
                .collect();
        }
        let base = clip.sound.volume.value;
        if base <= 0.0 {
            self.notify(&t("studio.duckSilent"), false);
            return;
        }
        let keys = audio_tools::duck_keys(&voice, from, to, base);
        if keys.is_empty() {
            self.notify(&t("studio.duckNoVoice"), false);
            return;
        }
        let offset = doc_view::secs(clip.offset);
        let mut commands = vec![Command::ClearClipKeys {
            item,
            property: KeyProperty::Volume,
        }];
        for (at, gain) in keys {
            commands.push(Command::SetClipKey {
                item,
                property: KeyProperty::Volume,
                at: doc_view::tick(offset + (at - from)),
                value: gain,
                ease: model::Ease::LINEAR,
            });
        }
        self.apply(Command::Batch { commands });
        self.notify(&t("studio.duckDone"), false);
    }

    /// Brings every sounding clip (or the selection's) to one level,
    /// measured from the peaks each clip shows.
    pub(super) fn balance_levels(&mut self, id: &str) {
        self.flush_commit();
        self.request_media_art();
        let targets: Vec<(String, Item)> =
            if self.selection.len() > 1 && self.selection.iter().any(|held| held == id) {
                self.selection
                    .iter()
                    .filter_map(|held| Some((held.clone(), self.clip(held)?.clone())))
                    .collect()
            } else {
                self.clips()
                    .into_iter()
                    .map(|(held, clip)| (held, clip.clone()))
                    .collect()
            };
        let mut commands = Vec::new();
        let mut waiting = false;
        for (held, clip) in targets {
            if !sounding(self, &clip) || self.lane_locked(clip.lane) {
                continue;
            }
            let Some(item) = doc_view::parse::<ItemId>(&held) else {
                continue;
            };
            let level = self.clip_level_db(&clip);
            if level.is_none() {
                waiting = true;
                continue;
            }
            let gain = audio_tools::balance_gain(level, audio_tools::BALANCE_TARGET_DB);
            let mut after = clip.clone();
            crate::batch_volume::set_level(
                &mut after,
                &clip,
                gain,
                doc_view::tick(doc_view::secs(clip.offset)),
            );
            if after.sound.volume.value != clip.sound.volume.value {
                commands.push(Command::UpdateClip {
                    item,
                    patch: ItemPatch {
                        volume: Some(after.sound.volume.value),
                        ..ItemPatch::default()
                    },
                });
            }
            commands.extend(key_commands(item, &clip, &after));
        }
        if commands.is_empty() {
            self.notify(
                &if waiting {
                    t("studio.silenceNotReady")
                } else {
                    t("studio.balanceNone")
                },
                false,
            );
            return;
        }
        let count = commands.len();
        self.apply(Command::Batch { commands });
        self.notify(&tf("studio.balanceDone", &[&count]), false);
    }

    /// A clip's measured level in dBFS from its peaks: the mean bucket
    /// peak over what it shows, which tracks speech level well enough
    /// to balance by. `None` while its peaks have not arrived.
    fn clip_level_db(&self, clip: &Item) -> Option<f64> {
        let peaks = peaks_key(clip).and_then(|key| self.peaks.get(&key))?;
        let (from, span) = doc_view::covered(clip)?;
        let finest = peaks.finest();
        let rate = f64::from(finest.buckets_per_second);
        if rate <= 0.0 || finest.is_empty() {
            return None;
        }
        let first = ((doc_view::secs(from).max(0.0) * rate) as usize).min(finest.len());
        let last =
            (((doc_view::secs(from) + doc_view::dur_secs(span)) * rate) as usize).min(finest.len());
        if last <= first {
            return None;
        }
        let mean: f64 = (first..last)
            .map(|bucket| f64::from(finest.max[bucket].max(-finest.min[bucket])))
            .sum::<f64>()
            / (last - first) as f64;
        (mean > 1e-6).then(|| 20.0 * mean.log10())
    }

    // ── preset chains ──

    /// Lays a preset chain of audio packages on the menu clip (or the
    /// selection it is part of), skipping any already on it, as one
    /// edit.
    pub(super) fn apply_audio_preset(&mut self, id: &str, packages: &[&str]) {
        self.flush_commit();
        if !self.selection.iter().any(|held| held == id) {
            self.selection = vec![id.to_owned()];
            self.transition_selected = None;
        }
        let mut commands = Vec::new();
        for held in self.edit_targets() {
            let (Some(clip), Some(item)) = (self.clip(&held).cloned(), doc_view::parse(&held))
            else {
                continue;
            };
            let mut chain = doc_view::chain_owned(&clip.filters);
            let mut added = false;
            for package in packages {
                if !chain.iter().any(|entry| entry.package == *package) {
                    chain.push(doc_view::new_effect(package));
                    added = true;
                }
            }
            if added {
                commands.push(Command::UpdateClip {
                    item,
                    patch: ItemPatch {
                        filters: Some(chain),
                        ..ItemPatch::default()
                    },
                });
            }
        }
        if commands.is_empty() {
            self.notify(&t("studio.presetAlready"), false);
            return;
        }
        let command = match commands.len() {
            1 => commands.remove(0),
            _ => Command::Batch { commands },
        };
        self.apply(command);
        self.inspector_jump = (self.inspector_jump.0 + 1, "Audio", "AudioEffects");
    }

    // ── waveform zoom ──

    /// The waveform's amplitude zoom, remembered.
    pub(super) fn set_waveform_zoom(&mut self, zoom: f32) {
        self.prefs.waveform_zoom = Some(zoom.clamp(1.0, 4.0));
        self.prefs.save(&self.host.dirs);
    }

    // ── the render cache ──

    /// The cached range as playback may use it: loaded from the
    /// project's cache, and current only while the document still
    /// hashes to what it was rendered from. The hash is recomputed
    /// once per document revision, not once per frame.
    pub(super) fn render_cache_current(&mut self) -> Option<(CachedRange, std::path::PathBuf)> {
        let session = self.session.as_ref()?;
        let project = std::path::PathBuf::from(session.path());
        if self.render_cache_for != session.path() {
            self.render_cache = render_cache::load(&project);
            self.render_cache_for = session.path().to_owned();
            self.render_cache_checked = u64::MAX;
            self.render_cache_valid = false;
        }
        let cached = self.render_cache.clone()?;
        if self.render_cache_checked != self.revision {
            self.render_cache_checked = self.revision;
            let (width, height) = self.output_size();
            let text = concat_doc::file::write(&session.document());
            let hash = render_cache::doc_hash(&text, cached.start, cached.end, width, height);
            self.render_cache_valid = hash == cached.hash;
        }
        self.render_cache_valid.then(|| {
            (
                cached.clone(),
                project.join("cache").join("render").join(&cached.file),
            )
        })
    }

    /// The cached range for the timeline's bar: `(start, end)` while
    /// it is current, as last checked.
    pub(super) fn render_cache_bar(&self) -> Option<(f32, f32)> {
        if !self.render_cache_valid {
            return None;
        }
        self.render_cache
            .as_ref()
            .map(|cached| (cached.start as f32, cached.end as f32))
    }

    /// How much the render cache holds, for its menu row.
    pub(super) fn render_cache_size(&self) -> u64 {
        self.session.as_ref().map_or(0, |session| {
            render_cache::size(std::path::Path::new(session.path()))
        })
    }

    /// Renders the selection's span (or the menu clip's) to the cache.
    pub(super) fn render_cache_range(&mut self, id: &str) {
        self.flush_commit();
        if self.render_cache_job {
            self.notify(&t("studio.renderCacheBusy"), false);
            return;
        }
        let span = if self.selection.len() > 1 && self.selection.iter().any(|held| held == id) {
            let starts = self
                .selection
                .iter()
                .filter_map(|held| self.clip(held))
                .map(doc_view::start_s)
                .fold(f64::INFINITY, f64::min);
            let ends = self
                .selection
                .iter()
                .filter_map(|held| self.clip(held))
                .map(doc_view::end_s)
                .fold(f64::NEG_INFINITY, f64::max);
            (starts, ends)
        } else {
            match self.clip(id) {
                Some(clip) => (doc_view::start_s(clip), doc_view::end_s(clip)),
                None => return,
            }
        };
        let (start, end) = span;
        if !(end > start) {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let job = match self.host.exporter.begin() {
            Ok(job) => job,
            Err(_) => {
                self.notify(&t("studio.renderCacheBusy"), false);
                return;
            }
        };
        let project = session.document();
        let project_dir = std::path::PathBuf::from(session.path());
        let (width, height) = self.output_size();
        let hash = render_cache::doc_hash(
            &concat_doc::file::write(&project),
            start,
            end,
            width,
            height,
        );
        let output = render_cache::file_for(&project_dir, &hash);
        if let Err(error) = std::fs::create_dir_all(render_cache::dir(&project_dir)) {
            self.notify(&tf("studio.renderCacheFailed", &[&error.to_string()]), true);
            return;
        }
        let hdr = doc_view::sequence(self.doc())
            .is_some_and(|sequence| sequence.frame.color != model::ColorSpace::Sdr);
        let spec = concat_host::export::ExportSpec {
            output: output.to_string_lossy().into_owned(),
            crf: 18,
            preset: "fast".into(),
            codec: if hdr {
                concat_host::export::VideoCodec::Hevc
            } else {
                concat_host::export::VideoCodec::H264
            },
            ten_bit: hdr,
            rate_mode: Default::default(),
            bitrate_kbps: 0,
            color_range: Default::default(),
            hdr,
        };
        let titles = std::sync::Arc::clone(&self.host.titles);
        let compositor = self.host.monitor.off_thread();
        self.render_cache_job = true;
        self.pause();
        self.notify(&t("studio.renderCacheStarted"), false);
        spawn_long_in_project(
            move || {
                let cancel = job.cancel_flag();
                let Some(titles) = titles.clips_unless(&project, width, height, cancel) else {
                    return Err(concat_core::Halt::Cancelled);
                };
                let titles = titles.into_iter().map(|title| title.clip).collect();
                let mut request =
                    concat_host::export::request_for(&project, &project_dir, &spec, titles);
                request.clips = render_cache::range_clips(request.clips, start, end);
                request.effect_time_offset = start;
                request.resume = None;
                concat_host::export::run_on(&request, compositor, cancel, |_| {})?;
                let bytes = std::fs::metadata(&output).map_or(0, |meta| meta.len());
                let cached = CachedRange {
                    start,
                    end,
                    hash,
                    file: output
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    bytes,
                };
                render_cache::store(&project_dir, &cached).map_err(concat_core::Halt::Failed)?;
                render_cache::prune(&project_dir, render_cache::CACHE_CAP_BYTES, Some(&output));
                Ok(cached)
            },
            move |studio, _, _, result| {
                studio.render_cache_job = false;
                match result {
                    Ok(cached) => {
                        studio.render_cache = Some(cached);
                        studio.render_cache_for = studio
                            .session
                            .as_ref()
                            .map(|session| session.path().to_owned())
                            .unwrap_or_default();
                        studio.render_cache_checked = u64::MAX;
                        studio.flat = None;
                        studio.sync_audio();
                        studio.request_preview();
                        // Current only if the edit stood still while it
                        // rendered; the check says which.
                        if studio.render_cache_current().is_some() {
                            studio.notify(&t("studio.renderCacheDone"), false);
                        } else {
                            studio.notify(&t("studio.renderCacheStale"), false);
                        }
                    }
                    Err(concat_core::Halt::Cancelled) => {
                        studio.notify(&t("studio.renderCacheCancelled"), false);
                    }
                    Err(concat_core::Halt::Failed(error)) => {
                        studio.notify(&tf("studio.renderCacheFailed", &[&error]), true);
                    }
                }
            },
        );
    }

    /// Clears the render cache and plays the edit itself again.
    pub(super) fn clear_render_cache(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let project = std::path::PathBuf::from(session.path());
        let gone = render_cache::clear(&project);
        self.render_cache = None;
        self.render_cache_valid = false;
        self.render_cache_checked = u64::MAX;
        self.flat = None;
        self.sync_audio();
        self.request_preview();
        self.notify(
            &tf(
                "studio.renderCacheCleared",
                &[&format!("{:.1}", gone as f64 / 1_048_576.0)],
            ),
            false,
        );
    }
}

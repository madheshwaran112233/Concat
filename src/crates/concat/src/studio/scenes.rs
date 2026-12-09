// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Split by scenes: a video clip cut at every shot change inside it.
//!
//! The watching is `concat_media::scenes`, on the long lane, over only
//! the stretch of the file the clip shows. What lands here is source
//! seconds; they are placed on the timeline through the clip's trim
//! and its constant speed, and cut latest first in one batch, as Cut
//! on beats cuts - a split keeps the clip's id on its head, so each
//! earlier cut finds the same clip still under it, and one undo takes
//! the whole thing back.
//!
//! A clip on a speed curve or playing in reverse is refused rather
//! than cut in the wrong places: its source-to-timeline map is not
//! the one division this placement does. The clip is also read again
//! when the watching lands - it may have been trimmed or deleted
//! meanwhile - and a clip no longer showing the stretch that was
//! watched is left alone; one that only moved along the timeline is
//! cut where it now sits, since the cuts are placed from its start.
//!
//! Every refusal says so in the window and the log. This used to
//! return silently on several paths, and the detector's one
//! threshold missed ordinary cuts between similar shots, so the
//! menu row could look like it did nothing at all. The sensitivity
//! is the clip menu's three rows, remembered in the preferences.

use super::*;

/// The shortest piece, in timeline seconds, a scene cut may leave.
/// The watching already keeps its cuts a shortest scene apart in
/// source time; at speed that shrinks on the timeline, and a sliver
/// of a clip is nobody's scene.
const MIN_PIECE: f64 = 0.2;

/// The clip as it was when its scenes were asked for: enough to tell,
/// when the watching lands, whether it is still that clip showing
/// that stretch at that speed.
struct Watched {
    id: String,
    item: ItemId,
    lane: LaneId,
    len: TickLen,
    offset: Tick,
    media: MediaId,
    /// The stretch of the file the clip shows, in source seconds.
    from: f64,
    to: f64,
    speed: f64,
    sensitivity: concat_media::scenes::Sensitivity,
}

/// Where source-second cuts land on the timeline of a clip starting
/// at `start` showing its file from `from` at `speed`, keeping only
/// cuts that leave a piece of at least [`MIN_PIECE`] at either end
/// and between cuts. Sorted, each once.
fn placed(cuts: &[f64], from: f64, speed: f64, start: f64, end: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    let mut sorted: Vec<f64> = cuts
        .iter()
        .map(|cut| start + (cut - from) / speed)
        .filter(|at| *at >= start + MIN_PIECE && *at <= end - MIN_PIECE)
        .collect();
    sorted.sort_by(f64::total_cmp);
    for at in sorted {
        if out.last().is_none_or(|held| at - held >= MIN_PIECE) {
            out.push(at);
        }
    }
    out
}

impl Studio {
    /// Split by scenes, from the clip menu: watch the stretch of the
    /// file this clip shows at the remembered sensitivity, then cut
    /// it at the shot changes found.
    pub(crate) fn split_by_scenes(&mut self, id: &str) {
        let sensitivity = self.prefs.scene_sensitivity();
        self.split_by_scenes_at(id, sensitivity);
    }

    /// Split by scenes at a sensitivity the menu just chose: the
    /// choice is remembered for next time, then the watching starts.
    pub(crate) fn split_by_scenes_at(&mut self, id: &str, chosen: crate::prefs::SceneSensitivity) {
        if self.prefs.scene_sensitivity() != chosen {
            self.prefs.scene_sensitivity = Some(chosen);
            self.prefs.save(&self.host.dirs);
        }
        let sensitivity = match chosen {
            crate::prefs::SceneSensitivity::Low => concat_media::scenes::Sensitivity::Low,
            crate::prefs::SceneSensitivity::Medium => concat_media::scenes::Sensitivity::Medium,
            crate::prefs::SceneSensitivity::High => concat_media::scenes::Sensitivity::High,
        };
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            log::warn!("scenes: {id} is not a clip on the timeline; nothing split");
            return;
        };
        if self.kind(&clip) != Kind::Video {
            log::warn!("scenes: {id} is not a video clip; nothing split");
            self.notify(&t("studio.scenesNotVideo"), false);
            return;
        }
        if self.lane_locked(clip.lane) {
            log::warn!("scenes: {id} is on a locked track; nothing split");
            self.notify(&t("studio.scenesLocked"), false);
            return;
        }
        let Some(speed) = doc_view::constant_speed(&clip).map(model::Speed::display) else {
            self.notify(&t("studio.scenesUnsupported"), false);
            return;
        };
        if speed <= 0.0 {
            self.notify(&t("studio.scenesUnsupported"), false);
            return;
        }
        let (Some(media), Some((from, span))) =
            (doc_view::media_id(&clip), doc_view::covered(&clip))
        else {
            log::warn!("scenes: {id} has no source stretch to watch; nothing split");
            self.notify(&t("studio.scenesFailed"), true);
            return;
        };
        let Some(file) = doc_view::media(self.doc(), media)
            .filter(|file| !file.path.is_empty() && !file.placeholder)
        else {
            log::warn!("scenes: {id}'s file is missing or a placeholder; nothing split");
            self.notify(&t("studio.scenesMissing"), true);
            return;
        };
        let path = file.path.clone();
        let watched = Watched {
            id: id.to_owned(),
            item,
            lane: clip.lane,
            len: clip.len,
            offset: clip.offset,
            media,
            from: doc_view::secs(from),
            to: doc_view::secs(from + span),
            speed,
            sensitivity,
        };
        let (from, to) = (watched.from, watched.to);
        log::info!(
            "scenes: watching {id} from {from:.2}s to {to:.2}s of its file at {} sensitivity",
            sensitivity.label()
        );
        self.notify(&t("studio.scenesLooking"), false);
        spawn_long_in_project(
            move || concat_media::scenes::scene_cuts_with(&path, from, to, sensitivity),
            move |studio, _, _, found| studio.scenes_landed(watched, found),
        );
    }

    /// The watching landed: cut the clip at the scenes found, if it
    /// is still the clip that was watched.
    fn scenes_landed(&mut self, watched: Watched, found: Result<Vec<f64>, String>) {
        let cuts = match found {
            Ok(cuts) => cuts,
            Err(error) => {
                log::warn!("scenes: {} could not be watched: {error}", watched.id);
                self.notify(&t("studio.scenesFailed"), true);
                return;
            }
        };
        // Still the clip that was watched, showing the same stretch
        // at the same speed? Its start may have moved - the cuts are
        // placed from wherever it sits now - but a trim, a speed
        // change or a deletion means the watched stretch is no
        // longer what is on the timeline.
        let Some(now_start) = self.clip(&watched.id).and_then(|clip| {
            (clip.lane == watched.lane
                && clip.len == watched.len
                && clip.offset == watched.offset
                && doc_view::media_id(clip) == Some(watched.media)
                && doc_view::constant_speed(clip).map(model::Speed::display) == Some(watched.speed)
                && !self.lane_locked(clip.lane))
            .then_some(clip.start)
        }) else {
            log::warn!(
                "scenes: {} changed while its scenes were being found; left as it is",
                watched.id
            );
            self.notify(&t("studio.scenesChanged"), false);
            return;
        };
        let rate = doc_view::sequence(self.doc())
            .map_or(concat_doc::Rate::FPS_30, |sequence| sequence.frame.rate);
        let edge = concat_doc::commands::MIN_LEN;
        let (start, end) = (now_start, now_start + watched.len);
        // On the frame grid, inside the clip, each once: snapping two
        // close cuts can land them on the one frame.
        let mut points: Vec<Tick> = placed(
            &cuts,
            watched.from,
            watched.speed,
            doc_view::secs(start),
            doc_view::secs(end),
        )
        .into_iter()
        .map(|at| {
            let at = doc_view::tick(at);
            rate.snap(at, concat_doc::Snap::Nearest).unwrap_or(at)
        })
        .filter(|at| *at > start + edge && *at + edge < end)
        .collect();
        points.sort();
        points.dedup();
        log::info!(
            "scenes: {} cut(s) found in {} at {} sensitivity, {} on the timeline",
            cuts.len(),
            watched.id,
            watched.sensitivity.label(),
            points.len()
        );
        if points.is_empty() {
            // Say what would help: a higher sensitivity, when there
            // is one above the one just used.
            let message = if watched.sensitivity == concat_media::scenes::Sensitivity::High {
                t("studio.scenesNone")
            } else {
                t("studio.scenesNoneTryHigher")
            };
            self.notify(&message, false);
            return;
        }
        // Latest first, in one batch: see the module note. One
        // command, so one undo takes every cut back. Sound detached
        // from this clip and still linked to it is cut at the same
        // places, or the picture would be in scenes and its sound
        // one long clip across them.
        let mut targets = vec![watched.item];
        for (id, clip) in doc_view::items(self.doc()) {
            if clip
                .link
                .as_ref()
                .is_some_and(|link| link.to == watched.item)
                && !self.lane_locked(clip.lane)
            {
                targets.push(id);
            }
        }
        let commands: Vec<Command> = points
            .into_iter()
            .rev()
            .map(|at| Command::SplitClips {
                items: targets.clone(),
                at,
            })
            .collect();
        let clips_before = self.clips().len();
        self.flush_commit();
        self.selection = vec![watched.id.clone()];
        self.apply(Command::Batch { commands });
        // A split that lands nowhere is a silent no-op in the
        // document, so the count is checked before claiming the
        // pieces: claiming a split that did not happen is how this
        // read as broken.
        let made = self.clips().len().saturating_sub(clips_before);
        if made == 0 {
            log::warn!(
                "scenes: the cuts for {} did not land on the timeline",
                watched.id
            );
            self.notify(&t("studio.scenesFailed"), true);
            return;
        }
        // Select every piece, so the splits are visible at a glance.
        let pieces_now: Vec<String> = self
            .clips()
            .into_iter()
            .filter(|(_, clip)| {
                clip.lane == watched.lane && clip.start >= start && clip.start < end
            })
            .map(|(id, _)| id)
            .collect();
        if !pieces_now.is_empty() {
            self.selection = pieces_now;
        }
        let pieces = self
            .clips()
            .into_iter()
            .filter(|(_, clip)| {
                clip.lane == watched.lane && clip.start >= start && clip.start < end
            })
            .count()
            .max(2);
        log::info!("scenes: {} split into {pieces} pieces", watched.id);
        self.notify(&tf("studio.scenesDone", &[&pieces]), false);
    }
}

#[cfg(test)]
mod tests {
    use super::placed;

    #[test]
    fn cuts_land_through_trim_and_speed() {
        // A clip at 10 s showing its file from 30 s at double speed:
        // a cut at source 34 s is two timeline seconds in.
        assert_eq!(placed(&[34.0], 30.0, 2.0, 10.0, 20.0), vec![12.0]);
        // At half speed the same cut is eight seconds in.
        assert_eq!(placed(&[34.0], 30.0, 0.5, 10.0, 20.0), vec![18.0]);
    }

    #[test]
    fn cuts_at_the_ends_leave_no_sliver() {
        let cuts = [30.1, 39.9];
        assert!(placed(&cuts, 30.0, 1.0, 0.0, 10.0).is_empty());
    }

    #[test]
    fn close_and_repeated_cuts_are_one() {
        let cuts = [35.0, 35.05, 35.0, 37.0];
        assert_eq!(placed(&cuts, 30.0, 1.0, 0.0, 10.0), vec![5.0, 7.0]);
    }

    #[test]
    fn cuts_outside_the_clip_are_dropped() {
        let cuts = [10.0, 35.0, 90.0];
        assert_eq!(placed(&cuts, 30.0, 1.0, 0.0, 10.0), vec![5.0]);
    }
}

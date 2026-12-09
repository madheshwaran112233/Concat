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
//! when the watching lands - it may have been trimmed, moved or
//! deleted meanwhile - and a clip that is no longer the one that was
//! watched is left alone.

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
    start: Tick,
    len: TickLen,
    offset: Tick,
    media: MediaId,
    /// The stretch of the file the clip shows, in source seconds.
    from: f64,
    to: f64,
    speed: f64,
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
    /// file this clip shows, then cut it at the shot changes found.
    pub(crate) fn split_by_scenes(&mut self, id: &str) {
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            return;
        };
        if self.kind(&clip) != Kind::Video || self.lane_locked(clip.lane) {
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
            return;
        };
        let Some(file) = doc_view::media(self.doc(), media)
            .filter(|file| !file.path.is_empty() && !file.placeholder)
        else {
            return;
        };
        let path = file.path.clone();
        let watched = Watched {
            id: id.to_owned(),
            item,
            lane: clip.lane,
            start: clip.start,
            len: clip.len,
            offset: clip.offset,
            media,
            from: doc_view::secs(from),
            to: doc_view::secs(from + span),
            speed,
        };
        let (from, to) = (watched.from, watched.to);
        self.notify(&t("studio.scenesLooking"), false);
        spawn_long_in_project(
            move || concat_media::scenes::scene_cuts(&path, from, to),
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
        let unchanged = self.clip(&watched.id).is_some_and(|clip| {
            clip.lane == watched.lane
                && clip.start == watched.start
                && clip.len == watched.len
                && clip.offset == watched.offset
                && doc_view::media_id(clip) == Some(watched.media)
                && doc_view::constant_speed(clip).map(model::Speed::display) == Some(watched.speed)
                && !self.lane_locked(clip.lane)
        });
        if !unchanged {
            self.notify(&t("studio.scenesChanged"), false);
            return;
        }
        let rate = doc_view::sequence(self.doc())
            .map_or(concat_doc::Rate::FPS_30, |sequence| sequence.frame.rate);
        let edge = concat_doc::commands::MIN_LEN;
        let (start, end) = (watched.start, watched.start + watched.len);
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
        if points.is_empty() {
            self.notify(&t("studio.scenesNone"), false);
            return;
        }
        let pieces = points.len() + 1;
        // Latest first, in one batch: see the module note.
        let commands: Vec<Command> = points
            .into_iter()
            .rev()
            .map(|at| Command::SplitClips {
                items: vec![watched.item],
                at,
            })
            .collect();
        self.flush_commit();
        self.selection = vec![watched.id];
        self.apply(Command::Batch { commands });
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

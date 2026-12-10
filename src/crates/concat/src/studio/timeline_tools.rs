// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah
//! Markers, clip search, the two-sided trims' menu steps, lift/extract,
//! loop-by-repeat and multicam sync/angle switching.

use super::*;

/// The colours a marker cycles through; none is the window's own.
const MARKER_COLOURS: [(u8, u8, u8); 6] = [
    (240, 80, 80),
    (240, 160, 60),
    (240, 220, 80),
    (90, 200, 120),
    (80, 160, 240),
    (180, 110, 240),
];

impl Studio {
    /// The showing sequence's markers, in time order.
    pub(super) fn markers(&self) -> Vec<model::Marker> {
        doc_view::sequence(self.doc())
            .map(|sequence| {
                sequence
                    .markers
                    .iter()
                    .filter_map(|entry| entry.known().cloned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Marker instants, for snapping.
    pub(super) fn marker_times(&self) -> Vec<f32> {
        self.markers()
            .iter()
            .map(|marker| marker.at.display_seconds() as f32)
            .collect()
    }

    pub fn add_marker(&mut self, name: &str) {
        let Some(sequence) = doc_view::showing(self.doc()) else {
            return;
        };
        let name = if name.trim().is_empty() {
            tf("studio.markerNumbered", &[&(self.markers().len() + 1)])
        } else {
            name.trim().to_owned()
        };
        self.apply(Command::AddMarker {
            sequence,
            at: doc_view::tick(f64::from(self.playhead)),
            name,
            color: None,
        });
    }

    /// The marker nearest the playhead, when one is within two seconds.
    fn nearest_marker(&self) -> Option<model::Marker> {
        self.markers()
            .into_iter()
            .min_by(|a, b| {
                let da = (a.at.display_seconds() - f64::from(self.playhead)).abs();
                let db = (b.at.display_seconds() - f64::from(self.playhead)).abs();
                da.total_cmp(&db)
            })
            .filter(|marker| (marker.at.display_seconds() - f64::from(self.playhead)).abs() <= 2.0)
    }

    pub fn rename_nearest_marker(&mut self, name: &str) {
        let (Some(sequence), Some(marker)) = (doc_view::showing(self.doc()), self.nearest_marker())
        else {
            self.notify(&t("studio.noMarkerNear"), true);
            return;
        };
        if name.trim().is_empty() {
            self.notify(&t("studio.markerNeedsName"), true);
            return;
        }
        self.apply(Command::UpdateMarker {
            sequence,
            marker: marker.id,
            at: None,
            name: Some(name.trim().to_owned()),
            color: None,
        });
    }

    pub fn cycle_nearest_marker_colour(&mut self) {
        let (Some(sequence), Some(marker)) = (doc_view::showing(self.doc()), self.nearest_marker())
        else {
            self.notify(&t("studio.noMarkerNear"), true);
            return;
        };
        let current = marker.color.map(|colour| (colour.r, colour.g, colour.b));
        let next = match current {
            None => Some(MARKER_COLOURS[0]),
            Some(rgb) => {
                let at = MARKER_COLOURS.iter().position(|held| *held == rgb);
                match at {
                    Some(index) if index + 1 < MARKER_COLOURS.len() => {
                        Some(MARKER_COLOURS[index + 1])
                    }
                    _ => None,
                }
            }
        };
        self.apply(Command::UpdateMarker {
            sequence,
            marker: marker.id,
            at: None,
            name: None,
            color: Some(next.map(|(r, g, b)| model::Color::rgb(r, g, b))),
        });
    }

    pub fn remove_nearest_marker(&mut self) {
        let (Some(sequence), Some(marker)) = (doc_view::showing(self.doc()), self.nearest_marker())
        else {
            self.notify(&t("studio.noMarkerNear"), true);
            return;
        };
        self.apply(Command::RemoveMarker {
            sequence,
            marker: marker.id,
        });
    }

    pub fn jump_to_marker(&mut self, id: &str) {
        if let Some(marker) = self.markers().into_iter().find(|m| m.id.to_string() == id) {
            self.playhead = marker.at.display_seconds() as f32;
        }
    }

    /// Clip search: the next (or previous) clip whose name or title words
    /// contain `text`, from the playhead, wrapping. Selects it and puts
    /// the playhead on its start.
    pub fn search_clips(&mut self, text: &str, forward: bool) {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            return;
        }
        let mut matches: Vec<(String, f64)> = doc_view::items(self.doc())
            .into_iter()
            .filter(|(_, item)| {
                item.name.to_lowercase().contains(&needle)
                    || matches!(&item.content, Content::Title(title)
                        if title.content.to_lowercase().contains(&needle))
                    || doc_view::media_of(self.doc(), item)
                        .is_some_and(|media| media.name.to_lowercase().contains(&needle))
            })
            .map(|(id, item)| (id.to_string(), doc_view::start_s(item)))
            .collect();
        matches.sort_by(|a, b| a.1.total_cmp(&b.1));
        if matches.is_empty() {
            self.notify(&tf("studio.noClipMatches", &[&text.trim()]), true);
            return;
        }
        let playhead = f64::from(self.playhead);
        let picked = if forward {
            matches
                .iter()
                .find(|(id, start)| {
                    *start > playhead + 0.001
                        || (*start >= playhead - 0.001 && !self.selection.contains(id))
                })
                .or_else(|| matches.first())
        } else {
            matches
                .iter()
                .rev()
                .find(|(_, start)| *start < playhead - 0.001)
                .or_else(|| matches.last())
        };
        if let Some((id, start)) = picked.cloned() {
            self.flush_commit();
            self.selection = vec![id];
            self.transition_selected = None;
            self.playhead = start as f32;
        }
    }

    /// Lift: the selection goes, the gap stays. Extract: it goes and the
    /// gap closes. (Ripple delete is extract under its other name; both
    /// spellings are kept because editors arrive knowing one of them.)
    pub fn lift_selected(&mut self) {
        self.remove_selected(false);
    }

    pub fn extract_selected(&mut self) {
        self.remove_selected(true);
    }

    /// One menu step of a two-sided trim on clip `id`.
    pub fn trim_mode_step(&mut self, id: &str, mode: &str, seconds: f64) {
        let Some(item) = doc_view::parse::<ItemId>(id) else {
            return;
        };
        let mode = match mode {
            "slip" => concat_doc::commands::TrimMode::Slip,
            "slide" => concat_doc::commands::TrimMode::Slide,
            _ => concat_doc::commands::TrimMode::Roll,
        };
        let Some(delta) = TickDur::from_display_seconds(seconds) else {
            return;
        };
        self.apply(Command::TrimModeClip { item, mode, delta });
    }

    /// Loop by repeat: a copy laid after the clip, so it plays again.
    /// (The Animate panel's motion loop is the other loop; this one is
    /// the content repeating, said as such in the menu.)
    pub fn loop_clip(&mut self, id: &str) {
        let Some(item) = doc_view::parse::<ItemId>(id) else {
            return;
        };
        self.flush_commit();
        self.selection = vec![id.to_owned()];
        self.apply(Command::DuplicateClips { items: vec![item] });
    }

    pub fn toggle_keep_pitch(&mut self, id: &str) {
        let (Some(item), Some(clip)) = (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
        else {
            return;
        };
        self.apply(Command::UpdateClip {
            item,
            patch: ItemPatch {
                keep_pitch: Some(!clip.sound.keep_pitch),
                ..Default::default()
            },
        });
    }

    /// The selected clips with sound and peaks on hand, earliest first:
    /// multicam's angles.
    fn multicam_angles(&self) -> Vec<(ItemId, Item)> {
        let mut angles: Vec<(ItemId, Item)> = self
            .selection
            .iter()
            .filter_map(|id| {
                let item_id = doc_view::parse::<ItemId>(id)?;
                let clip = self.clip(id)?.clone();
                Some((item_id, clip))
            })
            .collect();
        angles.sort_by_key(|(_, clip)| clip.start);
        angles
    }

    /// One clip's peak envelope over its window, at a shared coarse rate.
    fn envelope(&self, clip: &Item) -> Option<(Vec<f32>, f64)> {
        let Content::Media(cut) = &clip.content else {
            return None;
        };
        let key = art_key(&cut.media.to_string(), cut.stream);
        let peaks = self.peaks.get(&key)?;
        // About 50 buckets a second whatever the file was bucketed at.
        let level = peaks.level_for(0.02);
        let rate = f64::from(level.buckets_per_second);
        if rate <= 0.0 {
            return None;
        }
        let from = doc_view::in_point_s(clip);
        let span = doc_view::covered(clip)
            .map(|(_, span)| doc_view::dur_secs(span))
            .unwrap_or_else(|| doc_view::len_s(clip));
        if span <= 0.0 {
            return None;
        }
        let first = (from * rate).floor().max(0.0) as usize;
        let count = ((span * rate).ceil() as usize).min(level.len().saturating_sub(first));
        if count < 8 {
            return None;
        }
        let envelope = (first..first + count)
            .map(|index| level.max[index].max(-level.min[index]))
            .collect();
        Some((envelope, rate))
    }

    /// Sync the selected angles by their sound: the earliest clip is the
    /// reference, each other moves so its envelope lines up with the
    /// reference's. One Batch, one undo. A weak match is refused rather
    /// than moved on a guess.
    pub fn multicam_sync(&mut self) {
        let angles = self.multicam_angles();
        if angles.len() < 2 {
            self.notify(&t("studio.multicamSelect"), true);
            return;
        }
        let Some((reference, rate)) = self.envelope(&angles[0].1) else {
            self.notify(&t("studio.multicamNoPeaks"), true);
            return;
        };
        let reference_start = doc_view::start_s(&angles[0].1);
        let mut moves = Vec::new();
        for (item_id, clip) in &angles[1..] {
            if doc_view::constant_speed(clip).is_none()
                || (doc_view::speed(clip) - 1.0).abs() > 0.001
            {
                self.notify(&t("studio.multicamSpeed"), true);
                return;
            }
            let Some((envelope, other_rate)) = self.envelope(clip) else {
                self.notify(&t("studio.multicamNoPeaks"), true);
                return;
            };
            if (other_rate - rate).abs() > 0.5 {
                self.notify(&t("studio.multicamNoPeaks"), true);
                return;
            }
            let Some(alignment) = concat_host::multicam::align(&reference, &envelope, rate, 120.0)
            else {
                self.notify(&t("studio.multicamNoMatch"), true);
                return;
            };
            if alignment.score < 0.35 {
                self.notify(&t("studio.multicamNoMatch"), true);
                return;
            }
            // The other clip's bucket i is heard at the reference's
            // i + lag: move it so those instants share a timeline place.
            let start = reference_start + alignment.shift_seconds;
            moves.push(ClipMove {
                item: *item_id,
                start: doc_view::tick(start.max(0.0)),
                lane: None,
            });
        }
        if moves.is_empty() {
            return;
        }
        self.apply(Command::MoveClips { moves });
        self.notify(&t("studio.multicamSynced"), false);
    }

    /// Switch angle: of the selected clips' lanes, show the next one and
    /// hide the rest, so one angle plays at a time.
    pub fn multicam_switch_angle(&mut self) {
        let angles = self.multicam_angles();
        let mut lanes: Vec<LaneId> = Vec::new();
        for (_, clip) in &angles {
            if !lanes.contains(&clip.lane) {
                lanes.push(clip.lane);
            }
        }
        if lanes.len() < 2 {
            self.notify(&t("studio.multicamSelect"), true);
            return;
        }
        let shown = lanes
            .iter()
            .position(|lane| doc_view::lane(self.doc(), *lane).is_some_and(|lane| lane.visible))
            .unwrap_or(0);
        let next = (shown + 1) % lanes.len();
        let commands = lanes
            .iter()
            .enumerate()
            .map(|(index, lane)| Command::SetTrackFlag {
                lane: *lane,
                flag: LaneFlag::Visible,
                value: index == next,
            })
            .collect();
        self.apply(Command::Batch { commands });
        self.notify(
            &tf("studio.multicamAngle", &[&(next + 1), &lanes.len()]),
            false,
        );
    }
}

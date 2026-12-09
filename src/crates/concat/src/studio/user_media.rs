// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Compound clips from the clip menu, clip presets saved from it, and
//! the library's User Media page: the user's own effect and transition
//! packages and their saved presets, in one place beside Media.

use super::*;
use crate::clip_presets::{self, ClipPreset, PresetClip, PresetKind};

/// The User Media page's categories, in the sidebar's order.
pub const USER_CATEGORIES: usize = 7;

impl Studio {
    /// The clips a menu verb acts on: the selection when the clip the
    /// menu was opened on is one of it, else that clip alone - as Copy
    /// and Delete take them.
    fn menu_group(&self, anchor: &str) -> Vec<String> {
        if self.selection.iter().any(|held| held == anchor) {
            self.selection.clone()
        } else {
            vec![anchor.to_owned()]
        }
    }

    fn group_locked(&self, ids: &[String]) -> bool {
        ids.iter()
            .filter_map(|id| self.clip(id))
            .any(|clip| self.lane_locked(clip.lane))
    }

    /// Make compound clip: the group gathered into a sequence of its
    /// own, one clip standing where they were. One undo step; the
    /// document command does the gathering.
    pub fn make_compound(&mut self, anchor: &str) {
        let ids = self.menu_group(anchor);
        if self.group_locked(&ids) {
            self.notify(&t("studio.compoundLocked"), true);
            return;
        }
        let items: Vec<ItemId> = ids.iter().filter_map(|id| doc_view::parse(id)).collect();
        if items.is_empty() {
            return;
        }
        self.flush_commit();
        self.apply(Command::MakeCompoundClip { items });
    }

    /// Open compound clip: its inside sequence in a tab of its own, to
    /// edit what is in there. View state, as switching timelines is.
    pub fn open_compound(&mut self, anchor: &str) {
        let Some(clip) = self.clip(anchor) else {
            return;
        };
        let Content::Nest(nest) = &clip.content else {
            return;
        };
        let sequence = nest.sequence;
        self.apply(Command::SelectTimeline { sequence });
        self.selection.clear();
        self.transition_selected = None;
    }

    /// Break apart compound clip: its clips back on this timeline.
    pub fn break_compound(&mut self, anchor: &str) {
        let Some(item) = doc_view::parse::<ItemId>(anchor) else {
            return;
        };
        if self.group_locked(&[anchor.to_owned()]) {
            self.notify(&t("studio.compoundLocked"), true);
            return;
        }
        self.flush_commit();
        self.apply(Command::BreakCompoundClip { item });
    }

    /// Save as preset, in one of its three kinds: the group as it sits,
    /// named for its first clip (or its size) and the kind, numbered
    /// when that name is taken. The preset is the user's, in their
    /// config folder, and shows on the User Media page at once.
    pub fn save_preset(&mut self, anchor: &str, kind: PresetKind) {
        let ids = self.menu_group(anchor);
        let lanes = doc_view::lanes(self.doc());
        let mut clips: Vec<PresetClip> = Vec::new();
        let mut sources: Vec<ItemId> = Vec::new();
        for id in &ids {
            let (Some(item_id), Some(clip)) =
                (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
            else {
                continue;
            };
            let Some(row) = lanes.iter().position(|lane| *lane == clip.lane) else {
                continue;
            };
            let media = doc_view::media_of(self.doc(), &clip).cloned();
            clips.push(PresetClip { row, clip, media });
            sources.push(item_id);
        }
        if clips.is_empty() {
            return;
        }
        let base = if clips.len() == 1 {
            clips[0].clip.name.clone()
        } else {
            tf("studio.presetGroupName", &[&clips.len().to_string()])
        };
        let suffix = match kind {
            PresetKind::Effects => t("studio.presetEffectsSuffix"),
            PresetKind::EffectsSound => t("studio.presetEffectsSoundSuffix"),
            PresetKind::Clip => t("studio.presetClipSuffix"),
        };
        let mut name = format!("{base} {suffix}");
        if self.clip_presets.iter().any(|held| held.name == name) {
            for number in 2.. {
                let candidate = format!("{name} {number}");
                if !self.clip_presets.iter().any(|held| held.name == candidate) {
                    name = candidate;
                    break;
                }
            }
        }
        let frame = doc_view::sequence(self.doc())
            .map(|sequence| sequence.frame.clone())
            .unwrap_or_else(model::Frame::hd);
        match clip_presets::save(&self.host.dirs, &name, kind, &frame, &clips, &sources) {
            Ok(saved) => {
                self.clip_presets = clip_presets::load_all(&self.host.dirs);
                self.notify(&tf("studio.presetSaved", &[&saved.name]), false);
            }
            Err(error) if error == "compound" => {
                self.notify(&t("studio.presetCompound"), true);
            }
            Err(error) => {
                log::warn!("clip presets: saving {name} failed: {error}");
                self.notify(&t("studio.presetSaveFailed"), true);
            }
        }
    }

    /// A card on the User Media page used: a package applied the way
    /// its own page applies it, a preset laid over the selection or
    /// inserted at the playhead.
    pub fn apply_user_media(&mut self, kind: &str, id: &str, label: &str) {
        match kind {
            "transition" => self.apply_transition(id),
            "audio" => self.apply_catalogue(id, false),
            "effect" | "filter" | "generator" => self.place_filter_layer(id, label),
            "effect-preset" | "effect-sound-preset" | "clip-preset" => {
                let Some(preset) = self.clip_presets.iter().find(|held| held.id == id).cloned()
                else {
                    self.clip_presets = clip_presets::load_all(&self.host.dirs);
                    self.notify(&t("studio.presetGone"), true);
                    return;
                };
                match preset.kind {
                    PresetKind::Clip => self.insert_preset(&preset),
                    _ => self.apply_preset(&preset),
                }
            }
            _ => {}
        }
    }

    /// An effects or effects-with-sound preset over the selected
    /// clips, as one undo step. A group preset pairs its clips with
    /// the selection in order, the last of it standing for any beyond;
    /// a preset of one clip lays over every selected clip.
    fn apply_preset(&mut self, preset: &ClipPreset) {
        let with_sound = preset.kind == PresetKind::EffectsSound;
        let targets: Vec<String> = self
            .selection
            .iter()
            .filter(|id| {
                self.clip(id).is_some_and(|clip| {
                    if self.lane_locked(clip.lane) {
                        return false;
                    }
                    let kind = self.kind(clip);
                    kind.is_visual()
                        || kind == Kind::Layer
                        || kind == Kind::Other
                        || (with_sound && matches!(kind, Kind::Audio | Kind::SoundLayer))
                })
            })
            .cloned()
            .collect();
        if targets.is_empty() {
            self.notify(&t("studio.selectClipTimelineFirst"), true);
            return;
        }
        let mut commands: Vec<Command> = Vec::new();
        for (at, id) in targets.iter().enumerate() {
            let (Some(item), Some(target)) =
                (doc_view::parse::<ItemId>(id), self.clip(id).cloned())
            else {
                continue;
            };
            let source = &preset.clips[at.min(preset.clips.len() - 1)].clip;
            commands.extend(preset_commands(source, &target, item, with_sound));
        }
        if commands.is_empty() {
            return;
        }
        self.flush_commit();
        let command = match commands.len() {
            1 => commands.remove(0),
            _ => Command::Batch { commands },
        };
        self.apply(command);
    }

    /// A clip preset inserted at the playhead, its group keeping its
    /// shape, as one undo step - the paste machinery, from a file.
    fn insert_preset(&mut self, preset: &ClipPreset) {
        for held in &preset.clips {
            if let Some(media) = &held.media
                && !media.path.is_empty()
                && !std::path::Path::new(&media.path).exists()
            {
                self.notify(&tf("studio.presetMediaGone", &[&media.path]), true);
                return;
            }
        }
        let held: Vec<Held> = preset
            .clips
            .iter()
            .map(|clip| Held {
                row: clip.row,
                clip: clip.clip.clone(),
                media: clip.media.clone(),
            })
            .collect();
        let lanes = doc_view::lanes(self.doc());
        if lanes.is_empty() {
            self.notify(&t("studio.selectClipTimelineFirst"), true);
            return;
        }
        let base = doc_view::tick(f64::from(self.playhead.max(0.0)));
        let plan = paste_plan(&held, base, 0, lanes.len(), &|row| {
            lanes.get(row).is_some_and(|lane| self.lane_locked(*lane))
        });
        self.flush_commit();
        let mut created = Vec::new();
        for (held, place) in held.iter().zip(plan) {
            let Some((row, start)) = place else {
                continue;
            };
            let Some(source) = self.held_here(held) else {
                continue;
            };
            if let Some(id) = self.place_copy(&source, lanes[row], start, Some("preset")) {
                created.push(id);
            }
        }
        if let Some(session) = self.session.as_mut() {
            session.end_gesture();
        }
        if created.is_empty() {
            self.notify(&t("studio.presetInsertFailed"), true);
        } else {
            self.selection = created;
        }
    }

    /// The User Media page's cards and category counts: the user's own
    /// packages - those loaded from their effects folder, never the
    /// built-in `concat.*` ones, and not the imported LUTs the
    /// Adjustments page owns - and their saved presets, narrowed to
    /// the category picked. Counts are All first, then the six
    /// categories in the sidebar's order.
    pub fn user_media_entries(&self) -> (Vec<i32>, Vec<CatalogueEntryData>) {
        let mut all: Vec<(usize, CatalogueEntryData)> = Vec::new();
        for package in Catalogue::builtin().packages() {
            let meta = &package.manifest.effect;
            if package.folder.is_none()
                || meta.id.starts_with("concat.")
                || meta.id == ADJUST_ID
                || is_lut(package)
            {
                continue;
            }
            let kind = match package.kind() {
                PackageKind::Transition => "transition",
                PackageKind::Audio => "audio",
                PackageKind::Effect => "effect",
                PackageKind::Filter => "filter",
                PackageKind::Generator => "generator",
            };
            let category = category_of(kind);
            all.push((
                category,
                CatalogueEntryData {
                    id: meta.id.as_str().into(),
                    name: meta.name.as_str().into(),
                    category: meta.category.as_str().into(),
                    group: category as i32,
                    description: meta.description.as_str().into(),
                    favourite: self.prefs.favourites.iter().any(|held| held == &meta.id),
                    art: package_art(package, &self.look_art, &self.card_paths),
                    kind: kind.into(),
                },
            ));
        }
        for preset in &self.clip_presets {
            let category = preset.kind.category();
            let kind = match preset.kind {
                PresetKind::Effects => "effect-preset",
                PresetKind::EffectsSound => "effect-sound-preset",
                PresetKind::Clip => "clip-preset",
            };
            all.push((
                category,
                CatalogueEntryData {
                    id: preset.id.as_str().into(),
                    name: preset.name.as_str().into(),
                    category: "".into(),
                    group: category as i32,
                    description: "".into(),
                    favourite: false,
                    art: slint::Image::default(),
                    kind: kind.into(),
                },
            ));
        }
        let mut counts = vec![0i32; USER_CATEGORIES];
        counts[0] = all.len() as i32;
        for (category, _) in &all {
            counts[*category] += 1;
        }
        let picked = self
            .user_media_category
            .clamp(0, USER_CATEGORIES as i32 - 1) as usize;
        let entries = all
            .into_iter()
            .filter(|(category, _)| picked == 0 || *category == picked)
            .map(|(_, entry)| entry)
            .collect();
        (counts, entries)
    }
}

/// The edits that lay a preset clip's picture - and with `with_sound`
/// its sound - over `target`: its chains whole, its placement, masks
/// and motion, and its keys moved onto the target's content time so
/// they sit the same distance into the window showing. The target's
/// footage, name, title and transition in are its own and stay.
fn preset_commands(source: &Item, target: &Item, item: ItemId, with_sound: bool) -> Vec<Command> {
    let shift = target.offset - source.offset;
    let picture = &source.picture;
    let mut edits = vec![Command::SetClipTransform {
        item,
        offset_x: Some(picture.offset_x.value),
        offset_y: Some(picture.offset_y.value),
        rotation: Some(picture.rotation.value),
        scale: Some(picture.scale.value),
        stretch_x: Some(picture.stretch_x.value),
        stretch_y: Some(picture.stretch_y.value),
    }];
    let mut patch = ItemPatch {
        blend: Some(picture.blend.clone()),
        crop: Some(picture.crop),
        effects: Some(
            doc_view::chain(&source.effects)
                .into_iter()
                .map(|effect| shifted(effect, shift))
                .collect(),
        ),
        flip_h: Some(picture.flip_h),
        flip_v: Some(picture.flip_v),
        masks: Some(
            doc_view::masks(&source.masks)
                .into_iter()
                .map(|mask| shifted_mask(mask, shift))
                .collect(),
        ),
        motion: Some(picture.motion.clone()),
        opacity: Some(picture.opacity.value),
        ..ItemPatch::default()
    };
    if with_sound {
        patch.fade_in = Some(source.sound.fade_in);
        patch.fade_out = Some(source.sound.fade_out);
        patch.filters = Some(
            doc_view::chain(&source.filters)
                .into_iter()
                .map(|effect| shifted(effect, shift))
                .collect(),
        );
        patch.muted = Some(source.sound.muted);
        patch.keep_pitch = Some(source.sound.keep_pitch);
        patch.volume = Some(source.sound.volume.value);
    }
    edits.push(Command::UpdateClip { item, patch });
    if picture.cutout.is_some() {
        edits.push(Command::SetClipCutout {
            item,
            cutout: picture.cutout.clone(),
        });
    }
    if picture.stabilize.is_some() {
        edits.push(Command::SetClipStabilize {
            item,
            stabilize: picture.stabilize.clone(),
        });
    }
    if with_sound && source.sound.voice.is_some() {
        edits.push(Command::SetClipVoice {
            item,
            voice: source.sound.voice.clone(),
        });
    }
    for property in doc_view::KEY_PROPERTIES {
        if !with_sound && property == KeyProperty::Volume {
            continue;
        }
        edits.push(Command::ClearClipKeys { item, property });
        for key in &doc_view::animated(source, property).keys {
            edits.push(Command::SetClipKey {
                item,
                property,
                at: key.at + shift,
                value: key.value,
                ease: key.ease.clone(),
            });
        }
    }
    edits
}

/// An effect as a preset lays it: keys moved by `shift`, and no tie to
/// a mask of the clip it was saved from - the masks travel whole in
/// the same patch, but under new ids the edit makes.
fn shifted(effect: &model::Effect, shift: TickDur) -> model::Effect {
    let mut effect = effect.clone();
    effect.mask = None;
    for param in effect.params.values_mut() {
        for key in &mut param.keys {
            key.at += shift;
        }
    }
    effect
}

fn shifted_mask(mask: &model::Mask, shift: TickDur) -> model::Mask {
    let mut mask = mask.clone();
    let each = |number: &mut model::Animated<f64>| {
        for key in &mut number.keys {
            key.at += shift;
        }
    };
    for number in [
        &mut mask.x,
        &mut mask.y,
        &mut mask.scale,
        &mut mask.rotation,
        &mut mask.feather,
        &mut mask.expand,
        &mut mask.opacity,
    ] {
        each(number);
    }
    if let model::MaskSource::Shape {
        width,
        height,
        roundness,
        ..
    } = &mut mask.source
    {
        for number in [width, height, roundness] {
            each(number);
        }
    }
    mask
}

/// Which User Media category an entry kind belongs to: 1 effects,
/// 2 transitions, 3-5 the preset kinds, 6 voice and other audio
/// effects of the user's own.
fn category_of(kind: &str) -> usize {
    match kind {
        "transition" => 2,
        "effect-preset" => 3,
        "effect-sound-preset" => 4,
        "clip-preset" => 5,
        "audio" => 6,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::category_of;

    #[test]
    fn user_media_categories_cover_every_kind() {
        assert_eq!(category_of("effect"), 1);
        assert_eq!(category_of("filter"), 1);
        assert_eq!(category_of("audio"), 6);
        assert_eq!(category_of("generator"), 1);
        assert_eq!(category_of("transition"), 2);
        assert_eq!(category_of("effect-preset"), 3);
        assert_eq!(category_of("effect-sound-preset"), 4);
        assert_eq!(category_of("clip-preset"), 5);
    }
}

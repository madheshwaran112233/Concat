// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Compound clips from the clip menu, clip presets saved from it, and
//! the library's User Media page: the user's own effect and transition
//! packages and their saved presets, in one place beside Media.

use super::*;
use crate::clip_presets::{self, ClipPreset, PresetClip, PresetKind};

/// The User Media page's categories, in the sidebar's order: All,
/// Effects, Transitions, Clip Presets.
pub const USER_CATEGORIES: usize = 4;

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

    /// Open compound clip: its inside as a sub-timeline of this one,
    /// under a breadcrumb back to here - not a tab of its own. The
    /// inside is the sequence the clip nests, shared with the parent,
    /// so edits in there are what the parent shows. View state, as
    /// switching timelines is. The playhead follows into the clip
    /// when it was over it, so the frame being looked at stays the
    /// frame being looked at.
    pub fn open_compound(&mut self, anchor: &str) {
        let Some(clip) = self.clip(anchor).cloned() else {
            return;
        };
        let Content::Nest(nest) = &clip.content else {
            return;
        };
        let sequence = nest.sequence;
        let playhead = doc_view::tick(f64::from(self.playhead));
        let inside = if clip.start <= playhead && playhead < doc_view::end(&clip) {
            let content = doc_view::content_at(&clip, playhead);
            doc_view::time_map(&clip)
                .and_then(|map| doc_view::source_at(map, content))
                .unwrap_or(content)
        } else {
            doc_view::tick(0.0)
        };
        self.apply(Command::SelectTimeline { sequence });
        self.playhead = doc_view::secs(inside) as f32;
        self.lanes.scroll_left = 0.0;
        self.selection.clear();
        self.transition_selected = None;
    }

    /// A breadcrumb segment over a compound clip's inside, pressed:
    /// back to that ancestor timeline, with the compound clip that
    /// led down from it selected and the playhead over it, so the
    /// parent is found as it was left.
    pub fn compound_back_to(&mut self, index: i32) {
        let path = doc_view::compound_path(self.doc());
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let (Some((sequence, _)), Some((below, _))) = (path.get(index), path.get(index + 1)) else {
            return;
        };
        let (sequence, below) = (*sequence, *below);
        let holder = doc_view::nest_parent(self.doc(), below)
            .filter(|(_, parent)| *parent == sequence)
            .map(|(item, _)| item);
        let playhead = holder
            .and_then(|item| doc_view::item(self.doc(), item))
            .map(|clip| {
                let into = (f64::from(self.playhead) - doc_view::secs(clip.offset))
                    .clamp(0.0, doc_view::len_s(clip));
                (doc_view::start_s(clip) + into) as f32
            });
        self.apply(Command::SelectTimeline { sequence });
        if let Some(playhead) = playhead {
            self.playhead = playhead;
        }
        self.selection = holder
            .map(|item| vec![item.to_string()])
            .unwrap_or_default();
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
            PresetKind::Transition => t("studio.presetTransitionSuffix"),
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

    /// Save the transition in view as a preset: the one the inspector
    /// shows, or `anchor`'s when the clip menu asked. It lands under
    /// User Media > Transitions with its package, knobs, duration and
    /// strength, and applying it places it again as a transition clip.
    pub fn save_transition_preset(&mut self, anchor: Option<&str>) {
        let (clip_id, clip, effect, duration, opacity) = match anchor {
            Some(id) => {
                let Some(clip) = self.clip(id).cloned() else {
                    return;
                };
                if let Content::Transition(effect) = &clip.content {
                    (
                        id.to_owned(),
                        clip.clone(),
                        effect.clone(),
                        doc_view::len_s(&clip),
                        clip.picture.opacity.value,
                    )
                } else if let Some(cut) = &clip.cut_in {
                    (
                        id.to_owned(),
                        clip.clone(),
                        cut.effect.clone(),
                        doc_view::len_secs(cut.len),
                        1.0,
                    )
                } else {
                    self.notify(&t("studio.noTransitionToSave"), true);
                    return;
                }
            }
            None => {
                let Some(target) = self.inspector_transition() else {
                    self.notify(&t("studio.noTransitionToSave"), true);
                    return;
                };
                let Some(clip) = self.clip(&target.clip_id).cloned() else {
                    return;
                };
                (
                    target.clip_id,
                    clip,
                    target.effect,
                    target.duration,
                    target.opacity,
                )
            }
        };
        let Some(item_id) = doc_view::parse::<ItemId>(&clip_id) else {
            return;
        };
        let base = Catalogue::builtin()
            .get(&effect.package)
            .map(|package| package.manifest.effect.name.clone())
            .unwrap_or_else(|| effect.package.clone());
        let mut name = format!("{base} {}", t("studio.presetTransitionSuffix"));
        if self.clip_presets.iter().any(|held| held.name == name) {
            for number in 2.. {
                let candidate = format!("{name} {number}");
                if !self.clip_presets.iter().any(|held| held.name == candidate) {
                    name = candidate;
                    break;
                }
            }
        }
        // Kept as a transition clip of its own, whatever it was saved
        // from, carrying nothing but the transition itself.
        let mut held = clip;
        held.name = base;
        held.content = Content::Transition(effect);
        held.cut_in = None;
        held.effects.clear();
        held.filters.clear();
        held.masks.clear();
        held.len = doc_view::len(duration.max(0.05));
        held.picture.opacity.value = opacity.clamp(0.0, 1.0);
        let frame = doc_view::sequence(self.doc())
            .map(|sequence| sequence.frame.clone())
            .unwrap_or_else(model::Frame::hd);
        let clips = [PresetClip {
            row: 0,
            clip: held,
            media: None,
        }];
        match clip_presets::save(
            &self.host.dirs,
            &name,
            PresetKind::Transition,
            &frame,
            &clips,
            &[item_id],
        ) {
            Ok(saved) => {
                self.clip_presets = clip_presets::load_all(&self.host.dirs);
                self.notify(&tf("studio.presetSaved", &[&saved.name]), false);
            }
            Err(error) => {
                log::warn!("transition presets: saving {name} failed: {error}");
                self.notify(&t("studio.presetSaveFailed"), true);
            }
        }
    }

    /// A saved transition preset placed again: on the cut the
    /// selection names or at the playhead, as a library transition is,
    /// then given back its knobs, strength and duration.
    fn apply_transition_preset(&mut self, preset: &ClipPreset) {
        let Some(held) = preset.clips.first() else {
            return;
        };
        let (effect, duration, opacity) = match &held.clip.content {
            Content::Transition(effect) => (
                effect.clone(),
                doc_view::len_s(&held.clip),
                held.clip.picture.opacity.value,
            ),
            _ => match &held.clip.cut_in {
                Some(cut) => (cut.effect.clone(), doc_view::len_secs(cut.len), 1.0),
                None => {
                    self.notify(&t("studio.presetGone"), true);
                    return;
                }
            },
        };
        if Catalogue::builtin().get(&effect.package).is_none() {
            self.notify(
                &tf("studio.transitionPresetUnknown", &[&effect.package]),
                true,
            );
            return;
        }
        self.apply_transition(&effect.package);
        let Some(created) = self.sole_selection() else {
            return;
        };
        self.finish_transition_preset(created, effect, opacity, duration);
    }

    /// A transition preset dropped on the lanes, or clicked through
    /// the payload road: placed at `at`, then given its knobs back.
    pub(super) fn place_transition_preset(
        &mut self,
        preset_id: &str,
        lane: Option<LaneId>,
        at: f64,
    ) {
        let Some(preset) = self
            .clip_presets
            .iter()
            .find(|held| held.id == preset_id)
            .cloned()
        else {
            self.notify(&t("studio.presetGone"), true);
            return;
        };
        let Some(held) = preset.clips.first() else {
            return;
        };
        let (effect, duration, opacity) = match &held.clip.content {
            Content::Transition(effect) => (
                effect.clone(),
                doc_view::len_s(&held.clip),
                held.clip.picture.opacity.value,
            ),
            _ => match &held.clip.cut_in {
                Some(cut) => (cut.effect.clone(), doc_view::len_secs(cut.len), 1.0),
                None => return,
            },
        };
        if Catalogue::builtin().get(&effect.package).is_none() {
            self.notify(
                &tf("studio.transitionPresetUnknown", &[&effect.package]),
                true,
            );
            return;
        }
        let label = Catalogue::builtin()
            .get(&effect.package)
            .map(|package| package.manifest.effect.name.clone())
            .unwrap_or_default();
        if let Some(created) = self.place_transition(&effect.package, &label, lane, at, duration) {
            self.finish_transition_preset(created, effect, opacity, duration);
        }
    }

    fn finish_transition_preset(
        &mut self,
        created: String,
        effect: Effect,
        opacity: f64,
        duration: f64,
    ) {
        let Some(item) = doc_view::parse::<ItemId>(&created) else {
            return;
        };
        if !matches!(
            self.clip(&created).map(|clip| &clip.content),
            Some(Content::Transition(_))
        ) {
            return;
        }
        self.apply(Command::UpdateClip {
            item,
            patch: ItemPatch {
                transition: Some(effect),
                opacity: Some(opacity.clamp(0.0, 1.0)),
                ..ItemPatch::default()
            },
        });
        self.selection = vec![created];
        self.set_transition_duration(duration);
    }

    /// A card on the User Media page used: a package applied the way
    /// its own page applies it, a preset laid over the selection or
    /// inserted at the playhead.
    pub fn apply_user_media(&mut self, kind: &str, id: &str, label: &str) {
        match kind {
            "transition" => self.apply_transition(id),
            "audio" => self.apply_catalogue(id, false),
            "effect" | "filter" | "generator" => self.place_filter_layer(id, label),
            "effect-preset" | "effect-sound-preset" | "clip-preset" | "transition-preset" => {
                let Some(preset) = self.clip_presets.iter().find(|held| held.id == id).cloned()
                else {
                    self.clip_presets = clip_presets::load_all(&self.host.dirs);
                    self.notify(&t("studio.presetGone"), true);
                    return;
                };
                match preset.kind {
                    PresetKind::Clip => self.insert_preset(&preset),
                    PresetKind::Transition => self.apply_transition_preset(&preset),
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
                        || kind == Kind::Transition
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
                PresetKind::Transition => "transition-preset",
            };
            all.push((
                category,
                CatalogueEntryData {
                    id: preset.id.as_str().into(),
                    name: preset.name.as_str().into(),
                    category: "".into(),
                    group: category as i32,
                    description: match preset.kind {
                        PresetKind::Transition => t("mediaPane.transitionPreset"),
                        PresetKind::Clip => t("mediaPane.clipPreset"),
                        _ => t("mediaPane.effectPreset"),
                    }
                    .into(),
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
        let query = self.user_media_query.trim().to_lowercase();
        let entries = all
            .into_iter()
            .filter(|(category, entry)| {
                (picked == 0 || *category == picked)
                    && (query.is_empty()
                        || entry.name.to_lowercase().contains(&query)
                        || entry.id.to_lowercase().contains(&query)
                        || entry.category.to_lowercase().contains(&query)
                        || entry.description.to_lowercase().contains(&query))
            })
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

impl Studio {
    /// The User Media page's Add / Import: package and preset files -
    /// a `.zip` holding packages or presets, a preset `.json`, or an
    /// `effect.toml` naming its package folder.
    pub fn import_user_media_files() {
        crate::host::pick_files_then(
            t("studio.importUserMedia"),
            Some((
                t("studio.userMediaFiles"),
                &["zip", "json", "toml", "gif", "webp", "png", "svg", "apng"],
            )),
            |studio, _, _, paths| studio.import_user_media_paths(paths),
        );
    }

    /// The same, for a folder: one package folder, or a folder
    /// holding package folders and preset files.
    pub fn import_user_media_folder() {
        let title = t("studio.importUserMediaFolder");
        crate::host::after_dialog(
            move || crate::platform::pick_folder(&title, ""),
            |studio, _, _, path| studio.import_user_media_paths(vec![path]),
        );
    }

    /// Imports `paths` into the user's library - packages copied into
    /// the effects folder, presets into the clip-presets folder - then
    /// reloads the catalogue and the preset list so the new cards show
    /// at once, in their categories.
    pub fn import_user_media_paths(&mut self, paths: Vec<std::path::PathBuf>) {
        // The original generated stickers live in the library too.
        let stickers_dir = self.host.dirs.stickers();
        if std::fs::create_dir_all(&stickers_dir).is_ok() {
            for sticker in concat_host::creator_tools::generated_stickers() {
                let file = stickers_dir.join(format!("concat-{}.svg", sticker.id));
                if !file.exists() {
                    let _ = std::fs::write(file, sticker.svg);
                }
            }
        }
        let report = import_paths(
            &self.host.dirs.effects(),
            &clip_presets::dir(&self.host.dirs),
            &stickers_dir,
            &paths,
        );
        for error in &report.errors {
            log::warn!("user media: {error}");
        }
        self.clip_presets = clip_presets::load_all(&self.host.dirs);
        if report.packages > 0 {
            // The catalogue rebuilt from the effects folder, a refused
            // package saying why there; the count below is the rest.
            self.reload_packages(false);
        }
        let imported = report.packages + report.presets + report.stickers;
        if imported > 0 {
            self.notify(&tf("studio.userMediaImported", &[&imported]), false);
        } else if let Some(first) = report.errors.first() {
            self.notify(&tf("studio.userMediaImportFailed", &[first]), true);
        }
    }
}

/// Whether a dropped path is the User Media page's to import rather
/// than the bin's: a `.zip`, a preset `.json` (told by its marker, so
/// a project file is not taken), or a package folder.
pub fn is_user_media_path(path: &std::path::Path) -> bool {
    if path.is_dir() {
        return path.join("effect.toml").is_file();
    }
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("zip" | "gif" | "webp" | "png" | "svg" | "apng") => true,
        Some("json") => {
            std::fs::read_to_string(path).is_ok_and(|text| text.contains("\"concat-clip-preset\""))
        }
        _ => false,
    }
}

/// What an import brought in, and what it refused and why.
#[derive(Default, Debug)]
struct ImportReport {
    packages: usize,
    presets: usize,
    stickers: usize,
    errors: Vec<String>,
}

/// Imports every path into the two library folders. A package folder
/// is validated the way the catalogue loads it before it is copied,
/// under its own id; importing one that is already there replaces it,
/// which is how an updated package arrives. A preset file is checked
/// for the preset marker and a kind this build reads, the older
/// effects kinds included. A `.zip` is unpacked to a staging folder
/// and every package folder and preset in it imported the same way.
fn import_paths(
    effects_dir: &std::path::Path,
    presets_dir: &std::path::Path,
    stickers_dir: &std::path::Path,
    paths: &[std::path::PathBuf],
) -> ImportReport {
    let mut report = ImportReport::default();
    for path in paths {
        import_one(effects_dir, presets_dir, stickers_dir, path, 0, &mut report);
    }
    report
}

fn import_one(
    effects_dir: &std::path::Path,
    presets_dir: &std::path::Path,
    stickers_dir: &std::path::Path,
    path: &std::path::Path,
    depth: usize,
    report: &mut ImportReport,
) {
    let refuse = |report: &mut ImportReport, why: String| {
        report.errors.push(format!("{}: {why}", path.display()));
    };
    if path.is_dir() {
        if path.join("effect.toml").is_file() {
            match import_package(effects_dir, path) {
                Ok(()) => report.packages += 1,
                Err(why) => refuse(report, why),
            }
            return;
        }
        if depth >= 2 {
            refuse(report, "no package or preset in this folder".to_owned());
            return;
        }
        // A folder of packages and presets: each child on its own.
        let mut found = false;
        if let Ok(entries) = std::fs::read_dir(path) {
            let mut children: Vec<std::path::PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .collect();
            children.sort();
            for child in children {
                if child.is_dir() && child.join("effect.toml").is_file()
                    || child.extension().is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("json")
                            || ext.eq_ignore_ascii_case("zip")
                            || concat_host::creator_tools::is_sticker_file(&child)
                    })
                {
                    found = true;
                    import_one(
                        effects_dir,
                        presets_dir,
                        stickers_dir,
                        &child,
                        depth + 1,
                        report,
                    );
                }
            }
        }
        if !found {
            refuse(report, "no package or preset in this folder".to_owned());
        }
        return;
    }
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("zip") => match import_zip(effects_dir, presets_dir, stickers_dir, path, report) {
            Ok(()) => {}
            Err(why) => refuse(report, why),
        },
        Some("json") => match import_preset(presets_dir, path) {
            Ok(()) => report.presets += 1,
            Err(why) => refuse(report, why),
        },
        Some("toml") if path.file_name().is_some_and(|name| name == "effect.toml") => {
            match path.parent() {
                Some(folder) => import_one(
                    effects_dir,
                    presets_dir,
                    stickers_dir,
                    folder,
                    depth,
                    report,
                ),
                None => refuse(report, "no package folder".to_owned()),
            }
        }
        Some("gif" | "webp" | "png" | "svg" | "apng") => match import_sticker(stickers_dir, path) {
            Ok(()) => report.stickers += 1,
            Err(why) => refuse(report, why),
        },
        _ => refuse(
            report,
            "not a package folder, a .zip, a preset .json, or a sticker/GIF file".to_owned(),
        ),
    }
}

/// A sticker/GIF file copied into the sticker library, numbered when
/// its name is taken.
fn import_sticker(stickers_dir: &std::path::Path, path: &std::path::Path) -> Result<(), String> {
    if !concat_host::creator_tools::is_sticker_file(path) {
        return Err("not a sticker/GIF file".to_owned());
    }
    std::fs::create_dir_all(stickers_dir).map_err(|error| error.to_string())?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "no file name".to_owned())?;
    let mut dest = stickers_dir.join(&name);
    if std::fs::canonicalize(path).ok() == std::fs::canonicalize(&dest).ok() && dest.exists() {
        return Ok(());
    }
    for number in 2.. {
        if !dest.exists() {
            break;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        dest = stickers_dir.join(format!("{stem}-{number}.{ext}"));
    }
    std::fs::copy(path, &dest).map_err(|error| error.to_string())?;
    Ok(())
}

/// One package folder copied into the effects folder under its id.
fn import_package(effects_dir: &std::path::Path, folder: &std::path::Path) -> Result<(), String> {
    let package =
        concat_effects::Package::from_folder(folder).map_err(|error| error.to_string())?;
    let dest = effects_dir.join(package.id());
    if std::fs::canonicalize(folder).ok() == std::fs::canonicalize(&dest).ok() && dest.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(effects_dir).map_err(|error| error.to_string())?;
    // Copied beside its place first, so a copy that fails halfway
    // leaves the package that was there still working.
    let staging = effects_dir.join(format!(".import-{}-{}", std::process::id(), package.id()));
    let _ = std::fs::remove_dir_all(&staging);
    let copied = copy_tree(folder, &staging, &mut 0);
    if let Err(why) = copied {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(why);
    }
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&staging, &dest).map_err(|error| error.to_string())
}

/// A preset file copied into the clip-presets folder, numbered when
/// its name is taken, after checking it is one this build reads.
fn import_preset(presets_dir: &std::path::Path, path: &std::path::Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "not a preset file".to_owned())?;
    let kind = value.get("kind").and_then(|kind| kind.as_str());
    if value.get("concat-clip-preset").and_then(|v| v.as_u64()) != Some(1)
        || !matches!(
            kind,
            Some("effects" | "effects-sound" | "clip" | "transition")
        )
        || value.get("name").and_then(|name| name.as_str()).is_none()
    {
        return Err("not a preset file".to_owned());
    }
    std::fs::create_dir_all(presets_dir).map_err(|error| error.to_string())?;
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "preset".to_owned());
    let mut dest = presets_dir.join(format!("{stem}.json"));
    for number in 2.. {
        if !dest.exists() {
            break;
        }
        dest = presets_dir.join(format!("{stem}-{number}.json"));
    }
    std::fs::copy(path, &dest).map_err(|error| error.to_string())?;
    Ok(())
}

/// A folder copied whole, symlinks left behind, with a ceiling on
/// files and sizes so a stray folder cannot fill the library.
fn copy_tree(
    from: &std::path::Path,
    to: &std::path::Path,
    files: &mut usize,
) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|error| error.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_symlink() {
            continue;
        }
        let dest = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &dest, files)?;
        } else if kind.is_file() {
            *files += 1;
            if *files > 512 {
                return Err("the package holds too many files".to_owned());
            }
            if entry.metadata().map(|meta| meta.len()).unwrap_or(0) > 64 * 1024 * 1024 {
                return Err("a file in the package is too large".to_owned());
            }
            std::fs::copy(entry.path(), &dest).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// A `.zip` unpacked to staging, then imported as a folder of
/// packages and presets is. Entry names are held inside the staging
/// folder: an absolute name or one with `..` in it refuses the zip.
fn import_zip(
    effects_dir: &std::path::Path,
    presets_dir: &std::path::Path,
    stickers_dir: &std::path::Path,
    path: &std::path::Path,
    report: &mut ImportReport,
) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let staging = std::env::temp_dir().join(format!(
        "concat-user-media-{}-{}",
        std::process::id(),
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    let _ = std::fs::remove_dir_all(&staging);
    let unpacked = unzip(&bytes, &staging);
    if let Err(why) = unpacked {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(why);
    }
    // Every package folder in it, however deep a wrapper folder put
    // it, and every preset file beside them.
    let mut packages = Vec::new();
    let mut presets = Vec::new();
    let mut stickers = Vec::new();
    collect_importable(&staging, 0, &mut packages, &mut presets, &mut stickers);
    if packages.is_empty() && presets.is_empty() && stickers.is_empty() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("no package or preset in this .zip".to_owned());
    }
    for folder in &packages {
        match import_package(effects_dir, folder) {
            Ok(()) => report.packages += 1,
            Err(why) => report.errors.push(format!("{}: {why}", folder.display())),
        }
    }
    for preset in &presets {
        match import_preset(presets_dir, preset) {
            Ok(()) => report.presets += 1,
            Err(why) => report.errors.push(format!("{}: {why}", preset.display())),
        }
    }
    for sticker in &stickers {
        match import_sticker(stickers_dir, sticker) {
            Ok(()) => report.stickers += 1,
            Err(why) => report.errors.push(format!("{}: {why}", sticker.display())),
        }
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(())
}

fn collect_importable(
    dir: &std::path::Path,
    depth: usize,
    packages: &mut Vec<std::path::PathBuf>,
    presets: &mut Vec<std::path::PathBuf>,
    stickers: &mut Vec<std::path::PathBuf>,
) {
    if dir.join("effect.toml").is_file() {
        packages.push(dir.to_path_buf());
        return;
    }
    if depth >= 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<std::path::PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    children.sort();
    for child in children {
        if child.is_dir() {
            collect_importable(&child, depth + 1, packages, presets, stickers);
        } else if child
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            presets.push(child);
        } else if concat_host::creator_tools::is_sticker_file(&child) {
            stickers.push(child);
        }
    }
}

/// The stored and deflated entries of a zip, written under `dest`.
/// Only what a package or preset zip needs: no zip64, no encryption,
/// no other compression, each of those refused by name.
fn unzip(bytes: &[u8], dest: &std::path::Path) -> Result<(), String> {
    let bad = |why: &str| why.to_owned();
    if bytes.len() < 22 {
        return Err(bad("not a .zip file"));
    }
    // The end-of-central-directory record, found from the back.
    let mut eocd = None;
    for at in (0..=bytes.len() - 22).rev() {
        if bytes[at..at + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd = Some(at);
            break;
        }
    }
    let eocd = eocd.ok_or_else(|| bad("not a .zip file"))?;
    let u16_at = |at: usize| -> Result<u16, String> {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or_else(|| bad("the .zip is cut short"))
    };
    let u32_at = |at: usize| -> Result<u32, String> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| bad("the .zip is cut short"))
    };
    let count = usize::from(u16_at(eocd + 10)?);
    if count > 1024 {
        return Err(bad("the .zip holds too many files"));
    }
    let mut at = u32_at(eocd + 16)? as usize;
    let mut total: u64 = 0;
    for _ in 0..count {
        if bytes.get(at..at + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err(bad("the .zip is cut short"));
        }
        let method = u16_at(at + 10)?;
        let packed = u32_at(at + 20)? as usize;
        let plain = u32_at(at + 24)? as usize;
        let name_len = usize::from(u16_at(at + 28)?);
        let extra_len = usize::from(u16_at(at + 30)?);
        let comment_len = usize::from(u16_at(at + 32)?);
        let local = u32_at(at + 42)? as usize;
        let name = bytes
            .get(at + 46..at + 46 + name_len)
            .ok_or_else(|| bad("the .zip is cut short"))?;
        let name = String::from_utf8_lossy(name).replace('\\', "/");
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue;
        }
        // Held inside the staging folder, whatever the zip claims.
        let mut target = dest.to_path_buf();
        for part in name.split('/') {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." || part.contains(':') {
                return Err(bad("the .zip names a file outside its folder"));
            }
            target.push(part);
        }
        if target == dest {
            continue;
        }
        if plain > 64 * 1024 * 1024 {
            return Err(bad("a file in the .zip is too large"));
        }
        total += plain as u64;
        if total > 256 * 1024 * 1024 {
            return Err(bad("the .zip unpacks too large"));
        }
        // The local header repeats the name and may carry its own extra.
        if bytes.get(local..local + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
            return Err(bad("the .zip is cut short"));
        }
        let local_name = usize::from(u16_at(local + 26)?);
        let local_extra = usize::from(u16_at(local + 28)?);
        let start = local + 30 + local_name + local_extra;
        let data = bytes
            .get(start..start + packed)
            .ok_or_else(|| bad("the .zip is cut short"))?;
        let contents = match method {
            0 => data.to_vec(),
            8 => {
                use std::io::Read as _;
                let mut out = Vec::with_capacity(plain);
                flate2::read::DeflateDecoder::new(data)
                    .take(plain as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| bad("the .zip will not unpack"))?;
                out
            }
            _ => return Err(bad("the .zip uses a compression this build cannot read")),
        };
        if contents.len() != plain {
            return Err(bad("the .zip will not unpack"));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&target, contents).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Which User Media category an entry kind belongs to: 1 effects
/// (the user's audio and voice packages among them), 2 transitions
/// and transition presets, 3 every other preset - the older effects
/// and effects-with-sound kinds included, so their files still show.
fn category_of(kind: &str) -> usize {
    match kind {
        "transition" | "transition-preset" => 2,
        "effect-preset" | "effect-sound-preset" | "clip-preset" => 3,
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
        assert_eq!(category_of("audio"), 1);
        assert_eq!(category_of("generator"), 1);
        assert_eq!(category_of("transition"), 2);
        assert_eq!(category_of("transition-preset"), 2);
        assert_eq!(category_of("effect-preset"), 3);
        assert_eq!(category_of("effect-sound-preset"), 3);
        assert_eq!(category_of("clip-preset"), 3);
    }
    /// A minimal zip holding `entries` (name, contents, deflate?).
    fn zip_of(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, contents, deflate) in entries {
            let (method, packed): (u16, Vec<u8>) = if *deflate {
                let mut encoder =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
                encoder.write_all(contents).unwrap();
                (8, encoder.finish().unwrap())
            } else {
                (0, contents.to_vec())
            };
            let local = out.len() as u32;
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(contents.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);

            central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            central.extend_from_slice(&[0; 6]);
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            central.extend_from_slice(&(contents.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&local.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_at = out.len() as u32;
        let central_len = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&central_len.to_le_bytes());
        out.extend_from_slice(&central_at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    const PACKAGE: &str = "format = 2\n[effect]\nid = \"mine.glow-wipe\"\nname = \"Glow Wipe\"\nkind = \"transition\"\ncategory = \"Wipe\"\n[[param]]\nkey = \"softness\"\nlabel = \"Softness\"\nmin = 0\nmax = 100\ndefault = 20\n[transition]\nfallback = \"cross-fade\"\nentry = \"effect.wgsl\"\n";
    const SHADER: &str = "struct Params { softness: f32 }\nfn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> { return mix(from_at(uv), to_at(uv), progress); }";

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "concat-user-media-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// A package folder, a preset file and a zip holding both import
    /// into the library folders; a zip naming a file outside itself
    /// is refused whole.
    #[test]
    fn importing_packages_presets_and_zips() {
        let root = scratch("import");
        let effects = root.join("effects");
        let presets = root.join("clip-presets");

        let folder = root.join("glow-wipe");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("effect.toml"), PACKAGE).unwrap();
        std::fs::write(folder.join("effect.wgsl"), SHADER).unwrap();
        let report = super::import_paths(&effects, &presets, &effects.join("stickers"), &[folder]);
        assert_eq!(report.packages, 1, "{:?}", report.errors);
        assert!(effects.join("mine.glow-wipe/effect.toml").is_file());

        let preset = root.join("mine.json");
        std::fs::write(
            &preset,
            r#"{"concat-clip-preset": 1, "name": "Mine", "kind": "transition", "rows": [0], "items": [], "project": ""}"#,
        )
        .unwrap();
        let report = super::import_paths(&effects, &presets, &effects.join("stickers"), &[preset]);
        assert_eq!(report.presets, 1, "{:?}", report.errors);
        assert!(presets.join("mine.json").is_file());

        let zip = root.join("bundle.zip");
        std::fs::write(
            &zip,
            zip_of(&[
                ("wrap/mine.glow-wipe/effect.toml", PACKAGE.as_bytes(), true),
                ("wrap/mine.glow-wipe/effect.wgsl", SHADER.as_bytes(), false),
                (
                    "other.json",
                    br#"{"concat-clip-preset": 1, "name": "Other", "kind": "effects", "rows": [], "items": [], "project": ""}"#,
                    true,
                ),
            ]),
        )
        .unwrap();
        let report = super::import_paths(&effects, &presets, &effects.join("stickers"), &[zip]);
        assert_eq!(report.packages, 1, "{:?}", report.errors);
        assert_eq!(report.presets, 1, "{:?}", report.errors);
        assert!(presets.join("other.json").is_file());

        let evil = root.join("evil.zip");
        std::fs::write(&evil, zip_of(&[("../escape.toml", b"x", false)])).unwrap();
        let report = super::import_paths(&effects, &presets, &effects.join("stickers"), &[evil]);
        assert_eq!(report.packages + report.presets, 0);
        assert!(!report.errors.is_empty());
        assert!(!root.join("escape.toml").exists());
    }
}

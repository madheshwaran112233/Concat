// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Clip presets: a clip, or a group of clips, saved under a name to use
//! again in any project, offered on the library's User Media page.
//!
//! Three kinds are saved, as the clip menu offers them:
//!
//! - **effects**: the picture effects and picture settings of the
//!   clips, to lay over other clips without touching their footage;
//! - **effects with sound**: those, and the sound filters, volume,
//!   fades and voice settings with them;
//! - **clip**: the clips whole - content, trim, relative timing and
//!   lanes, effects and sound - to insert again at the playhead.
//!
//! A preset is one JSON file in `clip-presets/` beside the app's
//! settings, `<name>.json`:
//!
//! ```json
//! {"concat-clip-preset": 1, "name": "Warm look", "kind": "effects",
//!  "rows": [0], "items": ["c4"], "project": "<a project file>"}
//! ```
//!
//! The clips themselves are kept as a small project file of their own -
//! one sequence holding just them and the files they play - written and
//! read by `concat_doc::file`, so a preset holds a clip exactly as a
//! project does and no second spelling of a clip exists to drift. The
//! media is named by path, never copied: inserting a clip preset whose
//! file has gone says so rather than laying down a broken clip. A
//! compound clip cannot be saved whole yet - its inside is a sequence
//! of the project it was made in - and saving one says so; its effects
//! save like any other clip's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use concat_doc::model::{
    Content, Frame, Item, ItemId, Lane, LaneId, Media, MediaId, Model, OrderKey, Sequence,
    SequenceId,
};
use concat_doc::{Document, Origin, Tick};
use concat_host::AppDirs;

/// Which save a preset is. Effects and effects-with-sound are no
/// longer offered as new saves, but files of those kinds still load
/// and apply; they sit under Clip Presets on the User Media page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PresetKind {
    /// Picture effects and settings only.
    Effects,
    /// Picture and sound together.
    EffectsSound,
    /// The clips whole.
    Clip,
    /// One transition: its package, knobs, duration and strength,
    /// kept as a transition clip of its own in the preset's project.
    Transition,
}

impl PresetKind {
    /// As the preset file spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            PresetKind::Effects => "effects",
            PresetKind::EffectsSound => "effects-sound",
            PresetKind::Clip => "clip",
            PresetKind::Transition => "transition",
        }
    }

    fn parse(text: &str) -> Option<PresetKind> {
        match text {
            "effects" => Some(PresetKind::Effects),
            "effects-sound" => Some(PresetKind::EffectsSound),
            "clip" => Some(PresetKind::Clip),
            "transition" => Some(PresetKind::Transition),
            _ => None,
        }
    }

    /// Its place among the User Media page's categories: All, Effects,
    /// Transitions, Clip Presets. A transition preset sits with the
    /// transitions; every other preset, the older effects kinds
    /// included, with the clip presets.
    pub fn category(self) -> usize {
        match self {
            PresetKind::Transition => 2,
            PresetKind::Effects | PresetKind::EffectsSound | PresetKind::Clip => 3,
        }
    }
}

/// One clip of a preset: the clip as it was saved, the row of its lane
/// counted from the bottom, and the file it plays.
#[derive(Clone, Debug)]
pub struct PresetClip {
    pub row: usize,
    pub clip: Item,
    pub media: Option<Media>,
}

/// A saved preset, read back.
#[derive(Clone, Debug)]
pub struct ClipPreset {
    /// The file's stem: what applying it names.
    pub id: String,
    pub name: String,
    pub kind: PresetKind,
    pub clips: Vec<PresetClip>,
}

/// Where the user's clip presets live.
pub fn dir(dirs: &AppDirs) -> PathBuf {
    dirs.config.join("clip-presets")
}

/// Every preset in the user's folder, by name. A file that does not
/// read is skipped, as a text preset that does not parse is: one broken
/// preset does not empty the page.
pub fn load_all(dirs: &AppDirs) -> Vec<ClipPreset> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir(dirs))
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| {
                    path.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                })
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    let mut presets: Vec<ClipPreset> = paths.iter().filter_map(|path| load(path)).collect();
    presets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    presets
}

fn load(path: &PathBuf) -> Option<ClipPreset> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    if value.get("concat-clip-preset")?.as_u64()? != 1 {
        return None;
    }
    let name = value.get("name")?.as_str()?.to_owned();
    let kind = PresetKind::parse(value.get("kind")?.as_str()?)?;
    let rows: Vec<usize> = value
        .get("rows")?
        .as_array()?
        .iter()
        .map(|row| row.as_u64().map(|row| row as usize))
        .collect::<Option<Vec<_>>>()?;
    let items: Vec<String> = value
        .get("items")?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let project = value.get("project")?.as_str()?;
    let opened = concat_doc::file::read(project.as_bytes()).ok()?;
    let doc = opened.document.tables();
    let mut clips = Vec::with_capacity(items.len());
    for (row, id) in rows.into_iter().zip(items) {
        let id: ItemId = id.parse().ok()?;
        let clip = doc.items.get(id)?.as_ref().clone();
        let media = match &clip.content {
            Content::Media(cut) => doc.media.get(cut.media).map(|media| media.as_ref().clone()),
            _ => None,
        };
        clips.push(PresetClip { row, clip, media });
    }
    if clips.is_empty() {
        return None;
    }
    Some(ClipPreset {
        id: path.file_stem()?.to_string_lossy().into_owned(),
        name,
        kind,
        clips,
    })
}

/// Saves `clips` as a preset called `name`, in a sequence of `frame`,
/// and gives it back as read. The name is made unique among the files
/// there by numbering, so saving twice keeps both.
pub fn save(
    dirs: &AppDirs,
    name: &str,
    kind: PresetKind,
    frame: &Frame,
    clips: &[PresetClip],
    sources: &[ItemId],
) -> Result<ClipPreset, String> {
    if clips.is_empty() {
        return Err("no clips to save".to_owned());
    }
    if kind == PresetKind::Clip
        && clips
            .iter()
            .any(|held| matches!(held.clip.content, Content::Nest(_)))
    {
        return Err("compound".to_owned());
    }
    let project = project_of(name, kind, frame, clips, sources)?;
    let folder = dir(dirs);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let stem = unique_stem(&folder, &slug(name));
    let path = folder.join(format!("{stem}.json"));
    let text = serde_json::to_string_pretty(&project.wrapper).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|error| error.to_string())?;
    load(&path).ok_or_else(|| "the preset did not read back".to_owned())
}

struct Project {
    wrapper: serde_json::Value,
}

/// The clips as a small project of their own, and the wrapper that
/// names them in it.
fn project_of(
    name: &str,
    kind: PresetKind,
    frame: &Frame,
    clips: &[PresetClip],
    sources: &[ItemId],
) -> Result<Project, String> {
    let document = Document::<Model>::new();
    let mut draft = document.begin("Clip preset", Origin(0));
    let sequence: SequenceId = draft.mint().map_err(|_| "out of ids".to_owned())?;
    draft
        .sequences
        .insert(sequence, Sequence::new(name, frame.clone()))
        .map_err(|error| error.to_string())?;
    draft.view.showing = Some(sequence);
    draft.view.tabs = vec![sequence];

    let mut rows: Vec<usize> = clips.iter().map(|held| held.row).collect();
    rows.sort_unstable();
    rows.dedup();
    let mut lanes: BTreeMap<usize, LaneId> = BTreeMap::new();
    let mut order: Option<OrderKey> = None;
    for row in rows {
        let key = OrderKey::between(order.as_ref(), None).unwrap_or_else(OrderKey::middle);
        order = Some(key.clone());
        let lane: LaneId = draft.mint().map_err(|_| "out of ids".to_owned())?;
        draft
            .lanes
            .insert(lane, Lane::new(sequence, key))
            .map_err(|error| error.to_string())?;
        lanes.insert(row, lane);
    }

    let origin = clips
        .iter()
        .map(|held| held.clip.start)
        .min()
        .unwrap_or(Tick::ZERO);
    // New ids first, so a tie or a heard-in between two saved clips can
    // be pointed at the copy; one to a clip left behind is let go.
    let mut renamed: BTreeMap<ItemId, ItemId> = BTreeMap::new();
    for source in sources {
        let fresh: ItemId = draft.mint().map_err(|_| "out of ids".to_owned())?;
        renamed.insert(*source, fresh);
    }
    let mut items: Vec<String> = Vec::with_capacity(clips.len());
    let mut held_rows: Vec<usize> = Vec::with_capacity(clips.len());
    for (held, source) in clips.iter().zip(sources) {
        let mut clip = held.clip.clone();
        clip.lane = lanes[&held.row];
        clip.start = Tick::ZERO + (clip.start - origin);
        if let Some(link) = &mut clip.link {
            match renamed.get(&link.to) {
                Some(fresh) => link.to = *fresh,
                None => clip.link = None,
            }
        }
        if let Some(heard) = &mut clip.heard {
            match renamed.get(&heard.clip) {
                Some(fresh) => heard.clip = *fresh,
                None => clip.heard = None,
            }
        }
        match &mut clip.content {
            Content::Media(cut) => {
                let Some(media) = &held.media else {
                    return Err("a clip's file is not in the project".to_owned());
                };
                let fresh: MediaId = draft.mint().map_err(|_| "out of ids".to_owned())?;
                draft
                    .media
                    .insert(fresh, media.clone())
                    .map_err(|error| error.to_string())?;
                cut.media = fresh;
                // The enhanced copy and a background still are other
                // files of the project the preset was saved from; they
                // do not travel.
                cut.enhanced = None;
            }
            // An effects preset of a compound clip keeps its chains on a
            // layer: the inside sequence stays in its project.
            Content::Nest(_) => clip.content = Content::Layer,
            _ => {}
        }
        if clip
            .picture
            .background
            .as_ref()
            .and_then(concat_doc::model::Background::media)
            .is_some()
        {
            clip.picture.background = None;
        }
        let id = renamed[source];
        draft
            .items
            .insert(id, clip)
            .map_err(|error| error.to_string())?;
        items.push(id.to_string());
        held_rows.push(held.row);
    }
    let commit = draft
        .commit()
        .map_err(|rejected| format!("the preset would not hold together: {rejected:?}"))?;
    let text = concat_doc::file::write(commit.document());
    Ok(Project {
        wrapper: serde_json::json!({
            "concat-clip-preset": 1,
            "name": name,
            "kind": kind.as_str(),
            "rows": held_rows,
            "items": items,
            "project": text,
        }),
    })
}

/// A file stem from a preset's name: letters, numbers and dashes.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            out.extend(ch.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_owned();
    if out.is_empty() {
        "preset".to_owned()
    } else {
        out
    }
}

fn unique_stem(folder: &PathBuf, stem: &str) -> String {
    if !folder.join(format!("{stem}.json")).exists() {
        return stem.to_owned();
    }
    for number in 2.. {
        let candidate = format!("{stem}-{number}");
        if !folder.join(format!("{candidate}.json")).exists() {
            return candidate;
        }
    }
    stem.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use concat_doc::model::{Effect, Entry, MediaKind, Size};
    use concat_doc::{TickLen, TypedId};

    fn dirs() -> AppDirs {
        let root = std::env::temp_dir().join(format!(
            "concat-clip-presets-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        AppDirs {
            config: root.join("config"),
            data: root.join("data"),
        }
    }

    #[test]
    fn a_preset_round_trips_through_its_file() {
        let dirs = dirs();
        let media = Media {
            path: "/footage/a.mp4".to_owned(),
            name: "a.mp4".to_owned(),
            kind: MediaKind::Video,
            length: TickLen::new(10 * concat_doc::TICKS_PER_SECOND),
            size: Size::new(1920, 1080),
            has_sound: true,
            ..Media::default()
        };
        // Ids as a project would hold them; the preset renames them.
        let document = Document::<Model>::new();
        let mut draft = document.begin("test", Origin(0));
        let media_id: MediaId = draft.mint().unwrap();
        let lane: LaneId = draft.mint().unwrap();
        let item_id: ItemId = draft.mint().unwrap();
        let effect_id = draft.mint().unwrap();
        let mut clip = Item::new(
            lane,
            Tick::new(2 * concat_doc::TICKS_PER_SECOND),
            TickLen::new(3 * concat_doc::TICKS_PER_SECOND).unwrap(),
            Content::Media(concat_doc::model::MediaCut::whole(media_id)),
        );
        clip.name = "a.mp4".to_owned();
        clip.effects = vec![Entry::Known(Effect::new(effect_id, "concat.blur"))];
        let held = PresetClip {
            row: 1,
            clip,
            media: Some(media),
        };
        let saved = save(
            &dirs,
            "Warm look",
            PresetKind::EffectsSound,
            &Frame::hd(),
            &[held],
            &[item_id],
        )
        .unwrap();
        assert_eq!(saved.name, "Warm look");
        assert_eq!(saved.kind, PresetKind::EffectsSound);
        assert_eq!(saved.clips.len(), 1);
        assert_eq!(saved.clips[0].row, 1);
        assert_eq!(
            saved.clips[0].clip.start,
            Tick::ZERO,
            "relative to the group"
        );
        assert_eq!(saved.clips[0].clip.effects.len(), 1);
        assert_eq!(
            saved.clips[0].media.as_ref().unwrap().path,
            "/footage/a.mp4"
        );
        let listed = load_all(&dirs);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, saved.id);
        // Saving the same name again keeps both.
        let again = save(
            &dirs,
            "Warm look",
            PresetKind::Effects,
            &Frame::hd(),
            &saved.clips,
            &[item_id],
        )
        .unwrap();
        assert_ne!(again.id, saved.id);
        assert_eq!(load_all(&dirs).len(), 2);
        let _ = TypedId::any(item_id);
    }

    /// A transition preset keeps its package, knobs, duration and
    /// strength, and lands in the Transitions category; the older
    /// effects kinds still load, under Clip Presets.
    #[test]
    fn a_transition_preset_round_trips() {
        let dirs = dirs();
        let document = Document::<Model>::new();
        let mut draft = document.begin("test", Origin(0));
        let lane: LaneId = draft.mint().unwrap();
        let item_id: ItemId = draft.mint().unwrap();
        let effect_id = draft.mint().unwrap();
        let mut effect = Effect::new(effect_id, "concat.barn-door");
        effect.params.insert(
            "softness".to_owned(),
            concat_doc::model::Param::fixed(Some(42.0)),
        );
        effect.params.insert(
            "transition-speed".to_owned(),
            concat_doc::model::Param::fixed(Some(1.5)),
        );
        let mut clip = Item::new(
            lane,
            Tick::ZERO,
            TickLen::new(concat_doc::TICKS_PER_SECOND).unwrap(),
            Content::Transition(effect),
        );
        clip.name = "Barn Door".to_owned();
        clip.picture.opacity.value = 0.8;
        let held = PresetClip {
            row: 0,
            clip,
            media: None,
        };
        let saved = save(
            &dirs,
            "Barn Door transition preset",
            PresetKind::Transition,
            &Frame::hd(),
            &[held],
            &[item_id],
        )
        .unwrap();
        assert_eq!(saved.kind, PresetKind::Transition);
        assert_eq!(saved.kind.category(), 2);
        assert_eq!(PresetKind::Effects.category(), 3);
        assert_eq!(PresetKind::EffectsSound.category(), 3);
        let listed = load_all(&dirs);
        assert_eq!(listed.len(), 1);
        let clip = &listed[0].clips[0].clip;
        assert_eq!(clip.len.get(), concat_doc::TICKS_PER_SECOND);
        assert!((clip.picture.opacity.value - 0.8).abs() < 1e-9);
        let Content::Transition(effect) = &clip.content else {
            panic!("a transition clip");
        };
        assert_eq!(effect.package, "concat.barn-door");
        assert_eq!(effect.params["softness"].value, Some(42.0));
        assert_eq!(effect.params["transition-speed"].value, Some(1.5));
    }
}

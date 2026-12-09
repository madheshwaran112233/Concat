// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Compound clips: clips gathered into a sequence of their own and
//! taken apart again, each as one step of undo.

use concat_doc::commands::{Command, CommandError, run};
use concat_doc::model::{Content, ItemId, Media, MediaId, MediaKind, Model, SequenceId, Size};
use concat_doc::{
    Budget, Document, Entry as Step, History, Origin, TICKS_PER_SECOND, Tick, TickLen, TypedId,
};

type Hist = History<Model, Command, ()>;

fn secs(s: f64) -> Tick {
    Tick::new((s * TICKS_PER_SECOND as f64).round() as i64)
}

fn len(s: f64) -> TickLen {
    TickLen::new((s * TICKS_PER_SECOND as f64).round() as i64).unwrap()
}

fn video(path: &str, seconds: f64) -> Media {
    Media {
        path: path.to_owned(),
        name: path.to_owned(),
        kind: MediaKind::Video,
        length: Some(len(seconds)),
        size: Size::new(1920, 1080),
        has_sound: true,
        ..Media::default()
    }
}

fn exec(h: &mut Hist, command: Command) -> concat_doc::commands::Applied {
    let before = h.current().clone();
    let outcome = run(&before, &command, Origin(0)).unwrap();
    let applied = outcome.applied.clone();
    if let Some(commit) = outcome.commit {
        h.record(commit, Step::new(vec![command], (), ())).unwrap();
    }
    applied
}

fn project() -> Hist {
    let mut h = History::new(Document::new(), Budget::default());
    exec(&mut h, Command::AddTimeline);
    h.clear();
    h
}

fn m(h: &Hist) -> &Model {
    h.current().tables()
}

fn created<I: TypedId>(applied: &concat_doc::commands::Applied) -> I {
    applied.created.unwrap().typed().unwrap()
}

fn clip_at(h: &mut Hist, media: MediaId, start: f64) -> ItemId {
    created(&exec(
        h,
        Command::AddClipAtFirstFree {
            media,
            start: secs(start),
        },
    ))
}

#[test]
fn clips_become_one_nest_spanning_them_and_undo_restores() {
    let mut h = project();
    let media: MediaId = created(&exec(
        &mut h,
        Command::AddMedia {
            media: video("a.mp4", 10.0),
        },
    ));
    let first = clip_at(&mut h, media, 2.0);
    // Trim the first clip to 2s..5s by splitting and removing the tail is
    // overkill; two whole clips with a gap show the span plainly.
    let second = clip_at(&mut h, media, 14.0);
    let before = m(&h).clone();
    let applied = exec(
        &mut h,
        Command::MakeCompoundClip {
            items: vec![first, second],
        },
    );
    let nest: ItemId = created(&applied);
    assert_eq!(applied.selection, Some(vec![nest]));
    let item = m(&h).items.get(nest).unwrap();
    assert_eq!(item.start, secs(2.0));
    assert_eq!(item.len, len(22.0));
    let Content::Nest(nested) = &item.content else {
        panic!("the compound clip nests a sequence");
    };
    let inner: SequenceId = nested.sequence;
    assert_eq!(m(&h).sequences.get(inner).unwrap().name, "Compound clip");
    // The clips kept their ids and their places relative to the span.
    assert_eq!(m(&h).items.get(first).unwrap().start, secs(0.0));
    assert_eq!(m(&h).items.get(second).unwrap().start, secs(12.0));
    assert_ne!(
        m(&h)
            .lanes
            .get(m(&h).items.get(first).unwrap().lane)
            .unwrap()
            .sequence,
        m(&h).view.showing.unwrap()
    );
    // One undo step gives back the document before, view aside.
    let undone = h.undo().unwrap();
    let mut restored = undone.document.tables().clone();
    restored.view = before.view.clone();
    assert_eq!(restored, before);
}

#[test]
fn break_apart_restores_the_clips_where_the_compound_stood() {
    let mut h = project();
    let media: MediaId = created(&exec(
        &mut h,
        Command::AddMedia {
            media: video("a.mp4", 4.0),
        },
    ));
    let first = clip_at(&mut h, media, 3.0);
    let second = clip_at(&mut h, media, 8.0);
    let nest: ItemId = created(&exec(
        &mut h,
        Command::MakeCompoundClip {
            items: vec![first, second],
        },
    ));
    let applied = exec(&mut h, Command::BreakCompoundClip { item: nest });
    assert!(!m(&h).items.contains(nest));
    assert_eq!(m(&h).items.get(first).unwrap().start, secs(3.0));
    assert_eq!(m(&h).items.get(second).unwrap().start, secs(8.0));
    assert_eq!(m(&h).sequences.len(), 1, "the inside sequence is gone");
    let mut selection = applied.selection.unwrap();
    selection.sort();
    let mut want = vec![first, second];
    want.sort();
    assert_eq!(selection, want);
}

#[test]
fn compound_inside_compound_and_refusals() {
    let mut h = project();
    let media: MediaId = created(&exec(
        &mut h,
        Command::AddMedia {
            media: video("a.mp4", 4.0),
        },
    ));
    let clip = clip_at(&mut h, media, 0.0);
    let inner: ItemId = created(&exec(
        &mut h,
        Command::MakeCompoundClip { items: vec![clip] },
    ));
    let outer: ItemId = created(&exec(
        &mut h,
        Command::MakeCompoundClip { items: vec![inner] },
    ));
    assert!(matches!(
        m(&h).items.get(outer).unwrap().content,
        Content::Nest(_)
    ));
    // Breaking a plain clip and making from nothing are refused, and
    // leave the document as it was.
    let before = m(&h).clone();
    let refused = run(
        h.current(),
        &Command::BreakCompoundClip { item: clip },
        Origin(0),
    );
    assert!(matches!(refused, Err(CommandError::Refused(_))));
    let refused = run(
        h.current(),
        &Command::MakeCompoundClip { items: vec![] },
        Origin(0),
    );
    assert!(matches!(refused, Err(CommandError::Refused(_))));
    assert_eq!(m(&h), &before);
}

#[test]
fn opening_a_compound_is_a_sub_timeline_not_a_new_tab() {
    let mut h = project();
    let media: MediaId = created(&exec(
        &mut h,
        Command::AddMedia {
            media: video("a.mp4", 4.0),
        },
    ));
    let clip = clip_at(&mut h, media, 0.0);
    let parent = m(&h).view.showing.unwrap();
    let tabs = m(&h).view.tabs.clone();
    let nest: ItemId = created(&exec(
        &mut h,
        Command::MakeCompoundClip { items: vec![clip] },
    ));
    let Content::Nest(nested) = &m(&h).items.get(nest).unwrap().content else {
        panic!("the compound clip nests a sequence");
    };
    let inner = nested.sequence;

    // Opening the inside shows it without a tab of its own, even if an
    // older build left one there.
    exec(&mut h, Command::SelectTimeline { sequence: inner });
    assert_eq!(m(&h).view.showing, Some(inner));
    assert_eq!(m(&h).view.tabs, tabs, "no new timeline tab");

    // An edit inside is an edit of the sequence the parent nests, so
    // the parent shows it: the clip is the same item, moved.
    exec(
        &mut h,
        Command::MoveClips {
            moves: vec![concat_doc::commands::ClipMove {
                item: clip,
                lane: None,
                start: secs(1.0),
            }],
        },
    );
    assert_eq!(m(&h).items.get(clip).unwrap().start, secs(1.0));
    let Content::Nest(nested) = &m(&h).items.get(nest).unwrap().content else {
        panic!("the compound clip still nests a sequence");
    };
    assert_eq!(nested.sequence, inner);

    // Going back shows the parent, in its tab as before.
    exec(&mut h, Command::SelectTimeline { sequence: parent });
    assert_eq!(m(&h).view.showing, Some(parent));
    assert_eq!(m(&h).view.tabs, tabs);
}

#[test]
fn removing_the_parent_timeline_moves_showing_out_of_the_compound() {
    let mut h = project();
    let media: MediaId = created(&exec(
        &mut h,
        Command::AddMedia {
            media: video("a.mp4", 4.0),
        },
    ));
    let clip = clip_at(&mut h, media, 0.0);
    let parent = m(&h).view.showing.unwrap();
    let nest: ItemId = created(&exec(
        &mut h,
        Command::MakeCompoundClip { items: vec![clip] },
    ));
    let Content::Nest(nested) = &m(&h).items.get(nest).unwrap().content else {
        panic!("the compound clip nests a sequence");
    };
    let inner = nested.sequence;
    let other: SequenceId = created(&exec(&mut h, Command::AddTimeline));
    exec(&mut h, Command::SelectTimeline { sequence: inner });
    assert_eq!(m(&h).view.showing, Some(inner));
    // The parent goes: showing moves to a remaining timeline rather
    // than staying inside a compound clip that no longer exists.
    exec(&mut h, Command::RemoveTimeline { sequence: parent });
    assert_ne!(m(&h).view.showing, Some(inner));
    assert_eq!(m(&h).view.showing, Some(other));
}

#[test]
fn removing_empty_tracks_in_a_batch_is_one_undo_step() {
    // The shape Studio::remove_empty_tracks applies: every empty lane
    // but the main one, in one Batch.
    let mut h = project();
    let lanes: Vec<concat_doc::model::LaneId> = m(&h)
        .lanes
        .index()
        .of(m(&h).view.showing.unwrap())
        .map(|(id, _)| id)
        .collect();
    assert!(lanes.len() > 1, "a new timeline starts with spare lanes");
    let steps = h.undo_len();
    exec(
        &mut h,
        Command::Batch {
            commands: lanes[1..]
                .iter()
                .map(|lane| Command::RemoveTrack { lane: *lane })
                .collect(),
        },
    );
    let left: Vec<_> = m(&h)
        .lanes
        .index()
        .of(m(&h).view.showing.unwrap())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(left, vec![lanes[0]], "only the main lane is left");
    assert_eq!(h.undo_len(), steps + 1, "one step for the whole sweep");
    h.undo().unwrap();
    let back: Vec<_> = m(&h)
        .lanes
        .index()
        .of(m(&h).view.showing.unwrap())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(back, lanes, "one undo brings every lane back");
}

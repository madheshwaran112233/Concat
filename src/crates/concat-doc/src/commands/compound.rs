// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Compound clips: clips gathered into a sequence of their own, placed
//! back on their timeline as one item, and taken apart again.

use std::collections::{BTreeMap, BTreeSet};

use crate::id::TypedId;
use crate::model::{Content, Item, ItemId, LaneId, Nest, Sequence, SequenceId, TimeMap};
use crate::time::Tick;

use super::place::{Stack, is_free, lanes};
use super::{CommandError, Ed, refuse};

impl Ed<'_> {
    /// `makeCompoundClip`: the clips move into a new sequence, keeping
    /// their places relative to one another and to their lanes, and one
    /// nest item spanning the whole of them stands where they were.
    pub(crate) fn make_compound(&mut self, items: &[ItemId]) -> Result<(), CommandError> {
        let mut chosen: Vec<ItemId> = Vec::new();
        for id in items {
            if !chosen.contains(id) {
                chosen.push(*id);
            }
        }
        if chosen.is_empty() {
            return refuse("Select at least one clip to make a compound clip.");
        }
        let mut held = Vec::with_capacity(chosen.len());
        for id in &chosen {
            held.push((*id, self.item(*id)?));
        }
        if held.iter().all(|(_, item)| item.is_transition()) {
            return refuse("A transition on its own cannot be made into a compound clip.");
        }
        let sequence = self.sequence_of(held[0].1.lane)?;
        for (_, item) in &held[1..] {
            if self.sequence_of(item.lane)? != sequence {
                return refuse("A compound clip is made from clips on one timeline.");
            }
        }
        let start = held
            .iter()
            .map(|(_, item)| item.start)
            .min()
            .unwrap_or(Tick::ZERO);
        let mut end = start;
        for (_, item) in &held {
            let Some(item_end) = item.end() else {
                return refuse("Those clips run past the end of the timeline.");
            };
            end = end.max(item_end);
        }
        let Some(len) = (end - start).to_len() else {
            return refuse("Those clips have no length to compound.");
        };
        let stack = lanes(self.d, sequence);
        let involved: Vec<LaneId> = stack
            .iter()
            .copied()
            .filter(|lane| held.iter().any(|(_, item)| item.lane == *lane))
            .collect();
        // The nest stands on the lowest lane the clips came from that it
        // fits on whole; a clip left between two chosen ones on every
        // such lane puts it on a new lane above them instead of over it.
        let mut nest_lane = involved
            .iter()
            .copied()
            .find(|lane| is_free(self.d, *lane, start, len, &chosen));
        if nest_lane.is_none() {
            let above = involved.last().copied().unwrap_or(stack[0]);
            nest_lane = Some(self.new_lane(sequence, Stack::Above(above))?);
        }
        let nest_lane = nest_lane.unwrap_or(stack[0]);

        let parent = self
            .d
            .sequences
            .get(sequence)
            .cloned()
            .ok_or(CommandError::Gone {
                what: "timeline",
                id: sequence.any(),
            })?;
        let name = compound_name(self.d.sequences.iter().map(|(_, s)| s.name.as_str()));
        let inner: SequenceId = self.mint()?;
        let mut made = Sequence::new(name.clone(), parent.frame.clone());
        made.linkage = parent.linkage;
        self.d.sequences.insert(inner, made)?;
        let mut mapped: BTreeMap<LaneId, LaneId> = BTreeMap::new();
        for lane in &involved {
            let fresh = self.new_lane(inner, Stack::Top)?;
            if let Some(was) = self.d.lanes.get(*lane).cloned() {
                self.d.lanes.update(fresh, |now| {
                    now.visible = was.visible;
                    now.muted = was.muted;
                    now.captions = was.captions.clone();
                })?;
            }
            mapped.insert(*lane, fresh);
        }
        let inside: BTreeSet<ItemId> = chosen.iter().copied().collect();
        self.untie_outside(&inside)?;
        for (id, item) in &held {
            let lane = mapped[&item.lane];
            let at = Tick::ZERO + (item.start - start);
            self.update(*id, |now| {
                now.lane = lane;
                now.start = at;
                if now
                    .link
                    .as_ref()
                    .is_some_and(|link| !inside.contains(&link.to))
                {
                    now.link = None;
                }
                if now
                    .heard
                    .as_ref()
                    .is_some_and(|heard| !inside.contains(&heard.clip))
                {
                    now.heard = None;
                }
            })?;
        }
        let mut nest = Item::new(
            nest_lane,
            start,
            len,
            Content::Nest(Nest {
                sequence: inner,
                time: TimeMap::default(),
            }),
        );
        nest.name = name;
        let id = self.insert_item(nest)?;
        self.sweep_transitions(sequence)?;
        self.sweep_transitions(inner)?;
        self.created_item(id);
        Ok(())
    }

    /// `breakCompoundClip`: a compound clip's clips come back onto its
    /// timeline where the compound stood, and the sequence inside goes.
    /// Only a compound that still shows the whole of its inside at its
    /// own pace breaks apart; a trimmed or retimed one would come back
    /// as something other than what was showing.
    pub(crate) fn break_compound(&mut self, item: ItemId) -> Result<(), CommandError> {
        let held = self.item(item)?;
        let Content::Nest(nest) = &held.content else {
            return refuse("That clip is not a compound clip.");
        };
        if held.offset != Tick::ZERO || nest.time != TimeMap::default() {
            return refuse(
                "A compound clip that has been trimmed or retimed cannot be broken apart.",
            );
        }
        let inner = nest.sequence;
        let sequence = self.sequence_of(held.lane)?;
        let inner_lanes = lanes(self.d, inner);
        let mut inside: Vec<(ItemId, std::sync::Arc<Item>)> = Vec::new();
        for lane in &inner_lanes {
            for (id, _, _) in self.d.items.index().on_lane(*lane) {
                inside.push((id, self.item(id)?));
            }
        }
        let inner_end = inside
            .iter()
            .filter_map(|(_, clip)| clip.end())
            .max()
            .unwrap_or(Tick::ZERO);
        if inner_end > held.end().unwrap_or(Tick::ZERO) {
            return refuse(
                "A compound clip that has been trimmed or retimed cannot be broken apart.",
            );
        }
        // Each lane inside lands on the first lane from the compound's
        // own upward that its clips fit on whole, or a new lane on top:
        // breaking apart never lays a clip over one that stayed outside.
        let stack = lanes(self.d, sequence);
        let from = stack
            .iter()
            .position(|lane| *lane == held.lane)
            .unwrap_or(0);
        let mut used: BTreeSet<LaneId> = BTreeSet::new();
        let mut mapped: BTreeMap<LaneId, LaneId> = BTreeMap::new();
        for lane in &inner_lanes {
            let clips: Vec<&Item> = inside
                .iter()
                .filter(|(_, clip)| clip.lane == *lane)
                .map(|(_, clip)| clip.as_ref())
                .collect();
            if clips.is_empty() {
                continue;
            }
            let fits = |candidate: LaneId| {
                clips.iter().all(|clip| {
                    is_free(
                        self.d,
                        candidate,
                        held.start + (clip.start - Tick::ZERO),
                        clip.len,
                        &[item],
                    )
                })
            };
            let target = stack[from..]
                .iter()
                .copied()
                .find(|candidate| !used.contains(candidate) && fits(*candidate));
            let target = match target {
                Some(target) => target,
                None => {
                    let fresh = self.new_lane(sequence, Stack::Top)?;
                    if let Some(was) = self.d.lanes.get(*lane).cloned() {
                        self.d.lanes.update(fresh, |now| {
                            now.visible = was.visible;
                            now.muted = was.muted;
                            now.captions = was.captions.clone();
                        })?;
                    }
                    fresh
                }
            };
            used.insert(target);
            mapped.insert(*lane, target);
        }
        let restored: Vec<ItemId> = inside.iter().map(|(id, _)| *id).collect();
        for (id, clip) in &inside {
            let lane = mapped[&clip.lane];
            let at = held.start + (clip.start - Tick::ZERO);
            self.update(*id, |now| {
                now.lane = lane;
                now.start = at;
            })?;
        }
        self.take_out(item)?;
        for lane in inner_lanes {
            self.d.lanes.remove(lane)?;
        }
        self.d.sequences.remove(inner)?;
        self.d.view.tabs.retain(|tab| *tab != inner);
        if self.d.view.showing == Some(inner) {
            self.d.view.showing = Some(sequence);
        }
        self.sweep_transitions(sequence)?;
        self.out.selection = Some(restored);
        Ok(())
    }

    /// Ties and heard-in references between the clips going inside a
    /// compound and the ones staying out are let go: both name a clip of
    /// the same sequence, which the two sides no longer are.
    fn untie_outside(&mut self, inside: &BTreeSet<ItemId>) -> Result<(), CommandError> {
        let mut tied: Vec<ItemId> = Vec::new();
        let mut heard: Vec<ItemId> = Vec::new();
        for id in inside {
            tied.extend(
                self.d
                    .items
                    .index()
                    .tied_to(*id)
                    .filter(|other| !inside.contains(other)),
            );
            heard.extend(
                self.d
                    .items
                    .index()
                    .heard_in(*id)
                    .filter(|other| !inside.contains(other)),
            );
        }
        for id in tied {
            self.update(id, |item| item.link = None)?;
        }
        for id in heard {
            self.update(id, |item| item.heard = None)?;
        }
        Ok(())
    }
}

/// The next compound clip's name: "Compound clip", then numbered.
fn compound_name<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut highest = 0u64;
    for name in names {
        if name == "Compound clip" {
            highest = highest.max(1);
        } else if let Some(rest) = name.strip_prefix("Compound clip ")
            && let Ok(number) = rest.trim().parse::<u64>()
        {
            highest = highest.max(number);
        }
    }
    if highest == 0 {
        "Compound clip".to_owned()
    } else {
        format!("Compound clip {}", highest.saturating_add(1))
    }
}

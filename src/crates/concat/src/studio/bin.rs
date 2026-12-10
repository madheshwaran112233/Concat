// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors
//! The bin: the project's media, its art, posters and strips.

use super::*;

/// The key a cut's waveform is held under: its file's, and the stream it
/// plays when that is not the file's first.
fn clip_art_key(clip: &Item) -> Option<String> {
    match &clip.content {
        Content::Media(cut) => Some(art_key(&cut.media.to_string(), cut.stream)),
        _ => None,
    }
}

impl Studio {
    // ── the bin ──

    /// Gives every media item the row Slint knows it by; see
    /// `MediaBin::assign_rows`.
    pub(super) fn assign_media_rows(&mut self) {
        let mut bin = std::mem::take(&mut self.media);
        bin.assign_rows(self.doc());
        self.media = bin;
    }

    /// Whether the card for `id` has its proxy turned off this sitting.
    pub fn proxy_disabled(&self, id: &str) -> bool {
        self.proxy_disabled.contains(id)
    }

    /// A proxy setting changed - resolution, import mode, the
    /// larger-than-1080p line, or the scrub-copies switch: every file
    /// is seen to again on the next art scan, at the new choice. A
    /// copy at the old resolution is another name, so it is neither
    /// read nor kept; the sweep takes it on the next open.
    pub fn proxies_changed(&mut self) {
        self.proxied.clear();
        self.art_stamp = None;
    }

    /// The facts a proxy decision needs about one bin item, cloned
    /// out of the document: path, size, range, HDR.
    pub(super) fn proxy_facts(
        &self,
        id: &str,
    ) -> Option<(String, u32, u32, Option<concat_media::ColorRange>, bool)> {
        let item =
            doc_view::parse::<MediaId>(id).and_then(|media| doc_view::media(self.doc(), media))?;
        if item.kind != model::MediaKind::Video || item.placeholder {
            return None;
        }
        let size = item.size?;
        Some((
            item.path.clone(),
            size.width.get(),
            size.height.get(),
            item.range.as_ref().and_then(concat_export::engine_range),
            matches!(item.color, model::ColorSpace::Hlg | model::ColorSpace::Pq),
        ))
    }

    /// Makes (or remakes) the proxy of one bin item at the chosen
    /// resolution, whatever the import mode says: asked for by hand
    /// from the card, or answered yes on the import question. Turns
    /// its use back on. Returns whether it has or will have one.
    pub fn create_proxy(&mut self, id: &str, regenerate: bool) -> bool {
        let Some(session) = self.session.as_ref() else {
            return false;
        };
        let project = session.path().to_owned();
        let Some((path, width, height, range, hdr)) = self.proxy_facts(id) else {
            return false;
        };
        let resolution = self.prefs.proxy_resolution();
        if regenerate && concat_host::proxy::progress(&path).is_none() {
            concat_host::proxy::delete(std::path::Path::new(&project), &path, range, resolution);
        }
        self.proxy_disabled.remove(id);
        let made = concat_host::proxy::ensure(
            std::path::Path::new(&project),
            &path,
            width,
            height,
            range,
            hdr,
            resolution,
        );
        if made {
            self.proxied.insert(id.to_owned());
        }
        made
    }

    /// Deletes one bin item's proxy and stops using it. It stays
    /// deleted this sitting - the import mode does not remake what
    /// was just thrown away - until Create proxy on the card.
    pub fn delete_proxy(&mut self, id: &str) -> bool {
        let Some(session) = self.session.as_ref() else {
            return false;
        };
        let project = session.path().to_owned();
        let Some((path, _, _, range, _)) = self.proxy_facts(id) else {
            return false;
        };
        let removed = concat_host::proxy::delete(
            std::path::Path::new(&project),
            &path,
            range,
            self.prefs.proxy_resolution(),
        );
        self.proxy_disabled.insert(id.to_owned());
        self.proxied.insert(id.to_owned());
        removed
    }

    /// The card's Use proxy switch for one file. Off, playback and
    /// scrubbing read the original and nothing remakes the copy; on,
    /// a copy already there is adopted again, and under Always a
    /// missing one is made.
    pub fn set_proxy_use(&mut self, id: &str, on: bool) {
        if !on {
            if let Some((path, _, _, _, _)) = self.proxy_facts(id) {
                concat_host::proxy::stop_using(&path);
            }
            self.proxy_disabled.insert(id.to_owned());
            return;
        }
        self.proxy_disabled.remove(id);
        self.proxied.remove(id);
        if self.prefs.scrub_copies()
            && self.prefs.proxy_import_mode() == crate::prefs::ProxyImportMode::Always
        {
            self.create_proxy(id, false);
        } else if let Some(session) = self.session.as_ref() {
            let project = session.path().to_owned();
            if let Some((path, _, _, range, hdr)) = self.proxy_facts(id) {
                concat_host::proxy::adopt_existing(
                    std::path::Path::new(&project),
                    &path,
                    range,
                    hdr,
                    self.prefs.proxy_resolution(),
                );
                self.proxied.insert(id.to_owned());
            }
        }
    }

    /// Decodes art for every media item that has none yet: its pictures
    /// and the waveform of its default audio stream - and, for every clip
    /// that plays another of its media's streams, that stream's waveform
    /// too, so a lane shows the sound it will make.
    pub(crate) fn request_media_art(&mut self) {
        // A song's beats are heard alongside its waveform; see beats.rs.
        self.request_beats();
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let project_path = session.path().to_owned();
        // Proxies, seen to once per file per project: with scrub
        // copies on, Always makes a missing one (only larger than
        // 1080p, when that line is set), while Ask and Never adopt a
        // copy already there and write nothing - Ask's making happens
        // on the import question's answer, Never's only by hand from
        // a card. A file whose proxy was turned off or deleted this
        // sitting is left alone either way. See concat_host::proxy.
        type Unproxied = (
            String,
            String,
            u32,
            u32,
            Option<concat_media::ColorRange>,
            bool,
        );
        let unproxied: Vec<Unproxied> = doc_view::bin(self.doc())
            .filter(|_| self.prefs.scrub_copies())
            .filter(|(_, item)| item.kind == model::MediaKind::Video && !item.placeholder)
            .map(|(id, item)| (id.to_string(), item))
            .filter(|(id, _)| !self.proxied.contains(id) && !self.proxy_disabled.contains(id))
            .filter_map(|(id, item)| {
                let size = item.size?;
                Some((
                    id,
                    item.path.clone(),
                    size.width.get(),
                    size.height.get(),
                    item.range.as_ref().and_then(concat_export::engine_range),
                    matches!(item.color, model::ColorSpace::Hlg | model::ColorSpace::Pq),
                ))
            })
            .collect();
        let resolution = self.prefs.proxy_resolution();
        let always = self.prefs.proxy_import_mode() == crate::prefs::ProxyImportMode::Always;
        let only_large = self.prefs.proxy_only_large();
        for (id, path, width, height, range, hdr) in unproxied {
            if always && !(only_large && !concat_host::proxy::larger_than_1080p(width, height)) {
                concat_host::proxy::ensure(
                    std::path::Path::new(&project_path),
                    &path,
                    width,
                    height,
                    range,
                    hdr,
                    resolution,
                );
            } else {
                concat_host::proxy::adopt_existing(
                    std::path::Path::new(&project_path),
                    &path,
                    range,
                    hdr,
                    resolution,
                );
            }
            self.proxied.insert(id);
        }
        /// A media item whose own art is missing, or another of its audio
        /// streams whose waveform a clip plays.
        struct Want {
            id: String,
            path: String,
            kind: model::MediaKind,
            has_audio: bool,
            duration: Option<f64>,
            /// The stream whose waveform alone is wanted, or `None` for
            /// the item's own art: its picture, filmstrip and waveform.
            stream: Option<u32>,
            /// The levels the file is read as, so the filmstrip reads the
            /// proxy written for that reading.
            range: Option<concat_media::ColorRange>,
        }
        let doc = self.doc();
        let want_of = |id: MediaId, item: &model::Media, stream: Option<u32>| Want {
            id: id.to_string(),
            path: item.path.clone(),
            kind: item.kind.clone(),
            has_audio: item.has_sound,
            duration: item.length.map(doc_view::len_secs),
            stream,
            range: item.range.as_ref().and_then(concat_export::engine_range),
        };
        let mut wanted: Vec<Want> = doc_view::bin(doc)
            .filter(|(_, item)| !item.placeholder && !item.path.is_empty())
            .filter(|(id, item)| {
                self.missing_art(&id.to_string(), &item.kind, item.has_sound)
                    .any()
            })
            .map(|(id, item)| want_of(id, item, None))
            .collect();
        // The other streams clips have chosen, once each, on every
        // timeline.
        let mut asked: HashSet<String> = HashSet::new();
        for (_, clip) in doc.items.iter() {
            let Content::Media(cut) = &clip.content else {
                continue;
            };
            let Some(stream) = cut.stream else {
                continue;
            };
            let Some(item) = doc_view::media(doc, cut.media) else {
                continue;
            };
            if item.placeholder
                || item.path.is_empty()
                || !(item.kind == model::MediaKind::Audio || item.has_sound)
            {
                continue;
            }
            let key = art_key(&cut.media.to_string(), Some(stream));
            if self.peaks.contains_key(&key)
                || self.art_pending.contains(&key)
                || self.art_failed.contains(&key)
                || !asked.insert(key)
            {
                continue;
            }
            wanted.push(want_of(cut.media, item, Some(stream)));
        }
        // Each piece of art is a job of its own, on the scheduler's lane
        // for it (see host.rs): the cards' pictures first and on every
        // worker, then the waveforms, then the filmstrips, a few at a
        // time. A card shows its picture the moment its one frame is
        // decoded, never after a filmstrip - its own, or those of every
        // file imported before it.
        for want in wanted {
            let Want {
                id,
                path,
                kind,
                has_audio,
                duration,
                stream,
                range,
            } = want;
            let project = project_path.clone();

            if let Some(stream) = stream {
                self.art_pending.insert(art_key(&id, Some(stream)));
                spawn_wave(
                    move || media_peaks(id, path, project, Some(stream)),
                    Self::peaks_landed,
                );
                continue;
            }

            // Restore pictures from the project's JPEG artwork cache before
            // starting a decoder. Peaks already have their own disk cache in
            // concat-media; thumbnails and filmstrips are what used to be
            // recreated on every project open.
            let mut missing = self.missing_art(&id, &kind, has_audio);
            if missing.poster || missing.strip {
                let cached = cached_media_art(&project_path, &id, &path, kind.clone());
                if let Some(image) = cached.thumbnail {
                    self.media.thumbs.insert(id.clone(), image);
                }
                if let Some(strip) = cached.strip {
                    self.strips.insert(id.clone(), strip.into());
                }
                missing = self.missing_art(&id, &kind, has_audio);
            }

            if missing.poster {
                self.art_pending.insert(poster_key(&id));
                let (id, path, project, kind) =
                    (id.clone(), path.clone(), project.clone(), kind.clone());
                spawn_poster(
                    move || media_poster(id, path, kind, duration, project),
                    |studio, _, _, poster: MediaPoster| {
                        let key = poster_key(&poster.id);
                        studio.art_pending.remove(&key);
                        match poster.thumbnail {
                            Some(frame) => {
                                studio
                                    .media
                                    .thumbs
                                    .insert(poster.id.clone(), image_of(&frame));
                            }
                            None => {
                                studio.art_failed.insert(key);
                            }
                        }
                        if let Some((frame, frames)) = poster.strip {
                            studio.strips.insert(poster.id, Strip::of(&frame, frames));
                        }
                    },
                );
            }
            if missing.peaks {
                self.art_pending.insert(art_key(&id, None));
                let (id, path, project) = (id.clone(), path.clone(), project.clone());
                spawn_wave(
                    move || media_peaks(id, path, project, None),
                    Self::peaks_landed,
                );
            }
            if missing.strip {
                self.art_pending.insert(strip_key(&id));
                let resolution = self.prefs.proxy_resolution();
                spawn_art(
                    move || media_strip(id, path, project, range, resolution),
                    |studio, _, _, art: MediaArt| {
                        let key = strip_key(&art.id);
                        studio.art_pending.remove(&key);
                        match art.strip {
                            Some((frame, frames)) => {
                                studio.strips.insert(art.id, Strip::of(&frame, frames));
                            }
                            None => {
                                studio.art_failed.insert(key);
                            }
                        }
                    },
                );
            }
        }
        self.trim_thumbnails();
        self.request_window_art();
    }

    /// Holds the bin's thumbnails in RAM to the performance mode's cap,
    /// selected cards kept first. Evicted cards redraw from the disk
    /// artwork cache on the next art scan; nothing is lost.
    pub fn trim_thumbnails(&mut self) {
        let cap = self.prefs.performance_mode().thumbnail_cap();
        if self.media.thumbs.len() <= cap {
            return;
        }
        let selected = self.media.selected.clone();
        let mut excess = self.media.thumbs.len() - cap;
        self.media.thumbs.retain(|id, _| {
            if excess > 0 && !selected.contains(id) {
                excess -= 1;
                false
            } else {
                true
            }
        });
    }

    /// What of media item `id`'s own art is neither held, nor being made,
    /// nor known not to come: its card's picture (a still's is its
    /// filmstrip too), its filmstrip, its first stream's waveform.
    pub(super) fn missing_art(
        &self,
        id: &str,
        kind: &model::MediaKind,
        has_audio: bool,
    ) -> MissingArt {
        let open = |key: &str| !self.art_pending.contains(key) && !self.art_failed.contains(key);
        MissingArt {
            poster: *kind != model::MediaKind::Audio
                && (!self.media.thumbs.contains_key(id)
                    || (*kind == model::MediaKind::Image && !self.strips.contains_key(id)))
                && open(&poster_key(id)),
            strip: *kind == model::MediaKind::Video
                && !self.strips.contains_key(id)
                && open(&strip_key(id)),
            peaks: (*kind == model::MediaKind::Audio || has_audio)
                && !self.peaks.contains_key(id)
                && open(&art_key(id, None)),
        }
    }

    /// A waveform decoded on a worker, in its place: the drawn envelopes
    /// made from the one before it, if any, go with it.
    fn peaks_landed(&mut self, _: &App, _: &Models, art: MediaArt) {
        let key = art_key(&art.id, art.stream);
        self.art_pending.remove(&key);
        match art.peaks {
            Some(peaks) => {
                let prefix = format!("{key}|");
                self.peaks.insert(key, peaks);
                self.waves
                    .borrow_mut()
                    .retain(|key, _| !key.starts_with(&prefix));
            }
            None => {
                self.art_failed.insert(key);
            }
        }
    }

    /// Decodes a cell strip for every picture clip on the current timeline
    /// whose cut is too short a piece of its footage for the file's own
    /// strip - see `host::strip_window` - and lets go of the cells nothing
    /// shows once there are more than `WINDOWS_KEPT` of them.
    pub(super) fn request_window_art(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let project_path = session.path().to_owned();
        struct Want {
            key: String,
            id: String,
            path: String,
            level: u32,
            cell: u32,
            duration: f64,
        }
        let mut shown: HashSet<String> = HashSet::new();
        let mut wanted: Vec<Want> = Vec::new();
        for (_, clip) in doc_view::items(self.doc()) {
            if self.kind(clip) != Kind::Video {
                continue;
            }
            let Some(media) = doc_view::media_id(clip) else {
                continue;
            };
            let Some(item) = doc_view::media(self.doc(), media) else {
                continue;
            };
            if item.placeholder || item.path.is_empty() {
                continue;
            }
            let Some((start, span, duration)) = self.cut_of(clip) else {
                continue;
            };
            let Some((level, cell)) = strip_window(start, span, duration) else {
                continue;
            };
            let id = media.to_string();
            let key = window_key(&id, level, cell);
            if !shown.insert(key.clone())
                || self.windows.contains_key(&key)
                || self.window_pending.contains(&key)
            {
                continue;
            }
            wanted.push(Want {
                key,
                id,
                path: item.path.clone(),
                level,
                cell,
                duration,
            });
        }
        if self.windows.len() > WINDOWS_KEPT {
            self.windows.retain(|key, _| shown.contains(key));
        }
        for want in wanted {
            let Want {
                key,
                id,
                path,
                level,
                cell,
                duration,
            } = want;
            if let Some(strip) = cached_window_art(&project_path, &id, &path, level, cell) {
                self.windows.insert(key, strip.into());
                continue;
            }
            self.window_pending.insert(key);
            let project = project_path.clone();
            spawn_strip(
                move || window_art(id, path, project, level, cell, duration),
                |studio, _, _, art: WindowArt| {
                    let key = window_key(&art.id, art.level, art.cell);
                    studio.window_pending.remove(&key);
                    if let Some((frame, frames)) = art.strip {
                        studio.windows.insert(key, Strip::of(&frame, frames));
                    }
                },
            );
        }
    }

    /// A picture clip's cut as fractions of its footage - where it begins
    /// and how much it covers - with the footage's length in seconds.
    /// `None` for a still or footage of unknown length: one frame, all of it.
    fn cut_of(&self, clip: &Item) -> Option<(f64, f64, f64)> {
        let media = doc_view::media_of(self.doc(), clip)?;
        if media.kind == model::MediaKind::Image {
            return None;
        }
        let seconds = media
            .length
            .map(doc_view::len_secs)
            .filter(|seconds| *seconds > 0.0)?;
        let (from, span) = doc_view::covered(clip)?;
        let (from, span) = (doc_view::secs(from), doc_view::dur_secs(span));
        // A cut played backwards covers the same footage from its end.
        let (from, span) = if span < 0.0 {
            (from + span, -span)
        } else {
            (from, span)
        };
        Some((
            (from / seconds).clamp(0.0, 1.0),
            (span / seconds).clamp(0.0, 1.0),
            seconds,
        ))
    }

    /// The clip's filmstrip, with the window of the strip its cut covers:
    /// where in the footage it starts and how much of the footage it spans,
    /// both as fractions, so the lane can pick the frame under each tile
    /// without knowing about speed or source time.
    pub(super) fn strip_of(&self, clip: &Item) -> StripData {
        if !matches!(self.kind(clip), Kind::Video | Kind::Image) {
            return StripData::default();
        }
        let Some(media) = doc_view::media_id(clip).map(|id| id.to_string()) else {
            return StripData::default();
        };
        let Some(mut strip) = self.strips.get(&media) else {
            return StripData::default();
        };
        let (mut start, mut span) = (0.0, 1.0);
        if let Some((cut_start, cut_span, duration)) = self.cut_of(clip) {
            start = cut_start;
            span = cut_span;
            // The cell strip, once it is here: the cut re-expressed as a
            // window of that cell rather than of the whole file. Until it
            // arrives the file's strip stands in, and the tiles repeat.
            if let Some((level, cell)) = strip_window(start, span, duration)
                && let Some(window) = self.windows.get(&window_key(&media, level, cell))
            {
                let (cell_start, cell_span) = (window_start(level, cell), window_span(level));
                start = ((start - cell_start) / cell_span).clamp(0.0, 1.0);
                span = (span / cell_span).clamp(0.0, 1.0);
                strip = window;
            }
        }
        StripData {
            image: strip.image.clone(),
            frames: strip.frames,
            frame_width: strip.frame_width,
            height: strip.height,
            start: start as f32,
            span: span as f32,
        }
    }

    /// The memoised envelope for one clip, quantised to a thirtieth of a
    /// second so a trim revisits a handful of entries rather than minting
    /// one per pointer event, and to a step of columns so a zoom rebuilds
    /// it at each step of that and not at every pixel. A sound clip's
    /// whole body, a picture clip's band under its frames; a picture that
    /// is muted, or whose file has no sound, shows the empty band.
    ///
    /// At unity and with no floor: the clip's volume scales the drawing in
    /// the lane, so a volume drag never comes here, and a quiet passage
    /// turned up keeps its shape - see `format::wave_path`.
    ///
    /// Only the window of the clip that is on screen, and a screen either
    /// side of it, is built: what comes back is the path and where it
    /// sits on the clip, as fractions of the clip's length. A clip zoomed
    /// in far enough to be wider than the screen many times over would
    /// otherwise spread its bars across all of that width - a bar the
    /// width of a finger - or want tens of thousands of them. This way a
    /// bar is one pitch on screen at every zoom, and the count is bounded
    /// by the screen, not the clip. The window is quantised to strides
    /// of sixty-four bars, so a scroll rebuilds at each stride and not at
    /// every pixel, and the cache holds a few hundred windows before it
    /// is emptied.
    /// The clip's first (`tail` false) or last seconds of sound, as far
    /// as a fade can reach - half the clip, ten seconds at most, as the
    /// Audio tab bounds its fades - drawn as bars in a 1x1 box: the tab's
    /// fade panes. Empty while the peaks are not in, and for a muted clip.
    pub(super) fn wave_end(&self, clip: &Item, tail: bool) -> SharedString {
        /// Bars across a pane: about one per three pixels of its width.
        const COLUMNS: usize = 64;
        if clip.sound.muted || !matches!(self.kind(clip), Kind::Audio | Kind::Video) {
            return SharedString::default();
        }
        let Some(art) = clip_art_key(clip) else {
            return SharedString::default();
        };
        let Some(peaks) = self.peaks.get(&art) else {
            return SharedString::default();
        };
        let duration = doc_view::len_s(clip) as f32;
        let window = (duration / 2.0).clamp(0.1, 10.0).min(duration);
        if window <= 0.0 {
            return SharedString::default();
        }
        let from = if tail { duration - window } else { 0.0 };
        let source_start = doc_view::in_point_s(clip) as f32;
        let key = format!("end|{art}|{source_start:.3}|{from:.3}|{window:.3}");
        if let Some(cached) = self.waves.borrow().get(&key) {
            return cached.clone();
        }
        let built = SharedString::from(wave_path(
            peaks,
            source_start + from,
            window,
            COLUMNS,
            WAVE_BAR,
            0.0,
        ));
        let mut waves = self.waves.borrow_mut();
        if waves.len() >= 512 {
            waves.clear();
        }
        waves.insert(key, built.clone());
        built
    }

    pub(super) fn wave(&self, clip: &Item) -> (SharedString, f32, f32) {
        if clip.sound.muted {
            return Default::default();
        }
        // The stream this clip plays; its peaks come when they are decoded,
        // and until then the lane is bare rather than showing another
        // track's shape.
        let Some(art) = clip_art_key(clip) else {
            return Default::default();
        };
        let Some(peaks) = self.peaks.get(&art) else {
            return Default::default();
        };
        let step = |seconds: f32| (seconds * WAVE_STEPS).round() / WAVE_STEPS;
        let (source_start, duration) = (
            step(doc_view::in_point_s(clip) as f32),
            step(doc_view::len_s(clip) as f32),
        );
        let clip_start = doc_view::start_s(clip) as f32;
        if duration <= 0.0 {
            return Default::default();
        }
        let seconds_per_pixel = self.lanes.seconds_per_pixel;
        let stride = (WAVE_PITCH * seconds_per_pixel * 64.0).max(1.0 / WAVE_STEPS);
        let (from, to) = match self.lanes.published_span() {
            Some((left, right)) => {
                let from = (left - clip_start).max(0.0);
                let to = (right - clip_start).min(duration);
                if to > from {
                    (
                        (from / stride).floor() * stride,
                        ((to / stride).ceil() * stride).min(duration),
                    )
                } else {
                    (0.0, duration)
                }
            }
            None => (0.0, duration),
        };
        let window = to - from;
        let columns = wave_columns(window, seconds_per_pixel);
        let placed = (from / duration, window / duration);
        let key = format!("{art}|{source_start:.3}|{from:.3}|{window:.3}|{columns}");
        if let Some(cached) = self.waves.borrow().get(&key) {
            return (cached.clone(), placed.0, placed.1);
        }
        let built = SharedString::from(wave_path(
            peaks,
            source_start + from,
            window,
            columns,
            WAVE_BAR,
            0.0,
        ));
        let mut waves = self.waves.borrow_mut();
        if waves.len() >= 512 {
            waves.clear();
        }
        waves.insert(key, built.clone());
        (built, placed.0, placed.1)
    }
}

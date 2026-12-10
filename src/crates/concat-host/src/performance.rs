// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! The performance mode: how much memory and background work the
//! editor spends to keep playback and scrubbing smooth.
//!
//! Smooth (the default) spends: a frame cache half again the
//! machine-sized budget, decode-ahead twice as deep, more warm
//! readers, a larger thumbnail cache in RAM, and shader warm-up at
//! launch. Eco spends as little as it can: a quarter of the budget,
//! a shallow decode-ahead, few readers, few thumbnails held, no
//! warm-up. Balanced is the sizing the editor always had. Applying a
//! mode resizes the live caches; nothing needs a restart.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceMode {
    #[default]
    Smooth,
    Balanced,
    Eco,
}

impl PerformanceMode {
    pub const ALL: [PerformanceMode; 3] = [
        PerformanceMode::Smooth,
        PerformanceMode::Balanced,
        PerformanceMode::Eco,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }

    pub fn at(index: usize) -> Option<PerformanceMode> {
        Self::ALL.get(index).copied()
    }

    /// Frame-cache bytes for a machine whose balanced budget is
    /// `base` (see `ReaderPool::frame_budget`).
    pub fn frame_cache_bytes(self, base: usize) -> usize {
        match self {
            PerformanceMode::Smooth => base + base / 2,
            PerformanceMode::Balanced => base,
            PerformanceMode::Eco => (base / 4).max(64 * 1024 * 1024),
        }
    }

    /// Frames decoded ahead of the playhead.
    pub fn prefetch_ahead(self) -> u32 {
        match self {
            PerformanceMode::Smooth => 16,
            PerformanceMode::Balanced => concat_media::prefetch::AHEAD,
            PerformanceMode::Eco => 3,
        }
    }

    /// Warm decoders kept open.
    pub fn max_readers(self) -> usize {
        match self {
            PerformanceMode::Smooth => 12,
            PerformanceMode::Balanced => 8,
            PerformanceMode::Eco => 3,
        }
    }

    /// Bin thumbnails held in RAM at once (the disk artwork cache is
    /// unaffected; evicted cards redraw from it).
    pub fn thumbnail_cap(self) -> usize {
        match self {
            PerformanceMode::Smooth => 512,
            PerformanceMode::Balanced => 256,
            PerformanceMode::Eco => 64,
        }
    }

    /// Whether launch warms the effect shaders in the background.
    pub fn warm_up(self) -> bool {
        !matches!(self, PerformanceMode::Eco)
    }

    /// Puts the mode into effect on the live caches and prefetch.
    pub fn apply(self) {
        let base = concat_media::ReaderPool::frame_budget(crate::memory::total());
        let pool = crate::scheduler().pool();
        pool.set_budget(self.frame_cache_bytes(base));
        pool.set_max_readers(self.max_readers());
        concat_media::prefetch::set_ahead(self.prefetch_ahead());
        log::info!(
            "performance: {self:?} · frame cache {} MB · prefetch {} · readers {}",
            self.frame_cache_bytes(base) / (1024 * 1024),
            self.prefetch_ahead(),
            self.max_readers()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_is_the_default_and_spends_most_eco_least() {
        assert_eq!(PerformanceMode::default(), PerformanceMode::Smooth);
        let base = 512 * 1024 * 1024;
        assert!(PerformanceMode::Smooth.frame_cache_bytes(base) > base);
        assert_eq!(PerformanceMode::Balanced.frame_cache_bytes(base), base);
        assert!(PerformanceMode::Eco.frame_cache_bytes(base) < base / 2);
        assert!(PerformanceMode::Eco.frame_cache_bytes(1024) >= 64 * 1024 * 1024);
        assert!(
            PerformanceMode::Smooth.prefetch_ahead() > PerformanceMode::Balanced.prefetch_ahead()
        );
        assert!(PerformanceMode::Eco.prefetch_ahead() < PerformanceMode::Balanced.prefetch_ahead());
        assert!(PerformanceMode::Smooth.thumbnail_cap() > PerformanceMode::Eco.thumbnail_cap());
        assert!(PerformanceMode::Smooth.warm_up() && !PerformanceMode::Eco.warm_up());
        for (index, mode) in PerformanceMode::ALL.iter().enumerate() {
            assert_eq!(PerformanceMode::at(index), Some(*mode));
            assert_eq!(mode.index(), index);
        }
        assert_eq!(PerformanceMode::at(3), None);
    }
}

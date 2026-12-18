//! The atlas tiles a window keeps for each [`crate::ImageStream`] it draws.

use std::{
    borrow::Cow,
    sync::{Arc, Weak},
};

use anyhow::{Context as _, Result};
use collections::FxHashMap;

use super::Window;
use crate::{AtlasKey, AtlasTile, ImageId, RenderImage, RenderImageParams, StreamLife};

/// The tiles of one stream. Each image of it goes in one of two slots, the one the image drawn
/// before it did not use, so a new image is never uploaded over the tile a frame still being
/// drawn may read.
#[derive(Default)]
pub(super) struct StreamTiles {
    life: Weak<StreamLife>,
    /// The image each slot is for, until that image is dropped.
    slots: [Option<ImageId>; 2],
    newest_slot: usize,
    /// The image whose pixels each tile holds, by the tile's frame index in the atlas.
    uploaded: FxHashMap<usize, ImageId>,
}

impl StreamTiles {
    fn find_slot(&self, image: ImageId) -> Option<usize> {
        self.slots.iter().position(|slot| *slot == Some(image))
    }

    fn take_slot(&mut self, image: ImageId) -> usize {
        if let Some(slot) = self.find_slot(image) {
            return slot;
        }
        let slot = 1 - self.newest_slot;
        self.slots[slot] = Some(image);
        self.newest_slot = slot;
        slot
    }
}

fn tile_index(frame_index: usize, slot: usize) -> usize {
    frame_index * 2 + slot
}

fn stream_key(stream: ImageId, tile_index: usize) -> AtlasKey {
    AtlasKey::Image(RenderImageParams {
        image_id: stream,
        frame_index: tile_index,
    })
}

impl Window {
    /// The tile frame `frame_index` of `data`, an image of the stream `life` is of, is drawn
    /// from: uploaded over the stream's older pixels the first time it is drawn.
    pub(super) fn stream_tile(
        &mut self,
        life: &Arc<StreamLife>,
        data: &RenderImage,
        frame_index: usize,
    ) -> Result<AtlasTile> {
        let tiles = self.image_streams.entry(life.stream).or_default();
        tiles.life = Arc::downgrade(life);
        let index = tile_index(frame_index, tiles.take_slot(data.id));
        let key = stream_key(life.stream, index);
        let size = data.size(frame_index);
        let bytes = data
            .as_bytes(frame_index)
            .expect("It's the caller's job to pass a valid frame index");
        if tiles.uploaded.get(&index) == Some(&data.id) {
            return self
                .sprite_atlas
                .get_or_insert_with(key, &mut || Ok(Some((size, Cow::Borrowed(bytes)))))?
                .context("the atlas inserted no tile for the pixels given");
        }
        let tile = self.sprite_atlas.replace(key, size, bytes)?;
        tiles.uploaded.insert(index, data.id);
        Ok(tile)
    }

    /// Frees the slot of `data`, an image of a stream, for the stream's next image. Its tile stays
    /// until the stream ends.
    pub(super) fn forget_stream_image(&mut self, data: &RenderImage) {
        let Some(tiles) = data
            .stream_id()
            .and_then(|stream| self.image_streams.get_mut(&stream))
        else {
            return;
        };
        for slot in &mut tiles.slots {
            if *slot == Some(data.id) {
                *slot = None;
            }
        }
    }

    /// Removes from the atlas the tiles of every stream no image of which is alive any more.
    pub(super) fn release_ended_image_streams(&mut self) {
        let atlas = &self.sprite_atlas;
        self.image_streams.retain(|&stream, tiles| {
            let is_alive = tiles.life.strong_count() > 0;
            if !is_alive {
                for &index in tiles.uploaded.keys() {
                    atlas.remove(&stream_key(stream, index));
                }
            }
            is_alive
        });
    }

    /// Whether every frame of `data`, an image of the stream `stream`, is in the atlas.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn has_stream_image(&self, stream: ImageId, data: &RenderImage) -> bool {
        let Some(tiles) = self.image_streams.get(&stream) else {
            return false;
        };
        let Some(slot) = tiles.find_slot(data.id) else {
            return false;
        };
        data.frame_count() > 0
            && (0..data.frame_count()).all(|frame_index| {
                let index = tile_index(frame_index, slot);
                tiles.uploaded.get(&index) == Some(&data.id)
                    && self.sprite_atlas.contains(&stream_key(stream, index))
            })
    }

    /// Returns how many tiles the atlas holds for the [`crate::ImageStream`] whose ID is
    /// `stream`: two at most per frame while it is drawn, none once it ended.
    #[cfg(any(test, feature = "test-support"))]
    pub fn count_image_stream_tiles(&self, stream: ImageId) -> usize {
        self.image_streams.get(&stream).map_or(0, |tiles| {
            tiles
                .uploaded
                .keys()
                .filter(|&&index| self.sprite_atlas.contains(&stream_key(stream, index)))
                .count()
        })
    }
}

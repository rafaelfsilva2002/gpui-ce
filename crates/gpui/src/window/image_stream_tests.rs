//! Tests for drawing the images of an `ImageStream` into the stream's tiles.

use super::*;
use crate::{
    AtlasKey, ImageSource, ImageStream, Styled, TestAppContext, VisualTestContext, img, point,
};
use image::{Frame, ImageBuffer, Rgba};

fn frame_of(stream: &ImageStream, width: u32) -> Arc<RenderImage> {
    let pixels = ImageBuffer::from_pixel(width, 2, Rgba([0, 0, 255, 255]));
    Arc::new(RenderImage::new_in_stream([Frame::new(pixels)], stream))
}

fn draw_image(window: &mut VisualTestContext, image: &Arc<RenderImage>) -> AtlasTile {
    window.draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
        img(ImageSource::Render(image.clone()))
            .size_full()
            .into_any_element()
    });
    window.update(|window, _| {
        window
            .rendered_frame
            .scene
            .polychrome_sprites
            .last()
            .expect("the image should paint a sprite")
            .tile
    })
}

fn own_key(image: &RenderImage) -> AtlasKey {
    RenderImageParams {
        image_id: image.id,
        frame_index: 0,
    }
    .into()
}

#[gpui::test]
fn a_stream_draws_its_images_into_two_tiles_taken_in_turn(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    let stream = ImageStream::new();
    let mut shown: Option<Arc<RenderImage>> = None;
    for drawn in 1..=5 {
        let image = frame_of(&stream, 4);
        assert_eq!(image.stream_id(), Some(stream.id()));
        draw_image(window, &image);
        window.update(|window, cx| {
            assert!(window.has_image_atlas_entry(&image), "image {drawn}");
            assert!(!window.sprite_atlas.contains(&own_key(&image)));
            assert_eq!(window.count_image_stream_tiles(stream.id()), drawn.min(2));
            if let Some(before) = shown.take() {
                cx.drop_image(before.clone(), Some(window));
                assert!(!window.has_image_atlas_entry(&before));
            }
        });
        shown = Some(image);
    }
}

#[gpui::test]
fn an_image_drawn_again_is_not_uploaded_again(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    let stream = ImageStream::new();
    let image = frame_of(&stream, 4);
    let first = draw_image(window, &image);
    assert_eq!(draw_image(window, &image), first);
}

#[gpui::test]
fn a_stream_whose_images_are_all_dropped_leaves_the_atlas(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    let stream = ImageStream::new();
    let (first, second) = (frame_of(&stream, 4), frame_of(&stream, 8));
    draw_image(window, &first);
    draw_image(window, &second);
    window.update(|window, cx| {
        cx.drop_image(first, Some(window));
        assert_eq!(window.count_image_stream_tiles(stream.id()), 2);
        cx.drop_image(second, Some(window));
        assert_eq!(window.count_image_stream_tiles(stream.id()), 0);
    });

    let again = frame_of(&stream, 4);
    draw_image(window, &again);
    window.update(|window, _| {
        assert!(window.has_image_atlas_entry(&again));
        assert_eq!(window.count_image_stream_tiles(stream.id()), 1);
    });
}

#[gpui::test]
fn images_of_no_stream_keep_a_tile_of_their_own(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    let image = Arc::new(RenderImage::new([Frame::new(ImageBuffer::from_pixel(
        4,
        2,
        Rgba([0, 0, 255, 255]),
    ))]));
    draw_image(window, &image);
    window.update(|window, cx| {
        assert!(window.sprite_atlas.contains(&own_key(&image)));
        cx.drop_image(image.clone(), Some(window));
        assert!(!window.sprite_atlas.contains(&own_key(&image)));
    });
}

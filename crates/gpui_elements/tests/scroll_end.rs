//! A region kept at its end (`ScrollHandle::set_end_anchor`): while it shows its end, the end
//! stays in view on the very layout where what it holds grows; moved away, or scrolled to an
//! item on that layout, it goes where it was sent.

use gpui::prelude::*;
use gpui::{
    Context, EndAnchor, Entity, Pixels, Render, ScrollHandle, TestAppContext, VisualTestContext,
    Window, WindowBounds, WindowOptions, div, point, px, size,
};

const ROW_HEIGHT: f32 = 20.;
const REGION_HEIGHT: f32 = 100.;

struct Rows {
    scroll: ScrollHandle,
    count: usize,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = (0..self.count).map(|_| div().flex_none().h(px(ROW_HEIGHT)).w_full());
        div().size_full().child(
            div()
                .id("region")
                .flex()
                .flex_col()
                .h(px(REGION_HEIGHT))
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows),
        )
    }
}

/// A window of one region of `count` rows, anchored as `anchor` says, laid out once.
fn open(anchor: Option<EndAnchor>, count: usize) -> (VisualTestContext, Entity<Rows>) {
    let cx = TestAppContext::single();
    let scroll = ScrollHandle::new();
    scroll.set_end_anchor(anchor);
    let bounds = gpui::Bounds::new(point(px(0.), px(0.)), size(px(200.), px(400.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    let mut view = None;
    let window = cx
        .update(|cx| {
            cx.open_window(options, |_, cx| {
                let rows = cx.new(|_| Rows { scroll, count });
                view = Some(rows.clone());
                rows
            })
        })
        .unwrap();
    let cx = VisualTestContext::from_window(window.into(), &cx);
    cx.run_until_parked();
    (cx, view.unwrap())
}

/// Sets the rows to `count` and lays the window out once.
fn set_count(cx: &mut VisualTestContext, view: &Entity<Rows>, count: usize) {
    cx.update(|_, cx| {
        view.update(cx, |rows, cx| {
            rows.count = count;
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// How far the region stands from its end, and how far it can go.
fn from_end(cx: &mut VisualTestContext, view: &Entity<Rows>) -> (Pixels, Pixels) {
    let scroll = cx.update(|_, cx| view.read(cx).scroll.clone());
    let max = scroll.max_offset().y;
    (max + scroll.offset().y, max)
}

fn anchored() -> Option<EndAnchor> {
    Some(EndAnchor::default())
}

#[test]
fn a_region_at_its_end_keeps_it_in_view_as_it_grows() {
    let (mut cx, view) = open(anchored(), 10);
    let scroll = cx.update(|_, cx| view.read(cx).scroll.clone());
    scroll.scroll_to_bottom();
    set_count(&mut cx, &view, 10);
    assert_eq!(from_end(&mut cx, &view), (px(0.), px(100.)));
    set_count(&mut cx, &view, 13);
    assert_eq!(from_end(&mut cx, &view), (px(0.), px(160.)));
}

#[test]
fn without_an_anchor_a_region_at_its_end_is_left_where_it_was() {
    let (mut cx, view) = open(None, 10);
    let scroll = cx.update(|_, cx| view.read(cx).scroll.clone());
    scroll.scroll_to_bottom();
    set_count(&mut cx, &view, 10);
    set_count(&mut cx, &view, 13);
    assert_eq!(from_end(&mut cx, &view), (px(60.), px(160.)));
}

#[test]
fn a_region_half_a_pixel_short_of_its_end_is_brought_to_it_as_it_grows() {
    let (mut cx, view) = open(anchored(), 10);
    let scroll = cx.update(|_, cx| view.read(cx).scroll.clone());
    scroll.set_offset(point(px(0.), px(-99.6)));
    set_count(&mut cx, &view, 10);
    set_count(&mut cx, &view, 13);
    assert_eq!(from_end(&mut cx, &view), (px(0.), px(160.)));
}

#[test]
fn a_region_moved_a_fraction_off_its_end_stays_there() {
    let (mut cx, view) = open(anchored(), 10);
    let scroll = cx.update(|_, cx| view.read(cx).scroll.clone());
    scroll.scroll_to_bottom();
    set_count(&mut cx, &view, 10);
    scroll.set_offset(point(px(0.), px(-99.7)));
    set_count(&mut cx, &view, 10);
    set_count(&mut cx, &view, 10);
    let (left, max) = from_end(&mut cx, &view);
    assert!((left - px(0.3)).abs() < px(0.001), "{left:?}");
    assert_eq!(max, px(100.));
}

#[test]
fn a_region_away_from_its_end_stays_where_it_is_as_it_grows() {
    let (mut cx, view) = open(anchored(), 10);
    set_count(&mut cx, &view, 13);
    assert_eq!(from_end(&mut cx, &view), (px(160.), px(160.)));
}

#[test]
fn an_item_scrolled_to_wins_over_the_end_on_the_same_layout() {
    let (mut cx, view) = open(anchored(), 10);
    let scroll = cx.update(|_, cx| view.read(cx).scroll.clone());
    scroll.scroll_to_bottom();
    set_count(&mut cx, &view, 10);
    scroll.scroll_to_top_of_item(2);
    set_count(&mut cx, &view, 13);
    assert_eq!(scroll.offset().y, px(-2. * ROW_HEIGHT));
}

#[test]
fn content_that_fits_counts_as_at_its_end_only_when_asked() {
    let keeps = Some(EndAnchor {
        keeps_content_that_fits: true,
    });
    for (anchor, expected) in [(keeps, px(0.)), (anchored(), px(60.))] {
        let (mut cx, view) = open(anchor, 3);
        set_count(&mut cx, &view, 8);
        assert_eq!(from_end(&mut cx, &view), (expected, px(60.)), "{anchor:?}");
    }
}

#[test]
fn a_region_kept_for_content_that_fits_opens_at_its_end() {
    let keeps = Some(EndAnchor {
        keeps_content_that_fits: true,
    });
    for (anchor, expected) in [(keeps, px(0.)), (anchored(), px(100.))] {
        let (mut cx, view) = open(anchor, 10);
        assert_eq!(from_end(&mut cx, &view), (expected, px(100.)), "{anchor:?}");
    }
}

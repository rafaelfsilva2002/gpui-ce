//! A wheel that turns by lines moves a list by the same distance as a scrolling div: the line
//! of the text they inherit.

use gpui::prelude::*;
use gpui::{
    Context, ListAlignment, ListState, Modifiers, Pixels, Render, ScrollDelta, ScrollHandle,
    ScrollWheelEvent, TestAppContext, VisualTestContext, Window, WindowOptions, div, list, point,
    px,
};

const ROW_HEIGHT: f32 = 30.;
const ROW_COUNT: usize = 50;

struct Side {
    list: ListState,
    scroll: ScrollHandle,
}

impl Render for Side {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = || div().h(px(ROW_HEIGHT)).w_full();
        div()
            .flex()
            .size_full()
            .line_height(px(17.))
            .child(
                list(self.list.clone(), move |_, _, _| row().into_any_element())
                    .w(px(100.))
                    .h(px(200.)),
            )
            .child(
                div()
                    .id("region")
                    .flex()
                    .flex_col()
                    .w(px(100.))
                    .h(px(200.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children((0..ROW_COUNT).map(|_| row().flex_none())),
            )
    }
}

fn turn_one_line(cx: &mut VisualTestContext, left: f32) {
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(left), px(100.)),
        delta: ScrollDelta::Lines(point(0., -1.)),
        modifiers: Modifiers::none(),
        ..ScrollWheelEvent::default()
    });
}

#[test]
fn one_line_of_the_wheel_moves_a_list_and_a_scrolling_div_alike() {
    let cx = TestAppContext::single();
    let list = ListState::new(ROW_COUNT, ListAlignment::Top, px(100.));
    let scroll = ScrollHandle::new();
    let (list_seen, scroll_seen) = (list.clone(), scroll.clone());
    let window = cx
        .update(|cx| {
            cx.open_window(WindowOptions::default(), move |_, cx| {
                cx.new(|_| Side { list, scroll })
            })
        })
        .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &cx);
    cx.run_until_parked();
    turn_one_line(&mut cx, 50.);
    turn_one_line(&mut cx, 150.);
    let listed: Pixels = list_seen.scroll_px_offset_for_scrollbar().y;
    let scrolled = scroll_seen.offset().y;
    assert_eq!(scrolled, px(-17.));
    assert_eq!(listed, scrolled);
}

//! What each frame request presents: frames not redrawn for a moment after fast input, so that
//! a display that slows down between frames does not, unless the display is known to refresh
//! at a fixed rate; and, when the window asks for it, a frame drawn once more before it is
//! shown when the work its drawing deferred changed it.

use gpui::prelude::*;
use gpui::{
    Context, Modifiers, MouseMoveEvent, Render, TestAppContext, VisualTestContext, Window,
    WindowOptions, div, point, px,
};

struct Pointer;

impl Render for Pointer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_mouse_move(cx.listener(|_, _: &MouseMoveEvent, _, cx| cx.notify()))
    }
}

/// Frames presented over two frame requests after six pointer moves that each redraw the
/// window, as fast as a 60 Hz mouse sends them.
fn re_presents_after_fast_input(has_variable_refresh_rate: Option<bool>) -> usize {
    let cx = &mut TestAppContext::single();
    let window = cx
        .update(|cx| cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| Pointer)))
        .unwrap();
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let display = cx.update(|window, cx| window.display(cx).unwrap().id());
    cx.simulate_display_variable_refresh_rate(display, has_variable_refresh_rate);
    cx.simulate_frame_request();
    for step in 0..6 {
        cx.simulate_mouse_move(
            point(px(10. + step as f32), px(10.)),
            None,
            Modifiers::none(),
        );
    }
    cx.simulate_frame_request();
    let presented = cx.presented_frame_count();
    cx.simulate_frame_request();
    cx.simulate_frame_request();
    cx.presented_frame_count() - presented
}

#[test]
fn presentation_is_sustained_after_fast_input_on_a_display_that_changes_its_rate() {
    assert_eq!(re_presents_after_fast_input(Some(true)), 2);
}

#[test]
fn presentation_is_sustained_after_fast_input_on_a_display_not_known() {
    assert_eq!(re_presents_after_fast_input(None), 2);
}

#[test]
fn a_display_with_a_fixed_rate_is_spared_the_re_presents_after_fast_input() {
    assert_eq!(re_presents_after_fast_input(Some(false)), 0);
}

/// One square until the work its first drawing defers adds a second.
#[derive(Default)]
struct Corrected {
    is_corrected: bool,
}

impl Render for Corrected {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_corrected {
            let this = cx.entity();
            window.defer(cx, move |_, cx| {
                this.update(cx, |this, cx| {
                    this.is_corrected = true;
                    cx.notify();
                });
            });
        }
        let square = || div().size(px(10.)).bg(gpui::red());
        div()
            .child(square())
            .children(self.is_corrected.then(square))
    }
}

/// The squares of the frame presented after the view goes back to one square, with the window
/// drawing once more or not.
fn presented_squares_after_a_reset(redraw_before_present: bool) -> Option<usize> {
    let cx = &mut TestAppContext::single();
    cx.draw_only_on_frame_requests();
    let mut view = None;
    let window = cx
        .update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                window.set_redraw_before_present(redraw_before_present);
                let corrected = cx.new(|_| Corrected::default());
                view = Some(corrected.clone());
                corrected
            })
        })
        .unwrap();
    let view = view.unwrap();
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    cx.simulate_frame_request();
    cx.simulate_frame_request();
    assert_eq!(cx.last_presented_quad_count(), Some(2));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.is_corrected = false;
            cx.notify();
        })
    });
    let presented = cx.presented_frame_count();
    cx.simulate_frame_request();
    assert_eq!(cx.presented_frame_count(), presented + 1);
    cx.last_presented_quad_count()
}

#[test]
fn a_frame_its_deferred_work_corrects_is_drawn_again_before_it_is_shown() {
    assert_eq!(presented_squares_after_a_reset(true), Some(2));
}

#[test]
fn without_asking_a_frame_its_deferred_work_corrects_is_shown_as_drawn() {
    assert_eq!(presented_squares_after_a_reset(false), Some(1));
}

/// Defers a change to itself at every drawing, so that it never settles.
#[derive(Default)]
struct Restless {
    renders: usize,
}

impl Render for Restless {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let this = cx.entity();
        window.defer(cx, move |_, cx| this.update(cx, |_, cx| cx.notify()));
        div().size(px(10.))
    }
}

#[test]
fn a_frame_is_drawn_again_before_it_is_shown_once_at_most() {
    let cx = &mut TestAppContext::single();
    cx.draw_only_on_frame_requests();
    let mut view = None;
    let window = cx
        .update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                window.set_redraw_before_present(true);
                let restless = cx.new(|_| Restless::default());
                view = Some(restless.clone());
                restless
            })
        })
        .unwrap();
    let view = view.unwrap();
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    cx.simulate_frame_request();
    let renders = cx.update(|_, cx| view.read(cx).renders);
    let presented = cx.presented_frame_count();
    cx.simulate_frame_request();
    assert_eq!(cx.update(|_, cx| view.read(cx).renders), renders + 2);
    assert_eq!(cx.presented_frame_count(), presented + 1);
}

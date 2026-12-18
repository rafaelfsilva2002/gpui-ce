//! Hover follows the pointer the person sees: a key that types or runs an action hides the
//! pointer until it moves, and hover with it; a key that leaves the pointer on screen leaves
//! hover as it was.

use gpui::prelude::*;
use gpui::{
    Context, CursorHideMode, Modifiers, Render, TestAppContext, VisualTestContext, Window,
    WindowOptions, div, point, px,
};

struct Lit;

impl Render for Lit {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("lit")
            .size_full()
            .hover(|style| style.bg(gpui::red()))
    }
}

fn open(mode: CursorHideMode) -> VisualTestContext {
    let cx = TestAppContext::single();
    cx.update(|cx| cx.set_cursor_hide_mode(mode));
    let window = cx
        .update(|cx| cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| Lit)))
        .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &cx);
    cx.simulate_frame_request();
    cx
}

/// Moves the pointer onto the element, a little further each time.
fn move_onto(cx: &mut VisualTestContext, step: f32) {
    cx.simulate_mouse_move(point(px(10. + step), px(10.)), None, Modifiers::none());
}

/// Whether the frame shown now lights the element: its one quad is its hover background.
fn is_lit(cx: &mut VisualTestContext) -> bool {
    cx.simulate_frame_request();
    cx.last_presented_quad_count() == Some(1)
}

#[test]
fn a_key_that_leaves_the_pointer_on_screen_leaves_hover_as_it_was() {
    let mut cx = open(CursorHideMode::OnTypingAndAction);
    move_onto(&mut cx, 0.);
    assert!(is_lit(&mut cx));
    cx.simulate_keystrokes("f5");
    assert!(is_lit(&mut cx), "a key that types nothing hid hover");
}

#[test]
fn typing_hides_hover_with_the_pointer_until_the_pointer_moves() {
    let mut cx = open(CursorHideMode::OnTypingAndAction);
    move_onto(&mut cx, 0.);
    assert!(is_lit(&mut cx));
    cx.simulate_keystrokes("a");
    assert!(!is_lit(&mut cx), "typing left hover on");
    move_onto(&mut cx, 1.);
    assert!(is_lit(&mut cx), "the pointer moved and hover stayed off");
}

#[test]
fn typing_where_the_pointer_is_never_hidden_leaves_hover_on() {
    let mut cx = open(CursorHideMode::Never);
    move_onto(&mut cx, 0.);
    assert!(is_lit(&mut cx));
    cx.simulate_keystrokes("a");
    assert!(is_lit(&mut cx), "typing hid hover though it hid no pointer");
}

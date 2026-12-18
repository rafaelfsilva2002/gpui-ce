//! The test platform's inline layout, which app tests hit test through an `InlineTextHandle`:
//! a box takes room in the row, so the carets of the letters after it are after it too.

use gpui::prelude::*;
use gpui::{INLINE_BOX_CHARACTER, InlineTextHandle, TestAppContext, div, point, px, size};

#[test]
fn a_letter_after_a_box_has_its_caret_past_the_box() {
    let mut cx = TestAppContext::single();
    let window = cx.add_empty_window();
    let handle = InlineTextHandle::new();
    let tracked = handle.clone();
    window.draw(
        point(px(0.), px(0.)),
        size(px(400.), px(100.)),
        move |_, _| {
            div()
                .block()
                .w(px(400.))
                .track_inline_text(&tracked)
                .child("ab")
                .child(div().inline_flex().size(px(30.)))
                .child("cd")
                .into_any_element()
        },
    );

    assert_eq!(handle.text(), format!("ab{INLINE_BOX_CHARACTER}cd"));
    let boxed = handle.bounds_for_range(2..5)[0];
    let after = handle.bounds_for_range(5..6)[0];
    assert_eq!(boxed.size.width, px(30.));
    assert!(after.left() >= boxed.right(), "{after:?} {boxed:?}");
    let row = after.center().y;
    assert_eq!(
        handle.caret_for_position(point(after.right() - px(0.5), row)),
        Some(6)
    );
    assert_eq!(
        handle.caret_for_position(point(px(399.), row)),
        Some(handle.len())
    );
}

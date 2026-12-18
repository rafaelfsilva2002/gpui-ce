//! Tests for drawing that takes no input (`Window::with_inert`).

use super::*;
use crate::{
    Context, Element, FocusHandle, InspectorElementId, InteractiveElement, Modifiers,
    MouseButton, ParentElement, Render, Styled, TestAppContext, deferred, div, px,
};

/// Draws its child with no input, laid out as usual.
struct Inert(AnyElement);

impl Element for Inert {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_inert(|window| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_inert(|window| self.0.paint(window, cx));
    }
}

impl IntoElement for Inert {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// A square that counts presses, under an inert square that counts its own presses, inside
/// and out, drawn in place or deferred, and an inert tab stop after a live one.
struct Layers {
    under: Rc<Cell<usize>>,
    over: Rc<Cell<usize>>,
    is_deferred: bool,
    live: FocusHandle,
    dead: FocusHandle,
}

impl Render for Layers {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (under, over, out) = (self.under.clone(), self.over.clone(), self.over.clone());
        let top = div()
            .absolute()
            .size(px(100.))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, _, _| over.set(over.get() + 1))
            .on_mouse_down_out(move |_, _, _| out.set(out.get() + 1))
            .child(div().track_focus(&self.dead.clone().tab_index(1).tab_stop(true)));
        let top = if self.is_deferred {
            deferred(top).into_any_element()
        } else {
            top.into_any_element()
        };
        div()
            .relative()
            .size(px(100.))
            .child(
                div()
                    .size(px(100.))
                    .track_focus(&self.live.clone().tab_index(0).tab_stop(true))
                    .on_mouse_down(MouseButton::Left, move |_, _, _| under.set(under.get() + 1)),
            )
            .child(Inert(top))
    }
}

fn press_through(is_deferred: bool, cx: &mut TestAppContext) -> (usize, usize) {
    let (under, over) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (view, cx) = cx.add_window_view({
        let (under, over) = (under.clone(), over.clone());
        move |_, cx| Layers {
            under,
            over,
            is_deferred,
            live: cx.focus_handle(),
            dead: cx.focus_handle(),
        }
    });
    cx.simulate_mouse_down(point(px(50.), px(50.)), MouseButton::Left, Modifiers::none());
    let walked = view.update_in(cx, |layers, window, cx| {
        window.focus_next(cx);
        let first = layers.live.is_focused(window);
        window.focus_next(cx);
        first && layers.live.is_focused(window) && !layers.dead.is_focused(window)
    });
    assert!(walked, "Tab reached what is drawn inert");
    (under.get(), over.get())
}

#[gpui::test]
fn a_press_passes_through_what_is_drawn_inert(cx: &mut TestAppContext) {
    assert_eq!(press_through(false, cx), (1, 0));
}

#[gpui::test]
fn what_is_deferred_from_inert_drawing_stays_inert(cx: &mut TestAppContext) {
    assert_eq!(press_through(true, cx), (1, 0));
}

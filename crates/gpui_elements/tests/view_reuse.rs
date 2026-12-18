//! A cached view is drawn again only when what it read changed: a list's own layout, focus
//! moving between elements it did not ask about, the keyboard taking over from the pointer
//! when it did not read which one was last, or the pointer leaving the window when it did not
//! ask about that, leave it as it was drawn. What a view's deferred elements read counts as
//! read by the view.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyView, Context, Entity, FocusHandle, ListAlignment, ListState, Render, StyleRefinement,
    TestAppContext, VisualTestContext, Window, WindowOptions, canvas, deferred, div, list, px,
};

/// What a view reads while it renders.
#[derive(Clone, Copy)]
enum Reads {
    Nothing,
    /// Whether its own element is focused.
    Focus,
    /// Whether the last input came from the keyboard.
    Modality,
    /// Whether the pointer is over the window.
    WindowHover,
    /// A list of rows.
    List,
    /// Whether its own element is focused, asked by a deferred element while it paints.
    DeferredFocus,
}

struct Probe {
    reads: Reads,
    focus: FocusHandle,
    list: ListState,
    renders: Rc<Cell<usize>>,
    focused: Rc<Cell<bool>>,
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let tile = div().h(px(20.)).w_full().track_focus(&self.focus);
        match self.reads {
            Reads::Nothing => tile.into_any_element(),
            Reads::Focus => {
                let focused = self.focus.is_focused(window);
                self.focused.set(focused);
                tile.when(focused, |tile| tile.bg(gpui::red()))
                    .into_any_element()
            }
            Reads::Modality => tile
                .when(window.last_input_was_keyboard(), |tile| {
                    tile.bg(gpui::red())
                })
                .into_any_element(),
            Reads::WindowHover => tile
                .when(window.is_window_hovered(), |tile| tile.bg(gpui::red()))
                .into_any_element(),
            Reads::List => list(self.list.clone(), |_, _, _| {
                div().h(px(20.)).w_full().into_any()
            })
            .w_full()
            .h(px(100.))
            .into_any_element(),
            Reads::DeferredFocus => {
                let (focus, focused) = (self.focus.clone(), self.focused.clone());
                div()
                    .h(px(20.))
                    .w_full()
                    .child(deferred(
                        div().size_full().track_focus(&self.focus).child(
                            canvas(
                                |_, _, _| {},
                                move |_, (), window, _| {
                                    focused.set(focus.is_focused(window));
                                },
                            )
                            .size_full(),
                        ),
                    ))
                    .into_any_element()
            }
        }
    }
}

/// A view that holds others, kept as it was drawn unless they change.
struct Holder {
    children: Vec<AnyView>,
}

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(
            self.children
                .iter()
                .map(|child| child.clone().cached(StyleRefinement::default().w_full())),
        )
    }
}

struct Counted {
    view: Entity<Probe>,
    renders: Rc<Cell<usize>>,
    focused: Rc<Cell<bool>>,
}

impl Counted {
    fn renders(&self) -> usize {
        self.renders.get()
    }
}

fn probe(cx: &mut gpui::App, reads: Reads) -> Counted {
    let renders = Rc::new(Cell::new(0));
    let focused = Rc::new(Cell::new(false));
    let view = cx.new(|cx| Probe {
        reads,
        focus: cx.focus_handle(),
        list: ListState::new(20, ListAlignment::Top, px(0.)),
        renders: renders.clone(),
        focused: focused.clone(),
    });
    Counted {
        view,
        renders,
        focused,
    }
}

/// A window whose root holds `inner` inside a holder of its own, then `beside` next to it.
fn open(inner: &[Reads], beside: &[Reads]) -> (VisualTestContext, Vec<Counted>, Vec<Counted>) {
    let cx = TestAppContext::single();
    let mut inner_probes = Vec::new();
    let mut beside_probes = Vec::new();
    let window = cx
        .update(|cx| {
            cx.open_window(WindowOptions::default(), |_, cx| {
                inner_probes = inner.iter().map(|reads| probe(cx, *reads)).collect();
                beside_probes = beside.iter().map(|reads| probe(cx, *reads)).collect();
                let held = cx.new(|_| Holder {
                    children: inner_probes
                        .iter()
                        .map(|probe| probe.view.clone().into())
                        .collect(),
                });
                let mut children: Vec<AnyView> = vec![held.into()];
                children.extend(
                    beside_probes
                        .iter()
                        .map(|probe| AnyView::from(probe.view.clone())),
                );
                cx.new(|_| Holder { children })
            })
        })
        .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &cx);
    settle(&mut cx);
    (cx, inner_probes, beside_probes)
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.simulate_frame_request();
    cx.run_until_parked();
}

fn focus(cx: &mut VisualTestContext, probe: &Counted) {
    let handle = cx.update(|_, cx| probe.view.read(cx).focus.clone());
    cx.update(|window, cx| window.focus(&handle, cx));
    settle(cx);
}

fn redraw(cx: &mut VisualTestContext, probe: &Counted) {
    cx.update(|_, cx| probe.view.update(cx, |_, cx| cx.notify()));
    settle(cx);
}

#[test]
fn a_list_is_kept_as_drawn_while_a_view_beside_it_draws_again() {
    let (mut cx, inner, beside) = open(&[Reads::List], &[Reads::Nothing]);
    for _ in 0..3 {
        redraw(&mut cx, &beside[0]);
    }
    assert_eq!(beside[0].renders(), 4);
    assert_eq!(
        inner[0].renders(),
        1,
        "the list's own layout made its view render again"
    );
}

#[test]
fn moving_focus_draws_again_only_the_views_that_asked_about_it() {
    let (mut cx, inner, beside) = open(
        &[Reads::Focus, Reads::Focus],
        &[Reads::Nothing, Reads::Focus],
    );
    let [first, second] = &inner[..] else {
        unreachable!()
    };
    let [plain, far] = &beside[..] else {
        unreachable!()
    };
    let redraw_beside_first = |cx: &mut VisualTestContext| redraw(cx, plain);
    // A frame where the holder of the focused pair is kept, so the pair's questions have to be
    // carried by the views around it.
    redraw_beside_first(&mut cx);

    focus(&mut cx, first);
    assert!(
        first.focused.get(),
        "the focused element was not drawn as focused"
    );
    assert_eq!(
        (
            first.renders(),
            second.renders(),
            plain.renders(),
            far.renders()
        ),
        (2, 1, 2, 1)
    );

    focus(&mut cx, second);
    assert!(!first.focused.get() && second.focused.get());
    assert_eq!(
        (
            first.renders(),
            second.renders(),
            plain.renders(),
            far.renders()
        ),
        (3, 2, 2, 1)
    );

    focus(&mut cx, far);
    assert!(!second.focused.get() && far.focused.get());
    assert_eq!(
        (
            first.renders(),
            second.renders(),
            plain.renders(),
            far.renders()
        ),
        (3, 3, 2, 2)
    );

    cx.update(|window, cx| window.blur(cx));
    settle(&mut cx);
    assert!(!far.focused.get());
    assert_eq!(
        (
            first.renders(),
            second.renders(),
            plain.renders(),
            far.renders()
        ),
        (3, 3, 2, 3)
    );
}

#[test]
fn the_keyboard_taking_over_draws_again_only_the_views_that_read_it() {
    let (mut cx, inner, beside) = open(&[Reads::Modality], &[Reads::Nothing]);
    redraw(&mut cx, &beside[0]);
    cx.simulate_keystrokes("a");
    settle(&mut cx);
    assert!(
        inner[0].renders() > 1,
        "the view that reads it was not drawn again"
    );
    assert_eq!(
        beside[0].renders(),
        2,
        "a view that does not read it was drawn again"
    );
    let drawn = inner[0].renders();
    settle(&mut cx);
    assert_eq!(inner[0].renders(), drawn);
}

#[test]
fn the_pointer_leaving_the_window_draws_again_only_the_views_that_read_it() {
    let (mut cx, inner, beside) = open(&[Reads::WindowHover], &[Reads::Nothing]);
    redraw(&mut cx, &beside[0]);
    cx.simulate_hover_status_change(true);
    settle(&mut cx);
    let hovered = cx.update(|window, _| window.is_window_hovered());
    let drawn = (inner[0].renders(), beside[0].renders());
    cx.simulate_hover_status_change(false);
    settle(&mut cx);
    let changed = hovered != cx.update(|window, _| window.is_window_hovered());
    assert_eq!(
        (inner[0].renders(), beside[0].renders()),
        (drawn.0 + usize::from(changed), drawn.1),
        "only a view whose answer changed may be drawn again"
    );
    assert_eq!(drawn.1, 2, "a view that does not read it was drawn again");
}

#[test]
fn moving_focus_draws_again_a_view_whose_deferred_element_asked_about_it() {
    let (mut cx, inner, beside) = open(&[Reads::DeferredFocus], &[Reads::Nothing, Reads::Nothing]);
    let asking = &inner[0];
    let [plain, elsewhere] = &beside[..] else {
        unreachable!()
    };
    redraw(&mut cx, plain);

    focus(&mut cx, asking);
    assert!(
        asking.focused.get(),
        "the deferred element painted the focus it had before"
    );
    focus(&mut cx, elsewhere);
    assert!(
        !asking.focused.get(),
        "the deferred element painted the focus it had before"
    );
    assert_eq!(asking.renders(), 3);
    assert_eq!(
        plain.renders(),
        2,
        "a view that does not read it was drawn again"
    );
}

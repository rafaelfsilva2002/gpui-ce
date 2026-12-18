//! The paragraphs a block div lays out from inline children, hit tested and highlighted through
//! an `InlineTextHandle`, with real Parley shaping of fonts macOS ships: a caret under a point,
//! the word under a point, a box counted as one character, rows that wrap, and a highlight
//! painted under the glyphs of a range.
#![cfg(target_os = "macos")]

use gpui::prelude::*;
use gpui::{
    Bounds, HeadlessAppContext, Hsla, INLINE_BOX_CHARACTER, InlineTextHandle, PlatformTextSystem,
    Point, TextSelectionKind, Window, WindowHandle, div, hsla, point, px, size,
};
use gpui_parley::{ParleyTextSystem, SystemFonts};
use std::{borrow::Cow, ops::Range, sync::Arc};

const FAMILY: &str = "Arial";
const FONT_FILE: &str = "/System/Library/Fonts/Supplemental/Arial.ttf";
const HIGHLIGHT: Hsla = hsla(0.6, 0.5, 0.4, 0.5);
const BOX_SIDE: f32 = 18.;
const LEFT: f32 = 10.;
const TOP: f32 = 20.;

const BEFORE: &str = "hello ";
const AFTER: &str = " world and many more words that wrap onto rows below";

struct Paragraph {
    handle: InlineTextHandle,
    highlight: Option<Range<usize>>,
    is_flex: bool,
    is_split: bool,
}

impl Render for Paragraph {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let text = div()
            .w(px(200.))
            .font_family(FAMILY)
            .text_size(px(16.))
            .line_height(px(24.))
            .track_inline_text(&self.handle);
        let text = if self.is_flex {
            text.flex()
        } else {
            text.block()
        };
        let text = if self.is_split {
            text.child("one").child(div().h(px(30.))).child("two")
        } else {
            text.child(BEFORE)
                .child(div().inline_flex().size(px(BOX_SIDE)))
                .child(AFTER)
        };
        let text = match self.highlight.clone() {
            Some(range) => text.inline_text_highlight(range, HIGHLIGHT),
            None => text,
        };
        div().pl(px(LEFT)).pt(px(TOP)).child(text)
    }
}

struct Opened {
    handle: InlineTextHandle,
    window: WindowHandle<Paragraph>,
    cx: HeadlessAppContext,
}

fn open(change: impl FnOnce(&mut Paragraph)) -> Opened {
    let fonts = ParleyTextSystem::new_with_system_font(SystemFonts::Skip, FAMILY);
    fonts
        .add_fonts(vec![Cow::Owned(std::fs::read(FONT_FILE).unwrap())])
        .unwrap();
    let mut cx = HeadlessAppContext::new(Arc::new(fonts));
    let handle = InlineTextHandle::new();
    let mut paragraph = Paragraph {
        handle: handle.clone(),
        highlight: None,
        is_flex: false,
        is_split: false,
    };
    change(&mut paragraph);
    let window = cx
        .open_window(size(px(400.), px(400.)), |window, cx| {
            window.set_scale_factor(1.);
            cx.new(|_| paragraph)
        })
        .unwrap();
    cx.run_until_parked();
    Opened { handle, window, cx }
}

fn highlight_quads(opened: &mut Opened) -> Vec<Bounds<f32>> {
    let quads = opened
        .cx
        .solid_quad_bounds(opened.window.into(), HIGHLIGHT)
        .unwrap();
    quads
        .into_iter()
        .map(|bounds| bounds.map(|value| value.as_f32()))
        .collect()
}

fn union(all: &[Bounds<f32>]) -> Bounds<f32> {
    all.iter()
        .copied()
        .reduce(|left, right| left.union(&right))
        .unwrap()
}

/// Whether `painted` is `wanted` once snapped to whole pixels, as quads are painted.
fn is_snapped_from(painted: Bounds<f32>, wanted: Bounds<f32>) -> bool {
    let near = |left: f32, right: f32| (left - right).abs() <= 1.;
    near(painted.origin.x, wanted.origin.x)
        && near(painted.origin.y, wanted.origin.y)
        && near(painted.size.width, wanted.size.width)
        && near(painted.size.height, wanted.size.height)
}

fn box_range() -> Range<usize> {
    BEFORE.len()..BEFORE.len() + INLINE_BOX_CHARACTER.len_utf8()
}

#[test]
fn the_text_counts_a_box_as_one_object_character_and_starts_where_it_is_drawn() {
    let opened = open(|_| {});
    let handle = &opened.handle;

    assert_eq!(
        handle.text(),
        format!("{BEFORE}{INLINE_BOX_CHARACTER}{AFTER}")
    );
    assert_eq!(handle.len(), handle.text().len());
    let bounds = handle.bounds().unwrap();
    assert_eq!(bounds.origin, point(px(LEFT), px(TOP)));
    assert!(
        bounds.size.height >= px(48.),
        "the words wrap onto rows: {bounds:?}"
    );
}

#[test]
fn the_caret_under_a_point_is_before_or_after_the_letter_or_box_there() {
    let opened = open(|_| {});
    let handle = &opened.handle;
    let letter = handle.bounds_for_range(0..1)[0];
    let row = letter.center().y;
    let caret = |at: Point<gpui::Pixels>| handle.caret_for_position(at).unwrap();

    assert_eq!(caret(point(px(0.), row)), 0);
    assert_eq!(caret(point(letter.right() - px(1.), row)), 1);
    let boxed = handle.bounds_for_range(box_range());
    assert_eq!(boxed.len(), 1);
    assert_eq!(boxed[0].size.width, px(BOX_SIDE));
    assert_eq!(
        caret(point(boxed[0].left() + px(2.), row)),
        box_range().start
    );
    assert_eq!(
        caret(point(boxed[0].right() - px(2.), row)),
        box_range().end
    );
    // Below the last row and past its end: the end of the text.
    assert_eq!(caret(point(px(399.), px(399.))), handle.len());
    // On the second row, a caret past what the first row holds.
    let second_row = row + px(24.);
    assert!(caret(point(px(LEFT + 1.), second_row)) > box_range().end);
}

#[test]
fn a_word_under_a_point_is_selected_whole_and_a_box_alone() {
    let opened = open(|_| {});
    let handle = &opened.handle;
    let world = box_range().end + 1..box_range().end + 6;
    let drawn = handle.bounds_for_range(world.clone())[0];
    let boxed = handle.bounds_for_range(box_range())[0];

    let word = handle.selection_for_position(drawn.center(), TextSelectionKind::Word);
    assert_eq!(word, Some(world));
    let alone = handle.selection_for_position(boxed.center(), TextSelectionKind::Word);
    assert_eq!(alone, Some(box_range()));
    let line = handle.selection_for_position(drawn.center(), TextSelectionKind::HardLine);
    assert_eq!(line, Some(0..handle.len()));
}

#[test]
fn a_highlight_is_painted_on_each_row_of_its_range_as_tall_as_the_row() {
    let mut plain = open(|_| {});
    assert!(highlight_quads(&mut plain).is_empty());
    let range = 2..BEFORE.len() + 20;
    let expected = plain.handle.bounds_for_range(range.clone());

    let mut lit = open(|paragraph| paragraph.highlight = Some(range));
    let painted = highlight_quads(&mut lit);
    let wanted: Vec<Bounds<f32>> = expected
        .iter()
        .map(|bounds| bounds.map(f32::from))
        .collect();
    assert_eq!(painted.len(), wanted.len(), "{painted:?}");
    assert!(wanted.len() >= 2, "letters and the box: {wanted:?}");
    let (whole, meant) = (union(&painted), union(&wanted));
    assert!(is_snapped_from(whole, meant), "{whole:?} {meant:?}");
    let row = plain.handle.bounds_for_range(0..1)[0].size.height;
    for quad in painted {
        assert!(
            (quad.size.height - f32::from(row)).abs() <= 1.,
            "{quad:?} {row:?}"
        );
    }
}

#[test]
fn paragraphs_follow_one_another_with_a_line_break_between() {
    let opened = open(|paragraph| paragraph.is_split = true);
    let handle = &opened.handle;

    assert_eq!(handle.text(), "one\ntwo");
    let second = handle.bounds_for_range(4..7);
    assert_eq!(second.len(), 1);
    assert!(second[0].top() >= px(TOP + 24. + 30.), "{second:?}");
    let end = point(px(399.), second[0].center().y);
    assert_eq!(handle.caret_for_position(end), Some(7));
    assert_eq!(handle.caret_for_position(point(px(0.), px(0.))), Some(0));
}

#[test]
fn a_flex_div_records_no_paragraph() {
    let opened = open(|paragraph| paragraph.is_flex = true);

    assert!(opened.handle.is_empty());
    assert_eq!(
        opened.handle.caret_for_position(point(px(1.), px(1.))),
        None
    );
}

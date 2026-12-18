//! An editable text element laid out with looks over parts of its text, and a wrapping one
//! laid out at its own width on every frame, with real Parley shaping of fonts macOS ships.
#![cfg(target_os = "macos")]

use gpui::prelude::*;
use gpui::{
    Bounds, Entity, EntityInputHandler, FontWeight, HeadlessAppContext, HighlightStyle, Hsla,
    Pixels, SharedString, Window, WindowHandle, div, hsla, px, size,
};
use gpui::{ColorExt, PlatformTextSystem};
use gpui_ce_elements::editable_text::{
    EditableTextLook, EditableTextState, StringStorage, text_area,
};
use gpui_parley::{ParleyTextSystem, SystemFonts};
use std::{borrow::Cow, ops::Range, rc::Rc, sync::Arc};

const FAMILY: &str = "Arial";
const FONT_FILES: [&str; 3] = [
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/Supplemental/Courier New.ttf",
];
const FIELD_COLOR: Hsla = hsla(0.08, 0.55, 0.28, 1.0);
const TEXT_COLOR: Hsla = hsla(0.0, 0.0, 0.1, 1.0);
const LOOK_COLOR: Hsla = hsla(0.6, 0.8, 0.5, 1.0);
const LOOK_GROUND: Hsla = hsla(0.3, 0.7, 0.4, 1.0);
const LINE_HEIGHT: f32 = 28.;

type Looks = Rc<dyn Fn(&str) -> Vec<(Range<usize>, EditableTextLook)>>;

struct Field {
    input: Entity<EditableTextState>,
    looks: Option<Looks>,
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let field = text_area("field")
            .state(self.input.downgrade())
            .w_full()
            .min_w_0()
            .flex_col()
            .whitespace_normal()
            .bg(FIELD_COLOR)
            .font_family(FAMILY)
            .text_size(px(20.))
            .line_height(px(LINE_HEIGHT))
            .text_color(TEXT_COLOR);
        let field = match self.looks.clone() {
            Some(looks) => field.looks(move |text| looks(text)),
            None => field,
        };
        // The row's child is sized by what it holds, so the layout first asks the field how
        // narrow it can be, and only then lays it out at the row's width.
        div()
            .flex()
            .items_start()
            .w(px(240.))
            .child(div().flex().items_start().flex_1().child(field))
    }
}

// Fields drop in order: the handle to the state before the app that owns it.
struct Opened {
    input: Entity<EditableTextState>,
    window: WindowHandle<Field>,
    cx: HeadlessAppContext,
}

fn open(text: &str, looks: Option<Looks>) -> Opened {
    let fonts = ParleyTextSystem::new_with_system_font(SystemFonts::Skip, FAMILY);
    let files = FONT_FILES
        .iter()
        .map(|path| Cow::Owned(std::fs::read(path).unwrap()));
    fonts.add_fonts(files.collect()).unwrap();
    let mut cx = HeadlessAppContext::new(Arc::new(fonts));
    let input = cx.update(|cx| cx.new(|cx| EditableTextState::new(StringStorage::from(text), cx)));
    let field = input.clone();
    let window = cx
        .open_window(size(px(400.), px(400.)), |window, cx| {
            window.set_scale_factor(1.);
            cx.new(|_| Field {
                input: field,
                looks,
            })
        })
        .unwrap();
    cx.run_until_parked();
    Opened { input, window, cx }
}

fn redraw(opened: &mut Opened, change: impl FnOnce(&mut Field)) {
    let window = opened.window;
    opened.cx.update(|cx| {
        window
            .update(cx, |field, _, cx| {
                change(field);
                cx.notify();
            })
            .unwrap()
    });
    opened.cx.run_until_parked();
}

fn field_bounds(opened: &mut Opened) -> Bounds<f32> {
    let window = opened.window.into();
    let quads = opened.cx.solid_quad_bounds(window, FIELD_COLOR).unwrap();
    assert_eq!(quads.len(), 1, "one field is painted");
    quads[0].map(|value| value.as_f32())
}

/// Where `range` of the field's text is drawn, from the field's text origin.
fn range_bounds(opened: &mut Opened, range: Range<usize>) -> Bounds<Pixels> {
    let input = opened.input.clone();
    opened
        .cx
        .update_window(opened.window.into(), |_, window, cx| {
            input.update(cx, |state, cx| {
                state
                    .bounds_for_range(range, Bounds::default(), window, cx)
                    .unwrap()
            })
        })
        .unwrap()
}

/// How many glyphs are drawn in `color` laid over the field's text color, as a highlight
/// lays a color over the text's.
fn glyphs(opened: &mut Opened, color: Hsla) -> usize {
    let window = opened.window.into();
    let drawn = TEXT_COLOR.blend(&color);
    opened.cx.glyph_bounds(window, drawn).unwrap().len()
}

fn bold(range: Range<usize>) -> Vec<(Range<usize>, EditableTextLook)> {
    let look = EditableTextLook {
        style: HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        },
        font_family: None,
    };
    vec![(range, look)]
}

#[test]
fn a_wrapping_field_keeps_the_lines_of_its_own_width_on_every_frame() {
    let words = "wrap these words inside the field at its width";
    let mut opened = open(words, None);
    for frame in 0..4 {
        redraw(&mut opened, |_| {});
        let measured = field_bounds(&mut opened).size.height / LINE_HEIGHT;
        let window = opened.window.into();
        let mut drawn: Vec<i32> = (opened.cx.glyph_bounds(window, TEXT_COLOR).unwrap())
            .iter()
            .map(|glyph| (glyph.origin.y.as_f32() / LINE_HEIGHT) as i32)
            .collect();
        drawn.sort();
        drawn.dedup();
        assert!(
            measured >= 2. && measured < words.split(' ').count() as f32,
            "the words wrap at the field's width, not one to a line: {measured} lines"
        );
        assert_eq!(
            drawn.len() as f32,
            measured,
            "frame {frame} draws the lines the field was measured with"
        );
    }
}

#[test]
fn a_bold_look_widens_what_it_covers_and_the_caret_follows_it() {
    let mut opened = open("abcd efgh", None);
    let plain = range_bounds(&mut opened, 4..5);
    // The same text at the same version: only the looks changed.
    redraw(&mut opened, |field| {
        field.looks = Some(Rc::new(|_| bold(0..4)))
    });
    let looked = range_bounds(&mut opened, 4..5);
    assert!(
        looked.origin.x > plain.origin.x,
        "what follows a bold word starts further right: {looked:?} against {plain:?}"
    );
    redraw(&mut opened, |field| field.looks = None);
    assert_eq!(range_bounds(&mut opened, 4..5), plain);
}

#[test]
fn a_look_paints_its_color_and_its_ground_behind_its_glyphs() {
    let looks: Looks = Rc::new(|_| {
        let look = EditableTextLook {
            style: HighlightStyle {
                color: Some(LOOK_COLOR),
                background_color: Some(LOOK_GROUND),
                ..HighlightStyle::default()
            },
            font_family: None,
        };
        vec![(3..6, look)]
    });
    let mut opened = open("ab cde fg", Some(looks));
    let window = opened.window.into();
    let grounds = opened.cx.solid_quad_bounds(window, LOOK_GROUND).unwrap();
    assert_eq!(grounds.len(), 1, "the look's ground is painted once");
    assert_eq!(glyphs(&mut opened, LOOK_COLOR), 3, "the letters under it");
    assert_eq!(glyphs(&mut opened, TEXT_COLOR), 4, "the letters outside it");
}

#[test]
fn a_look_can_set_the_font_family_of_what_it_covers() {
    let mut opened = open("iiii x", None);
    let plain = range_bounds(&mut opened, 4..5);
    redraw(&mut opened, |field| {
        field.looks = Some(Rc::new(|_| {
            let look = EditableTextLook {
                style: HighlightStyle::default(),
                font_family: Some(SharedString::from("Courier New")),
            };
            vec![(0..4, look)]
        }))
    });
    let looked = range_bounds(&mut opened, 4..5);
    assert!(
        looked.origin.x > plain.origin.x,
        "four letters of a fixed width are wider: {looked:?} against {plain:?}"
    );
}

#[test]
fn looks_that_do_not_fit_the_text_are_left_out() {
    let looks: Looks = Rc::new(|_| {
        let look = |color| EditableTextLook {
            style: HighlightStyle {
                color: Some(color),
                ..HighlightStyle::default()
            },
            font_family: None,
        };
        vec![
            (0..1, look(LOOK_COLOR)),
            // Over the one before it, empty, inside a character, past the end.
            (0..3, look(LOOK_GROUND)),
            (2..2, look(LOOK_GROUND)),
            (3..4, look(LOOK_GROUND)),
            (5..90, look(LOOK_GROUND)),
        ]
    });
    let mut opened = open("ab\u{e9}cd", Some(looks));
    assert_eq!(glyphs(&mut opened, LOOK_COLOR), 1);
    assert_eq!(glyphs(&mut opened, LOOK_GROUND), 0);
}

#[test]
fn text_composed_by_an_input_method_is_laid_out_in_the_looks_of_the_text_it_makes() {
    let looks: Looks = Rc::new(|text| bold(0..text.len()));
    let composed = |looks: Option<Looks>| {
        let mut opened = open("ab", looks);
        let input = opened.input.clone();
        opened
            .cx
            .update_window(opened.window.into(), |_, window, cx| {
                input.update(cx, |state, cx| {
                    state.select_to(2, cx);
                    state.replace_and_mark_text_in_range(Some(2..2), "mm", None, window, cx);
                });
            })
            .unwrap();
        opened.cx.run_until_parked();
        let text = opened.cx.update(|cx| input.read(cx).as_str().to_owned());
        assert_eq!(text, "abmm");
        range_bounds(&mut opened, 2..4)
    };
    let plain = composed(None);
    let looked = composed(Some(looks));
    assert!(
        looked.size.width > plain.size.width,
        "the composed letters are bold: {looked:?} against {plain:?}"
    );
}

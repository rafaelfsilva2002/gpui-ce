use gpui::{ColorExt, HighlightStyle, SharedString, TextRun};
use std::ops::Range;

/// A look laid over a byte range of the text an editable text element shows.
///
/// It is the editable counterpart of the highlights and font family overrides that
/// [`StyledText`](gpui::StyledText) takes for static text. Give looks to an element with
/// [`EditableTextElement::looks`](crate::editable_text::EditableTextElement::looks).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditableTextLook {
    /// The weight, slant, colors and lines of the range.
    pub style: HighlightStyle,
    /// The font family of the range, in place of the element's own.
    pub font_family: Option<SharedString>,
}

/// Computes the looks of the text being laid out, in UTF-8 byte ranges of that text.
pub(super) type LooksFn = dyn Fn(&str) -> Vec<(Range<usize>, EditableTextLook)>;

/// Keeps the looks that fit `text`: not empty, inside it, on character boundaries, and not
/// over a look that starts before them. They come back sorted by where they start.
pub(super) fn fit_looks(
    text: &str,
    mut looks: Vec<(Range<usize>, EditableTextLook)>,
) -> Vec<(Range<usize>, EditableTextLook)> {
    looks.retain(|(range, _)| {
        range.start < range.end
            && range.end <= text.len()
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end)
    });
    looks.sort_by_key(|(range, _)| range.start);
    let mut end = 0;
    looks.retain(|(range, _)| {
        let is_apart = range.start >= end;
        if is_apart {
            end = range.end;
        }
        is_apart
    });
    looks
}

/// The runs of `len` bytes laid out in `base`, split at the edges of `looks` (as
/// [`fit_looks`] keeps them), each piece under a look in that look.
pub(super) fn split_runs(
    base: &TextRun,
    len: usize,
    looks: &[(Range<usize>, EditableTextLook)],
) -> Vec<TextRun> {
    let plain = |len| TextRun {
        len,
        ..base.clone()
    };
    let mut runs = Vec::with_capacity(looks.len() * 2 + 1);
    let mut at = 0;
    for (range, look) in looks {
        if range.start > at {
            runs.push(plain(range.start - at));
        }
        runs.push(looked_run(base, range.len(), look));
        at = range.end;
    }
    if at < len || runs.is_empty() {
        runs.push(plain(len.saturating_sub(at)));
    }
    runs
}

/// `base` over `len` bytes in `look`, applied as [`gpui::TextStyle::highlight`] applies a
/// highlight.
fn looked_run(base: &TextRun, len: usize, look: &EditableTextLook) -> TextRun {
    let style = &look.style;
    let mut run = TextRun {
        len,
        ..base.clone()
    };
    if let Some(family) = &look.font_family {
        run.font.family = family.clone();
    }
    if let Some(weight) = style.font_weight {
        run.font.weight = weight;
    }
    if let Some(width) = style.font_width {
        run.font.width = width;
    }
    if let Some(font_style) = style.font_style {
        run.font.style = font_style;
    }
    if let Some(color) = style.color {
        run.color = run.color.blend(&color);
    }
    if let Some(factor) = style.fade_out {
        run.color.fade_out(factor);
    }
    if let Some(background_color) = style.background_color {
        run.background_color = Some(background_color);
    }
    if let Some(underline) = style.underline {
        run.underline = Some(underline);
    }
    if let Some(strikethrough) = style.strikethrough {
        run.strikethrough = Some(strikethrough);
    }
    run
}

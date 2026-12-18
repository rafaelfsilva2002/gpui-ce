//! Hit testing and range geometry for the text a div lays out as inline paragraphs.
//!
//! The text of a paragraph is the text of its inline spans, which the div paints itself, so
//! the [`TextLayout`](crate::TextLayout) of each [`StyledText`](crate::StyledText) child is
//! never placed. A tracked [`InlineTextHandle`] answers for the paragraphs instead.

use crate::{Bounds, InlineLayout, Pixels, Point, SharedString, TextSelectionKind, point, px};

use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

/// What stands for an atomic inline box in the text of an [`InlineTextHandle`], as a browser's
/// selection counts a replaced element: U+FFFC OBJECT REPLACEMENT CHARACTER.
pub const INLINE_BOX_CHARACTER: char = '\u{FFFC}';

const BOX_LEN: usize = INLINE_BOX_CHARACTER.len_utf8();

/// One paragraph of a div, where it was painted.
#[derive(Clone)]
pub(super) struct PlacedParagraph {
    /// The window position of the layout's origin, pixel snapping included.
    pub(super) origin: Point<Pixels>,
    pub(super) layout: Arc<InlineLayout>,
    pub(super) text: SharedString,
    /// The UTF-8 index in `text` of each atomic box, in the order of their ids.
    pub(super) box_indices: Vec<usize>,
}

impl PlacedParagraph {
    pub(super) fn len(&self) -> usize {
        self.text.len() + BOX_LEN * self.box_indices.len()
    }

    fn box_start(&self, id: usize) -> usize {
        self.box_indices[id] + BOX_LEN * id
    }

    fn text(&self) -> String {
        let mut text = String::with_capacity(self.len());
        let mut copied = 0;
        for index in &self.box_indices {
            text.push_str(&self.text[copied..*index]);
            text.push(INLINE_BOX_CHARACTER);
            copied = *index;
        }
        text.push_str(&self.text[copied..]);
        text
    }

    /// The index in `text` of the local `offset`: a box before it is left out.
    fn to_text_index(&self, offset: usize) -> usize {
        let boxes_before = (0..self.box_indices.len())
            .filter(|id| self.box_start(*id) < offset)
            .count();
        offset
            .saturating_sub(BOX_LEN * boxes_before)
            .min(self.text.len())
    }

    /// The local offset of `index` in `text`, after `boxes_at_index` of the boxes there.
    fn to_offset(&self, index: usize, boxes_at_index: usize) -> usize {
        let before = self.box_indices.iter().filter(|at| **at < index).count();
        let at = self.box_indices.iter().filter(|at| **at == index).count();
        index + BOX_LEN * (before + boxes_at_index.min(at))
    }

    fn line_at(&self, local: Point<Pixels>) -> usize {
        let lines = &self.layout.lines;
        lines
            .iter()
            .position(|line| local.y < line.origin.y + line.size.height)
            .unwrap_or(lines.len().saturating_sub(1))
    }

    /// A point on visual line `line` that a backend with rows of `unit` height reads as on it.
    fn probe(&self, local: Point<Pixels>, line: usize) -> (Point<Pixels>, Pixels) {
        let unit = self
            .layout
            .lines
            .get(line)
            .map_or(px(1.), |line| line.size.height.max(px(1.)));
        (point(local.x, unit * (line as f32 + 0.5)), unit)
    }

    fn box_under(&self, local: Point<Pixels>, line: usize) -> Option<(usize, bool)> {
        self.layout.boxes.iter().find_map(|placed| {
            let bounds = placed.bounds;
            (placed.line_index == line && local.x >= bounds.left() && local.x < bounds.right())
                .then(|| (placed.id as usize, local.x >= bounds.center().x))
        })
    }

    fn caret(&self, position: Point<Pixels>) -> usize {
        if self.layout.lines.is_empty() {
            return 0;
        }
        let local = position - self.origin;
        let line = self.line_at(local);
        if let Some((id, is_after)) = self.box_under(local, line) {
            return self.box_start(id) + if is_after { BOX_LEN } else { 0 };
        }
        let (probe, unit) = self.probe(local, line);
        let platform = &self.layout.layout.platform_layout;
        let index = platform
            .caret_from_pixel_point(probe, unit)
            .unwrap_or_else(|caret| caret)
            .index;
        let boxes_before = self
            .layout
            .boxes
            .iter()
            .filter(|placed| self.box_indices.get(placed.id as usize) == Some(&index))
            .filter(|placed| {
                placed.line_index < line
                    || (placed.line_index == line && placed.bounds.center().x <= local.x)
            })
            .count();
        self.to_offset(index, boxes_before)
    }

    fn selection(&self, position: Point<Pixels>, kind: TextSelectionKind) -> Range<usize> {
        if self.layout.lines.is_empty() {
            return 0..0;
        }
        let local = position - self.origin;
        let line = self.line_at(local);
        if let Some((id, _)) = self
            .box_under(local, line)
            .filter(|_| kind == TextSelectionKind::Word)
        {
            let start = self.box_start(id);
            return start..start + BOX_LEN;
        }
        let (probe, unit) = self.probe(local, line);
        let range = self
            .layout
            .layout
            .platform_layout
            .selection_from_pixel_point(probe, unit, kind);
        match kind {
            // A word begins after the boxes before it and ends before the boxes after it.
            TextSelectionKind::Word => {
                self.to_offset(range.start, usize::MAX)..self.to_offset(range.end, 0)
            }
            TextSelectionKind::VisualLine | TextSelectionKind::HardLine => {
                self.to_offset(range.start, 0)..self.to_offset(range.end, usize::MAX)
            }
        }
    }

    /// The window bounds `range` of the local offsets covers, each as tall as its line.
    pub(super) fn range_bounds(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let lines = &self.layout.lines;
        let row = |bounds: Bounds<Pixels>, line: usize| {
            let line = lines.get(line)?;
            Some(Bounds::from_corners(
                self.origin + point(bounds.left(), line.origin.y),
                self.origin + point(bounds.right(), line.origin.y + line.size.height),
            ))
        };
        let text_range = self.to_text_index(range.start)..self.to_text_index(range.end);
        let mut covered: Vec<Bounds<Pixels>> = self
            .layout
            .layout
            .platform_layout
            .inline_geometry(text_range)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|geometry| row(geometry.bounds, geometry.visual_line_index))
            .collect();
        covered.extend(self.layout.boxes.iter().filter_map(|placed| {
            let start = self.box_start(placed.id as usize);
            (range.start <= start && start + BOX_LEN <= range.end)
                .then(|| row(placed.bounds, placed.line_index))
                .flatten()
        }));
        covered
    }

    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(self.origin, self.layout.size)
    }
}

/// The paragraphs one div laid out in its most recent prepaint, for hit testing and for the
/// geometry of a range of their text. Give it to [`Div::track_inline_text`](crate::Div::track_inline_text).
///
/// Its text is that of the div's paragraphs one after the other, a `\n` between two. Each
/// atomic inline box, such as an `inline_flex` child, counts as one
/// [`INLINE_BOX_CHARACTER`] where it stands. Offsets are UTF-8 byte offsets in that text, and
/// positions are in window coordinates. Clones share the same state.
#[derive(Clone, Default)]
pub struct InlineTextHandle(Rc<RefCell<Vec<PlacedParagraph>>>);

impl InlineTextHandle {
    /// Creates a handle that knows no text until a div tracking it is prepainted.
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn set(&self, paragraphs: Vec<PlacedParagraph>) {
        *self.0.borrow_mut() = paragraphs;
    }

    /// Returns the text, each atomic box as an [`INLINE_BOX_CHARACTER`].
    pub fn text(&self) -> String {
        let paragraphs = self.0.borrow();
        let texts: Vec<String> = paragraphs.iter().map(PlacedParagraph::text).collect();
        texts.join("\n")
    }

    /// Returns the length of [`InlineTextHandle::text`] in UTF-8 bytes.
    pub fn len(&self) -> usize {
        let paragraphs = self.0.borrow();
        let separators = paragraphs.len().saturating_sub(1);
        paragraphs.iter().map(PlacedParagraph::len).sum::<usize>() + separators
    }

    /// Returns whether there is no text and no box.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the window bounds of all the paragraphs, or `None` when there are none.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        let paragraphs = self.0.borrow();
        paragraphs
            .iter()
            .map(PlacedParagraph::bounds)
            .reduce(|left, right| left.union(&right))
    }

    /// Returns the caret offset closest to `position`: the paragraph whose rows reach
    /// it, or the nearest one above or below, and on the nearest of its rows. A position on
    /// an atomic box gives the offset before or after it, whichever half it is on. `None`
    /// when there is no paragraph.
    pub fn caret_for_position(&self, position: Point<Pixels>) -> Option<usize> {
        self.locate(position, |paragraph| paragraph.caret(position))
    }

    /// Returns the range of the word, visual row or hard line at `position`, chosen as
    /// [`caret_for_position`](Self::caret_for_position) chooses a paragraph. A word on an
    /// atomic box is the box alone. `None` when there is no paragraph.
    pub fn selection_for_position(
        &self,
        position: Point<Pixels>,
        kind: TextSelectionKind,
    ) -> Option<Range<usize>> {
        self.locate(position, |paragraph| paragraph.selection(position, kind))
    }

    /// Returns the window bounds that `range` covers, one for each run of it on a visual row,
    /// each as tall as its row.
    pub fn bounds_for_range(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let paragraphs = self.0.borrow();
        paragraph_ranges(&paragraphs, range)
            .flat_map(|(paragraph, local)| paragraph.range_bounds(local))
            .collect()
    }

    fn locate<T: Offset>(
        &self,
        position: Point<Pixels>,
        answer: impl Fn(&PlacedParagraph) -> T,
    ) -> Option<T> {
        let paragraphs = self.0.borrow();
        let mut start = 0;
        let mut chosen = None;
        for paragraph in paragraphs.iter() {
            let bounds = paragraph.bounds();
            let is_above_end = position.y < bounds.bottom();
            chosen = Some((paragraph, start));
            if is_above_end {
                break;
            }
            start += paragraph.len() + 1;
        }
        chosen.map(|(paragraph, start)| answer(paragraph).shifted(start))
    }
}

trait Offset {
    fn shifted(self, by: usize) -> Self;
}

impl Offset for usize {
    fn shifted(self, by: usize) -> Self {
        self + by
    }
}

impl Offset for Range<usize> {
    fn shifted(self, by: usize) -> Self {
        self.start + by..self.end + by
    }
}

/// The part of `range` that falls in a paragraph `len` long starting at `start`, in its own
/// offsets.
pub(super) fn local_range(range: &Range<usize>, start: usize, len: usize) -> Range<usize> {
    range.start.saturating_sub(start).min(len)..range.end.saturating_sub(start).min(len)
}

/// Each paragraph `range` of a handle's text reaches, with the part of it that it reaches.
fn paragraph_ranges(
    paragraphs: &[PlacedParagraph],
    range: Range<usize>,
) -> impl Iterator<Item = (&PlacedParagraph, Range<usize>)> {
    let mut start = 0;
    paragraphs.iter().filter_map(move |paragraph| {
        let local = local_range(&range, start, paragraph.len());
        start += paragraph.len() + 1;
        (!local.is_empty()).then_some((paragraph, local))
    })
}

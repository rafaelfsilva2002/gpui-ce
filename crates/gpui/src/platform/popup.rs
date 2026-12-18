use bitflags::bitflags;
use thiserror::Error;

use crate::{AnyWindowHandle, Bounds, Pixels, Point, Size, point, util::FluentBuilder};

/// Describes where a native popup goes, relative to a rectangle on its parent window.
///
/// Use a popup for menus, comboboxes, context menus and tooltips that should be able to leave
/// the parent window's bounds. Use an in-window element for everything else. Pass the popup to
/// [`WindowKind::AnchoredPopup`](crate::WindowKind::AnchoredPopup) in [`WindowOptions::kind`](crate::WindowOptions::kind).
///
/// The popup is placed relative to `anchor_rect` rather than at an absolute screen position.
/// The platform resolves the final position. That works on Wayland, where the compositor places
/// windows, and on platforms with absolute coordinates.
///
/// The popup's size comes from `window_bounds` in [`WindowOptions`](crate::WindowOptions).
/// Wayland uses only the size, not the origin. All coordinates are in logical pixels.
///
/// Native popups are available on Wayland and macOS. On Windows, X11 and the web, opening one
/// returns a [`PopupNotSupportedError`] and you can draw the same content in the window instead.
///
/// On macOS the popup is a child window of its parent, so it moves with it, placed by
/// [`PopupOptions::place`] within the visible part of the parent's display. It never takes
/// the keyboard: keys keep going to the parent window, and [`PopupOptions::grab`] is not
/// applied, so closing the popup is up to you.
///
/// Pass the parent window and anchor rectangle to [`PopupOptions::new`], then chain setters to
/// configure placement and input grabbing.
///
/// # Examples
///
/// ```
/// # use gpui::{Context, Render, TestApp, Window, div, prelude::*, px, point, size, Bounds};
/// use gpui::popup::{PopupAnchor, PopupGravity, PopupOptions};
/// # struct Root;
/// # impl Render for Root {
/// #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div() }
/// # }
/// # let mut app = TestApp::new();
/// # let _window = app.open_window(|_, _| Root);
/// # let parent = app.windows()[0];
/// // A dropdown below a button whose bounds are `anchor_rect`.
/// let anchor_rect = Bounds::new(point(px(10.), px(20.)), size(px(80.), px(24.)));
/// let options = PopupOptions::new(parent, anchor_rect)
///     .anchor(PopupAnchor::BottomLeft)
///     .gravity(PopupGravity::BottomRight)
///     .grab(true);
///
/// assert_eq!(options.anchor, PopupAnchor::BottomLeft);
/// assert_eq!(options.gravity, PopupGravity::BottomRight);
/// assert!(options.grab);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, derive_setters::Setters)]
#[setters(into)]
pub struct PopupOptions {
    /// The window the popup is anchored to.
    pub parent: AnyWindowHandle,

    /// The rectangle the popup is positioned relative to, in the parent window's coordinate
    /// space (the same space element bounds are in). For example, a dropdown menu uses the
    /// bounds of the button that opened it.
    pub anchor_rect: Bounds<Pixels>,

    /// Which point of [`Self::anchor_rect`] the popup is anchored to.
    pub anchor: PopupAnchor,

    /// The direction in which the popup extends away from the anchor point. A dropdown that
    /// drops below its button anchors to [`PopupAnchor::BottomLeft`] with a gravity of
    /// [`PopupGravity::BottomRight`] so it grows down and to the right.
    pub gravity: PopupGravity,

    /// How the platform may adjust the popup if the requested placement would put it off-screen.
    pub constraint_adjustment: PopupConstraintAdjustment,

    /// An additional offset applied to the popup after anchoring.
    pub offset: Point<Pixels>,

    /// Whether the popup should take an explicit input grab.
    ///
    /// Grabbing popups behave like menus: they take keyboard focus and are dismissed when the
    /// user clicks outside of them or presses a dismissing key. Use it for menus and comboboxes,
    /// not for tooltips or other passive popups.
    ///
    /// On Wayland, the grab uses the serial of the most recent mouse or key press, so open a
    /// grabbing popup in response to a press. If the window hasn't received a press yet, the
    /// popup opens without a grab.
    ///
    /// Automatic dismissal only covers input aimed at other applications. A click elsewhere in
    /// your own application still reaches it as usual, so closing the popup in that case is up
    /// to you. Nested grabbing popups must be closed in the reverse order they were opened.
    pub grab: bool,
}

impl PopupOptions {
    /// Creates popup options for a parent window and anchor rectangle.
    ///
    /// Defaults to centered placement, zero offset, no constraint adjustments, and no input grab.
    pub fn new(parent: impl Into<AnyWindowHandle>, anchor_rect: Bounds<Pixels>) -> Self {
        Self {
            parent: parent.into(),
            anchor_rect,
            anchor: PopupAnchor::default(),
            gravity: PopupGravity::default(),
            constraint_adjustment: PopupConstraintAdjustment::default(),
            offset: Point::default(),
            grab: false,
        }
    }
}

impl PopupOptions {
    /// Where a popup of `size` goes for `anchor_rect` within `room`, as the platform places it
    /// where it does the placing itself (macOS and the test platform): at the
    /// [`Self::anchor`] point of `anchor_rect`, extending towards [`Self::gravity`], moved by
    /// [`Self::offset`], then, on each axis where it would leave `room`, flipped, slid or
    /// shrunk as [`Self::constraint_adjustment`] allows, in that order.
    ///
    /// `anchor_rect` and `room` are in one space with y growing downwards: on macOS, the
    /// screen, with `room` the visible part of the parent window's display.
    pub fn place(
        &self,
        size: Size<Pixels>,
        anchor_rect: Bounds<Pixels>,
        room: Bounds<Pixels>,
    ) -> Bounds<Pixels> {
        let adjustment = self.constraint_adjustment;
        let (x, width) = place_on_axis(
            Axis {
                anchor_start: anchor_rect.origin.x,
                anchor_length: anchor_rect.size.width,
                anchor_side: horizontal_side(self.anchor_point()),
                gravity_side: horizontal_side(self.gravity_direction()),
                offset: self.offset.x,
                room_start: room.origin.x,
                room_length: room.size.width,
            },
            size.width,
            [
                adjustment.contains(PopupConstraintAdjustment::FLIP_X),
                adjustment.contains(PopupConstraintAdjustment::SLIDE_X),
                adjustment.contains(PopupConstraintAdjustment::RESIZE_X),
            ],
        );
        let (y, height) = place_on_axis(
            Axis {
                anchor_start: anchor_rect.origin.y,
                anchor_length: anchor_rect.size.height,
                anchor_side: vertical_side(self.anchor_point()),
                gravity_side: vertical_side(self.gravity_direction()),
                offset: self.offset.y,
                room_start: room.origin.y,
                room_length: room.size.height,
            },
            size.height,
            [
                adjustment.contains(PopupConstraintAdjustment::FLIP_Y),
                adjustment.contains(PopupConstraintAdjustment::SLIDE_Y),
                adjustment.contains(PopupConstraintAdjustment::RESIZE_Y),
            ],
        );
        Bounds::new(point(x, y), Size { width, height })
    }

    /// The anchor as a (horizontal, vertical) pair of signs: -1 start, 0 middle, 1 end.
    fn anchor_point(&self) -> (i8, i8) {
        match self.anchor {
            PopupAnchor::Center => (0, 0),
            PopupAnchor::Top => (0, -1),
            PopupAnchor::Bottom => (0, 1),
            PopupAnchor::Left => (-1, 0),
            PopupAnchor::Right => (1, 0),
            PopupAnchor::TopLeft => (-1, -1),
            PopupAnchor::BottomLeft => (-1, 1),
            PopupAnchor::TopRight => (1, -1),
            PopupAnchor::BottomRight => (1, 1),
        }
    }

    /// The gravity as a (horizontal, vertical) pair of signs: -1 towards the start, 0
    /// centred, 1 towards the end.
    fn gravity_direction(&self) -> (i8, i8) {
        match self.gravity {
            PopupGravity::Center => (0, 0),
            PopupGravity::Top => (0, -1),
            PopupGravity::Bottom => (0, 1),
            PopupGravity::Left => (-1, 0),
            PopupGravity::Right => (1, 0),
            PopupGravity::TopLeft => (-1, -1),
            PopupGravity::BottomLeft => (-1, 1),
            PopupGravity::TopRight => (1, -1),
            PopupGravity::BottomRight => (1, 1),
        }
    }
}

fn horizontal_side((horizontal, _): (i8, i8)) -> i8 {
    horizontal
}

fn vertical_side((_, vertical): (i8, i8)) -> i8 {
    vertical
}

/// One axis of a popup's placement.
struct Axis {
    anchor_start: Pixels,
    anchor_length: Pixels,
    anchor_side: i8,
    gravity_side: i8,
    offset: Pixels,
    room_start: Pixels,
    room_length: Pixels,
}

impl Axis {
    fn start_of(&self, length: Pixels, anchor_side: i8, gravity_side: i8) -> Pixels {
        let anchor = match anchor_side {
            -1 => self.anchor_start,
            1 => self.anchor_start + self.anchor_length,
            _ => self.anchor_start + self.anchor_length / 2.,
        };
        let start = match gravity_side {
            -1 => anchor - length,
            1 => anchor,
            _ => anchor - length / 2.,
        };
        start + self.offset
    }

    fn fits(&self, start: Pixels, length: Pixels) -> bool {
        start >= self.room_start && start + length <= self.room_start + self.room_length
    }
}

/// Where a popup of `length` starts on `axis`, and its length there, flipped, slid and
/// shrunk as `[flip, slide, resize]` allow.
fn place_on_axis(axis: Axis, length: Pixels, [flip, slide, resize]: [bool; 3]) -> (Pixels, Pixels) {
    let mut start = axis.start_of(length, axis.anchor_side, axis.gravity_side);
    if axis.fits(start, length) {
        return (start, length);
    }
    if flip {
        let flipped = axis.start_of(length, -axis.anchor_side, -axis.gravity_side);
        if axis.fits(flipped, length) {
            return (flipped, length);
        }
    }
    let room_end = axis.room_start + axis.room_length;
    if slide {
        start = start.min(room_end - length).max(axis.room_start);
    }
    let mut length = length;
    if resize {
        let end = (start + length).min(room_end);
        start = start.max(axis.room_start);
        length = (end - start).max(Pixels::ZERO);
    }
    (start, length)
}

impl FluentBuilder for PopupOptions {}

/// The point of the anchor rectangle that a popup is anchored to.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PopupAnchor {
    /// Anchor to the center of the anchor rectangle.
    #[default]
    Center,
    /// Anchor to the center of the top edge.
    Top,
    /// Anchor to the center of the bottom edge.
    Bottom,
    /// Anchor to the center of the left edge.
    Left,
    /// Anchor to the center of the right edge.
    Right,
    /// Anchor to the top-left corner.
    TopLeft,
    /// Anchor to the bottom-left corner.
    BottomLeft,
    /// Anchor to the top-right corner.
    TopRight,
    /// Anchor to the bottom-right corner.
    BottomRight,
}

/// The direction in which a popup extends away from its anchor point.
///
/// For instance, a gravity of [`PopupGravity::BottomRight`] places the popup below and to the
/// right of the anchor point.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PopupGravity {
    /// The popup is centered over the anchor point.
    #[default]
    Center,
    /// The popup extends upwards from the anchor point.
    Top,
    /// The popup extends downwards from the anchor point.
    Bottom,
    /// The popup extends to the left of the anchor point.
    Left,
    /// The popup extends to the right of the anchor point.
    Right,
    /// The popup extends up and to the left of the anchor point.
    TopLeft,
    /// The popup extends down and to the left of the anchor point.
    BottomLeft,
    /// The popup extends up and to the right of the anchor point.
    TopRight,
    /// The popup extends down and to the right of the anchor point.
    BottomRight,
}

bitflags! {
    /// How a popup may be adjusted by the platform if the requested placement would put it
    /// off-screen. If no flags are set, the popup is placed exactly as requested and may be
    /// clipped.
    #[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
    pub struct PopupConstraintAdjustment: u32 {
        /// The popup may be slid horizontally to stay on-screen.
        const SLIDE_X = 1;
        /// The popup may be slid vertically to stay on-screen.
        const SLIDE_Y = 2;
        /// The popup's anchor and gravity may be flipped horizontally to stay on-screen.
        const FLIP_X = 4;
        /// The popup's anchor and gravity may be flipped vertically to stay on-screen.
        const FLIP_Y = 8;
        /// The popup may be shrunk horizontally to stay on-screen.
        const RESIZE_X = 16;
        /// The popup may be shrunk vertically to stay on-screen.
        const RESIZE_Y = 32;
    }
}

/// Returned when a platform can't open a native popup window.
///
/// Opening a [`WindowKind::AnchoredPopup`](crate::WindowKind::AnchoredPopup) window fails with
/// this error on Windows, X11 and the web. Wayland and macOS support native popups.
///
/// Native popups are separate from gpui's in-window popovers, which are drawn as elements inside
/// an existing window. To show a popup on every platform, catch this error and draw the same
/// content in the parent window instead.
#[derive(Debug, Error)]
#[error("popups are not supported on this platform")]
pub struct PopupNotSupportedError;

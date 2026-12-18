use crate::SharedString;

/// An entry of the menu a window shows for a text field, with
/// [`Window::show_text_menu`](crate::Window::show_text_menu).
///
/// The entries are the caller's, in the caller's words; the platform adds its own after them
/// where it has any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextMenuEntry {
    /// An entry the user can pick, or see disabled.
    Item {
        /// The label of the entry.
        title: SharedString,
        /// Whether the entry can be picked.
        enabled: bool,
    },
    /// A line that separates groups of entries.
    Separator,
}

impl TextMenuEntry {
    /// An entry titled `title`, enabled when `enabled` is true.
    pub fn item(title: impl Into<SharedString>, enabled: bool) -> Self {
        Self::Item {
            title: title.into(),
            enabled,
        }
    }
}

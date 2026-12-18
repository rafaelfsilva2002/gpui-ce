//! What a drawing view asked about focus, so that moving focus draws again only the views
//! whose answers it changes rather than the whole window.

use collections::FxHashSet;

use crate::{App, FocusId, Window};

/// How an element was asked about the focused element.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Containment {
    /// [`FocusId::contains_focused`]: the focused element is it or inside it.
    Contains,
    /// [`FocusId::within_focused`]: it is the focused element or inside it.
    Within,
}

/// The focus questions a view asked while it drew.
#[derive(Clone, Default, Debug)]
pub(crate) struct FocusReads {
    /// Elements asked whether they are the focused one.
    asked: FxHashSet<FocusId>,
    /// Elements asked how they stand to the focused one, with the answer they got.
    containment: FxHashSet<(FocusId, Containment, bool)>,
    /// Whether the view asked which element is focused, or something resting on it, such as the
    /// key contexts on its path.
    whole: bool,
}

impl FocusReads {
    pub(crate) fn is_empty(&self) -> bool {
        !self.whole && self.asked.is_empty() && self.containment.is_empty()
    }

    pub(crate) fn note_asked(&mut self, id: FocusId) {
        self.asked.insert(id);
    }

    pub(crate) fn note_containment(&mut self, id: FocusId, containment: Containment, answer: bool) {
        self.containment.insert((id, containment, answer));
    }

    pub(crate) fn note_whole(&mut self) {
        self.whole = true;
    }

    pub(crate) fn extend(&mut self, other: &FocusReads) {
        self.asked.extend(other.asked.iter().copied());
        self.containment.extend(other.containment.iter().copied());
        self.whole |= other.whole;
    }

    /// Whether every question still has the answer it had when focus was `then`.
    pub(crate) fn still_valid(&self, then: Option<FocusId>, window: &Window, cx: &App) -> bool {
        let now = window.focus;
        if then == now {
            return true;
        }
        if self.whole
            || then.is_some_and(|id| self.asked.contains(&id))
            || now.is_some_and(|id| self.asked.contains(&id))
        {
            return false;
        }
        let focused = window.live_focus(cx);
        self.containment.iter().all(|&(id, containment, answer)| {
            let now_answer = focused.is_some_and(|focused| match containment {
                Containment::Contains => id.contains(focused, window),
                Containment::Within => focused.contains(id, window),
            });
            now_answer == answer
        })
    }
}

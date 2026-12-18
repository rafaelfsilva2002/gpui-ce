//! The system's own menu for a text field: the caller's entries in an NSMenu popped up as
//! a contextual menu for the window's view, which AppKit completes with its own items
//! (Look Up, Translate, Services and the like) for the text the view offers as a services
//! requestor.

use gpui::{Pixels, Point, TextMenuEntry};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem, NSPasteboard};
use objc2_foundation::{MainThreadMarker, NSArray, NSInteger, NSPoint, NSProcessInfo, NSString};
use std::cell::Cell;

/// The ivars of [`TextMenuTarget`]: the tag of the entry picked, if any.
#[derive(Default)]
struct TextMenuTargetIvars {
    picked: Cell<Option<NSInteger>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and the class does not
    // implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "GPUITextMenuTarget"]
    #[ivars = TextMenuTargetIvars]
    struct TextMenuTarget;

    unsafe impl NSObjectProtocol for TextMenuTarget {}

    impl TextMenuTarget {
        #[unsafe(method(pickTextMenuEntry:))]
        fn pick_entry(&self, sender: &NSMenuItem) {
            self.ivars().picked.set(Some(sender.tag()));
        }
    }
);

impl TextMenuTarget {
    fn new(marker: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(marker).set_ivars(TextMenuTargetIvars::default());
        // SAFETY: `NSObject`'s `init` is the designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// Pops up `entries` as a contextual menu of `view` at `position`, in the view's top-left
/// coordinates, and waits while the user chooses: the index of the entry of `entries`
/// picked, if any. AppKit adds its own items after them.
///
/// # Safety
///
/// `window` and `view` must be the live NSWindow and its content view, on the main thread,
/// and no lock the view's own methods take may be held: the menu runs a nested event loop.
pub(crate) unsafe fn pop_up_text_menu(
    window: &AnyObject,
    view: &AnyObject,
    position: Point<Pixels>,
    entries: &[TextMenuEntry],
) -> Option<usize> {
    let marker = MainThreadMarker::new()?;
    let target = TextMenuTarget::new(marker);
    let menu = NSMenu::new(marker);
    menu.setAutoenablesItems(false);
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            TextMenuEntry::Separator => menu.addItem(&NSMenuItem::separatorItem(marker)),
            TextMenuEntry::Item { title, enabled } => {
                // SAFETY: a plain item with a title, an action and no key.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(marker),
                        &NSString::from_str(title),
                        Some(sel!(pickTextMenuEntry:)),
                        &NSString::from_str(""),
                    )
                };
                // SAFETY: the target outlives the menu, which is only shown below.
                unsafe { item.setTarget(Some(&target)) };
                item.setTag(index as NSInteger);
                item.setEnabled(*enabled);
                menu.addItem(&item);
            }
        }
    }
    // SAFETY: `window` and `view` are the live window and its content view (see above);
    // the event is made for that window, at the view's point in window coordinates.
    unsafe {
        let frame: objc2_foundation::NSRect = msg_send![view, frame];
        let in_view = NSPoint::new(
            f64::from(f32::from(position.x)),
            frame.size.height - f64::from(f32::from(position.y)),
        );
        let in_window: NSPoint =
            msg_send![view, convertPoint: in_view, toView: std::ptr::null::<AnyObject>()];
        let window_number: NSInteger = msg_send![window, windowNumber];
        let timestamp = NSProcessInfo::processInfo().systemUptime();
        let event: Option<Retained<AnyObject>> = msg_send![
            objc2::class!(NSEvent),
            mouseEventWithType: NSEventType::RightMouseDown,
            location: in_window,
            modifierFlags: NSEventModifierFlags::empty(),
            timestamp: timestamp,
            windowNumber: window_number,
            context: std::ptr::null::<AnyObject>(),
            eventNumber: 0 as NSInteger,
            clickCount: 1 as NSInteger,
            pressure: 1.0f32
        ];
        let event = event?;
        let _: () = msg_send![
            objc2::class!(NSMenu),
            popUpContextMenu: &*menu,
            withEvent: &*event,
            forView: view
        ];
    }
    target
        .ivars()
        .picked
        .get()
        .and_then(|tag| usize::try_from(tag).ok())
}

/// The pasteboard type of plain text.
pub(crate) fn plain_text_type() -> Retained<NSString> {
    NSString::from_str("public.utf8-plain-text")
}

/// Whether `pasteboard_type` is plain text, or no type at all (`nil`), as a services
/// requestor is asked.
///
/// # Safety
///
/// `pasteboard_type` is null or an NSString.
pub(crate) unsafe fn is_plain_text_or_none(pasteboard_type: *mut AnyObject) -> bool {
    // SAFETY: null, or an NSString (see above).
    let Some(pasteboard_type) = (unsafe { pasteboard_type.cast::<NSString>().as_ref() }) else {
        return true;
    };
    pasteboard_type.isEqualToString(&plain_text_type())
        || pasteboard_type.isEqualToString(&NSString::from_str("NSStringPboardType"))
}

/// Writes `text` on `pasteboard` as plain text, for a service.
///
/// # Safety
///
/// `pasteboard` is an NSPasteboard.
pub(crate) unsafe fn write_plain_text(pasteboard: *mut AnyObject, text: &str) -> bool {
    // SAFETY: an NSPasteboard (see above).
    let Some(pasteboard) = (unsafe { pasteboard.cast::<NSPasteboard>().as_ref() }) else {
        return false;
    };
    let types = NSArray::from_retained_slice(&[plain_text_type()]);
    // SAFETY: declaring one string type and setting a string for it.
    unsafe {
        pasteboard.declareTypes_owner(&types, None);
        pasteboard.setString_forType(&NSString::from_str(text), &plain_text_type())
    }
}

/// The plain text a service gives back on `pasteboard`.
///
/// # Safety
///
/// `pasteboard` is an NSPasteboard.
pub(crate) unsafe fn read_plain_text(pasteboard: *mut AnyObject) -> Option<String> {
    // SAFETY: an NSPasteboard (see above).
    let pasteboard = unsafe { pasteboard.cast::<NSPasteboard>().as_ref() }?;
    let text = pasteboard.stringForType(&plain_text_type())?;
    Some(text.to_string())
}

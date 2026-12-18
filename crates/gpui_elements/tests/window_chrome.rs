//! What a window can be asked after it opened, as the test platform records it: its title
//! bar shown or hidden, the menu bar's full screen entry named for the window, the
//! platform's menu for a text field, and popups placed from their parent window.

use gpui::popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Empty, Menu, MenuItem, OsAction, OwnedMenuItem, Render, TestAppContext,
    TextMenuEntry, TitlebarOptions, VisualTestContext, Window, WindowBounds, WindowKind,
    WindowOptions, actions, point, px, size,
};

actions!(window_chrome, [ToggleFullScreen]);

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

fn open(cx: &mut TestAppContext, options: WindowOptions) -> VisualTestContext {
    let window = cx
        .update(|cx| cx.open_window(options, |_, cx| cx.new(|_| Blank)))
        .unwrap();
    VisualTestContext::from_window(window.into(), cx)
}

fn own_bar() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("App".into()),
        appears_transparent: true,
        traffic_light_position: Some(point(px(12.), px(12.))),
    }
}

#[test]
fn the_title_bar_is_switched_in_the_open_window_and_back() {
    let cx = &mut TestAppContext::single();
    let cx = &mut open(
        cx,
        WindowOptions {
            titlebar: Some(own_bar()),
            ..Default::default()
        },
    );
    assert!(cx.titlebar_appears_transparent());
    assert_eq!(cx.traffic_light_position(), Some(point(px(12.), px(12.))));

    cx.update(|window, _| {
        window.set_titlebar(TitlebarOptions {
            title: Some("System".into()),
            appears_transparent: false,
            traffic_light_position: None,
        })
    });
    assert!(!cx.titlebar_appears_transparent());
    assert_eq!(cx.traffic_light_position(), None);
    assert_eq!(cx.window_title().as_deref(), Some("System"));

    cx.update(|window, _| window.set_titlebar(own_bar()));
    assert!(cx.titlebar_appears_transparent());
    assert_eq!(cx.traffic_light_position(), Some(point(px(12.), px(12.))));
}

fn full_screen_entry(cx: &mut VisualTestContext) -> String {
    let menus = cx.update(|_, cx| cx.get_menus()).unwrap();
    menus
        .into_iter()
        .flat_map(|menu| menu.items)
        .find_map(|item| match item {
            OwnedMenuItem::Action {
                name,
                os_action: Some(OsAction::ToggleFullScreen),
                ..
            } => Some(name),
            _ => None,
        })
        .unwrap()
}

#[test]
fn the_full_screen_entry_is_named_for_the_active_window_as_the_system_names_it() {
    let cx = &mut TestAppContext::single();
    let cx = &mut open(cx, WindowOptions::default());
    cx.update(|window, cx| {
        window.activate();
        cx.set_menus([Menu::new("View").items([MenuItem::os_action(
            "Plein écran",
            ToggleFullScreen,
            OsAction::ToggleFullScreen,
        )])]);
    });
    cx.run_until_parked();
    assert_eq!(full_screen_entry(cx), "Enter Full Screen");
    cx.update(|window, _| window.toggle_fullscreen());
    assert_eq!(full_screen_entry(cx), "Exit Full Screen");
    cx.update(|window, _| window.toggle_fullscreen());
    assert_eq!(full_screen_entry(cx), "Enter Full Screen");
}

#[test]
fn a_text_menu_is_recorded_and_answers_the_entry_picked() {
    let cx = &mut TestAppContext::single();
    let cx = &mut open(cx, WindowOptions::default());
    let entries = vec![
        TextMenuEntry::item("Cut", false),
        TextMenuEntry::Separator,
        TextMenuEntry::item("Paste", true),
    ];
    let shown = entries.clone();
    let mut picked = cx
        .update(|window, _| {
            window.show_text_menu(point(px(30.), px(40.)), shown, Some("word".into()))
        })
        .unwrap();
    let menus = cx.text_menus();
    assert_eq!(menus.len(), 1);
    assert_eq!(menus[0].position, point(px(30.), px(40.)));
    assert_eq!(menus[0].entries, entries);
    assert_eq!(menus[0].selected_text.as_deref(), Some("word"));
    assert_eq!(picked.try_recv().unwrap(), None, "not answered yet");

    assert!(cx.simulate_text_menu_pick(Some(2)));
    assert_eq!(picked.try_recv().unwrap(), Some(Some(2)));
    assert!(!cx.simulate_text_menu_pick(None), "nothing showing");
}

fn dropdown(parent: gpui::AnyWindowHandle, anchor_rect: Bounds<gpui::Pixels>) -> PopupOptions {
    PopupOptions::new(parent, anchor_rect)
        .anchor(PopupAnchor::BottomLeft)
        .gravity(PopupGravity::BottomRight)
        .constraint_adjustment(
            PopupConstraintAdjustment::FLIP_Y | PopupConstraintAdjustment::SLIDE_X,
        )
}

#[test]
fn a_popup_is_placed_at_its_anchor_and_flipped_slid_or_shrunk_to_stay_in_its_room() {
    let cx = &mut TestAppContext::single();
    let parent = open(cx, WindowOptions::default()).window_handle();
    let room = Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(800.)));
    let menu = size(px(200.), px(300.));
    let button = Bounds::new(point(px(100.), px(100.)), size(px(80.), px(20.)));
    let placed = dropdown(parent, button).place(menu, button, room);
    assert_eq!(placed, Bounds::new(point(px(100.), px(120.)), menu));

    // Too low to drop: it rises above its button instead.
    let low = Bounds::new(point(px(100.), px(700.)), size(px(80.), px(20.)));
    let placed = dropdown(parent, low).place(menu, low, room);
    assert_eq!(placed, Bounds::new(point(px(100.), px(400.)), menu));

    // Too far right: it slides back into the room.
    let right = Bounds::new(point(px(900.), px(100.)), size(px(80.), px(20.)));
    let placed = dropdown(parent, right).place(menu, right, room);
    assert_eq!(placed.origin, point(px(800.), px(120.)));

    // Room neither below nor above: shrunk to what is left below.
    let tall = size(px(200.), px(790.));
    let options = dropdown(parent, low).constraint_adjustment(PopupConstraintAdjustment::RESIZE_Y);
    let placed = options.place(tall, low, room);
    assert_eq!(
        placed,
        Bounds::new(point(px(100.), px(720.)), size(px(200.), px(80.)))
    );
}

#[test]
fn a_popup_opens_from_its_parent_and_reaches_past_its_edges() {
    let cx = &mut TestAppContext::single();
    let parent_bounds = Bounds::new(point(px(100.), px(100.)), size(px(400.), px(300.)));
    let parent = open(
        cx,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(parent_bounds)),
            ..Default::default()
        },
    );
    let parent_handle = parent.window_handle();
    let near_bottom = Bounds::new(point(px(20.), px(280.)), size(px(80.), px(20.)));
    let popup = open(
        cx,
        WindowOptions {
            kind: WindowKind::AnchoredPopup(dropdown(parent_handle, near_bottom)),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(200.), px(250.)),
            ))),
            focus: false,
            ..Default::default()
        },
    );
    let mut popup = popup;
    let placed = popup.update(|window, _| window.bounds());
    // Under the anchor, on the screen: past the bottom of the parent's 300 points.
    assert_eq!(placed.origin, point(px(120.), px(400.)));
    assert!(placed.bottom() > parent_bounds.bottom());
    assert_eq!(
        popup.update(|window, _| window.viewport_size()),
        size(px(200.), px(250.))
    );
}

//! Content other than file paths dragged into a window, as the platforms send it
//! (`FileDropEvent::ContentEntered`), and file promises offered by a drag leaving it, as the
//! test platform records them.

use gpui::prelude::*;
use gpui::{
    Context, Empty, ExternalContent, ExternalDragPayload, ExternalImage, ExternalText,
    FileDropEvent, FilePromise, Image, ImageFormat, InputEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, PromisedFiles, Render, TestAppContext, VisualTestContext,
    Window, div, point, px,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// What `future` resolves to, when it already has.
fn resolved<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the future has not resolved"),
    }
}

#[derive(Default)]
struct Dropped {
    texts: Vec<ExternalText>,
    images: Vec<ExternalImage>,
    promises: Vec<PromisedFiles>,
}

struct DropTargetView(Rc<RefCell<Dropped>>);

impl Render for DropTargetView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (texts, images, promises) = (self.0.clone(), self.0.clone(), self.0.clone());
        div()
            .size_full()
            .on_drop(move |text: &ExternalText, _, _| texts.borrow_mut().texts.push(text.clone()))
            .on_drop(move |image: &ExternalImage, _, _| {
                images.borrow_mut().images.push(image.clone())
            })
            .on_drop(move |files: &PromisedFiles, _, _| {
                promises.borrow_mut().promises.push(files.clone())
            })
    }
}

fn drop_content(cx: &mut VisualTestContext, content: ExternalContent) {
    let position = point(px(20.), px(20.));
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let entered = FileDropEvent::ContentEntered { position, content };
        window.dispatch_event(entered.to_platform_input(), cx);
        window.draw(cx).clear(cx);
        window.dispatch_event(FileDropEvent::Submit { position }.to_platform_input(), cx);
        window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
        assert!(!cx.has_active_drag());
    });
}

#[test]
fn content_dragged_in_drops_as_the_type_of_its_kind() {
    let cx = &mut TestAppContext::single();
    let dropped = Rc::new(RefCell::new(Dropped::default()));
    let window = cx.add_window({
        let dropped = dropped.clone();
        move |_, _| DropTargetView(dropped)
    });
    let cx = &mut VisualTestContext::from_window(window.into(), cx);

    let link = ExternalText {
        text: "https://example.com/".to_string(),
        is_url: true,
    };
    drop_content(cx, ExternalContent::Text(link.clone()));
    let picture = ExternalImage(Image::from_bytes(ImageFormat::Png, b"png".to_vec()));
    drop_content(cx, ExternalContent::Image(picture.clone()));
    let (promised, writer) = PromisedFiles::new(2);
    drop_content(cx, ExternalContent::PromisedFiles(promised.clone()));

    let dropped = dropped.borrow();
    assert_eq!(dropped.texts, [link]);
    assert_eq!(dropped.images, [picture]);
    assert_eq!(dropped.promises, [promised]);
    assert_eq!(dropped.promises[0].count(), 2);

    let written = vec![PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b.png")];
    writer.finish(written.clone());
    assert_eq!(resolved(dropped.promises[0].paths()), written);
}

#[test]
fn promised_files_never_written_resolve_to_none() {
    let (promised, writer) = PromisedFiles::new(1);
    drop(writer);
    assert!(resolved(promised.paths()).is_empty());
}

struct PromiseDragView;

impl Render for PromiseDragView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("promise-drag")
            .size_full()
            .on_drag("notes.txt".to_string(), |_, _, _, cx| cx.new(|_| Empty))
            .external_drag_payload(|name: &String, _, _| {
                let promise = FilePromise::new(name.clone(), |destination| {
                    std::fs::write(destination, b"written on demand")?;
                    Ok(())
                });
                Some(ExternalDragPayload::FilePromises(vec![promise]))
            })
    }
}

#[test]
fn the_folder_of_promised_files_goes_once_nothing_holds_them() {
    let folder = std::env::temp_dir().join(format!("gpui-promised-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("picture.png");
    std::fs::write(&file, b"png").unwrap();
    let (files, writer) = PromisedFiles::new(1);
    writer.keep_in(folder.clone());
    writer.finish(vec![file.clone()]);
    let held = files.clone();
    drop(files);
    assert_eq!(resolved(held.paths()), vec![file.clone()]);
    assert!(file.exists(), "the files go while a promise is still held");
    drop(held);
    assert!(
        !folder.exists(),
        "the folder stays after the last promise went"
    );
}

#[test]
fn file_promises_of_a_drag_leaving_the_window_reach_the_platform() {
    let cx = &mut TestAppContext::single();
    let window = cx.add_window(|_, _| PromiseDragView);
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    cx.set_start_external_drag_result(true);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let press = MouseDownEvent {
            position: point(px(10.), px(10.)),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        };
        window.dispatch_event(press.to_platform_input(), cx);
        for position in [point(px(20.), px(20.)), point(px(-1.), px(20.))] {
            let moved = MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(moved.to_platform_input(), cx);
        }
        assert!(!cx.has_active_drag());
    });

    let drags = cx.external_drags();
    let [ExternalDragPayload::FilePromises(promises)] = drags.as_slice() else {
        panic!("expected one drag of file promises, got {drags:?}");
    };
    let [promise] = promises.as_slice() else {
        panic!("expected one promise, got {promises:?}");
    };
    assert_eq!(promise.file_name(), "notes.txt");
    let folder = std::env::temp_dir().join(format!("gpui-promise-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let destination = folder.join(promise.file_name());
    promise.write_to(&destination).unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), b"written on demand");
    std::fs::remove_dir_all(&folder).unwrap();
}

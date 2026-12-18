//! Drags that carry more than file paths: content dragged onto a window from
//! another application (a text, a link, a picture, files promised by the source),
//! and files a window promises to another application when a drag leaves it.

use crate::pasteboard::Pasteboard;
use block2::{DynBlock, RcBlock};
use gpui::{ExternalContent, FilePromise, PromisedFiles, PromisedFilesWriter};
use objc2::{
    AllocAnyThread, DefinedClass, class, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol},
};
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSArray, NSError, NSString, NSUInteger, NSURL};
use parking_lot::Mutex;
use std::{
    mem,
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// The files a drag over a window promised, kept until the drop asks for them.
pub(crate) struct PromisedDrop {
    receivers: Retained<AnyObject>,
    writer: PromisedFilesWriter,
    count: usize,
}

/// Every pasteboard type a window takes in a drag: file paths, what
/// [`Pasteboard::read_drop_content`] reads, and the types of file promises.
pub(crate) fn dragged_types() -> Retained<NSArray<NSString>> {
    let mut types = vec![NSString::from_str("NSFilenamesPboardType")];
    types.extend(Pasteboard::drop_content_types());
    // SAFETY: `readableDraggedTypes` is a class property of NSFilePromiseReceiver
    // (macOS 10.12) answering an array of strings.
    let promised: Option<Retained<NSArray<NSString>>> =
        unsafe { msg_send![class!(NSFilePromiseReceiver), readableDraggedTypes] };
    types.extend(promised.iter().flat_map(|promised| promised.to_vec()));
    NSArray::from_retained_slice(&types)
}

/// What a drag without file paths carries. Promised files come first, since
/// they are the source's own file (a browser's picture as it was published),
/// and are taken only from other windows' drags (`accept_promises`).
///
/// # Safety
///
/// `dragging_info` must be a valid `NSDraggingInfo`.
pub(crate) unsafe fn read_dragged_content(
    dragging_info: *mut AnyObject,
    accept_promises: bool,
) -> Option<(ExternalContent, Option<PromisedDrop>)> {
    // SAFETY: the caller passes a valid NSDraggingInfo; its pasteboard is retained here.
    let pasteboard: *mut NSPasteboard = unsafe { msg_send![dragging_info, draggingPasteboard] };
    let pasteboard = unsafe { Retained::retain(pasteboard) }?;
    if accept_promises && let Some((receivers, count)) = unsafe { read_promises(&pasteboard) } {
        let (promised, writer) = PromisedFiles::new(count);
        let drop = PromisedDrop {
            receivers,
            writer,
            count,
        };
        return Some((ExternalContent::PromisedFiles(promised), Some(drop)));
    }
    let content = Pasteboard::new(pasteboard).read_drop_content()?;
    Some((content, None))
}

/// The file promise receivers on `pasteboard`, with how many files they promise.
unsafe fn read_promises(pasteboard: &NSPasteboard) -> Option<(Retained<AnyObject>, usize)> {
    let receiver_class: &AnyClass = class!(NSFilePromiseReceiver);
    let receiver_class = ptr::from_ref(receiver_class).cast::<AnyObject>();
    // SAFETY: a class is an object; `readObjectsForClasses:options:` takes an array of
    // classes and a nil options dictionary.
    let classes: Retained<AnyObject> =
        unsafe { msg_send![class!(NSArray), arrayWithObject: receiver_class] };
    let receivers: Option<Retained<AnyObject>> = unsafe {
        msg_send![pasteboard, readObjectsForClasses: &*classes, options: ptr::null::<AnyObject>()]
    };
    let receivers = receivers?;
    let count: NSUInteger = unsafe { msg_send![&*receivers, count] };
    let files = (0..count)
        .map(|index| {
            let receiver: *mut AnyObject = unsafe { msg_send![&*receivers, objectAtIndex: index] };
            let types: *mut AnyObject = unsafe { msg_send![receiver, fileTypes] };
            let promised: NSUInteger = if types.is_null() {
                0
            } else {
                unsafe { msg_send![types, count] }
            };
            promised.max(1)
        })
        .sum::<usize>();
    (files > 0).then_some((receivers, files))
}

/// A new folder each drop's promised files are written into, so that names never collide.
fn promised_files_folder() -> PathBuf {
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    let drop = DROPS.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir()
        .join("gpui-promised-files")
        .join(format!("{}-{drop}", std::process::id()))
}

/// What a drop's promised files came to so far. Every reader of the drop holds it, so it
/// is let go of once the system let go of them all: if that comes before as many files
/// as were counted (a source that writes fewer than its types said, or none), it says
/// where those written are then, and nothing waits for the rest.
struct Reception {
    paths: Vec<PathBuf>,
    remaining: usize,
    writer: Option<PromisedFilesWriter>,
}

impl Reception {
    fn new(count: usize, writer: PromisedFilesWriter) -> Self {
        Self {
            paths: Vec::new(),
            remaining: count,
            writer: Some(writer),
        }
    }

    /// One file written at `path`, or one that failed (`None`).
    fn receive(&mut self, path: Option<PathBuf>) {
        self.paths.extend(path);
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining == 0 {
            self.finish();
        }
    }

    fn finish(&mut self) {
        if let Some(writer) = self.writer.take() {
            writer.finish(mem::take(&mut self.paths));
        }
    }
}

impl Drop for Reception {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Asks the sources of `drop` to write their files, off the main thread, and says
/// where they are once every one was written or failed, or once the system let go of
/// every reader. The folder they are written into goes once the promise is dropped.
pub(crate) fn receive_promised_files(drop: PromisedDrop) {
    let PromisedDrop {
        receivers,
        writer,
        count,
    } = drop;
    let folder = promised_files_folder();
    if let Err(error) = std::fs::create_dir_all(&folder) {
        log::error!("promised files have no folder to go to: {error}");
        writer.finish(Vec::new());
        return;
    }
    writer.keep_in(folder.clone());
    let Some(destination) = NSURL::from_directory_path(&folder) else {
        writer.finish(Vec::new());
        return;
    };
    let state = Arc::new(Mutex::new(Reception::new(count, writer)));
    // SAFETY: the messages below are NSOperationQueue, NSDictionary and
    // NSFilePromiseReceiver API, sent with arguments of the types they declare.
    unsafe {
        let queue: Retained<AnyObject> = msg_send![class!(NSOperationQueue), new];
        let options: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
        let receiver_count: NSUInteger = msg_send![&*receivers, count];
        for index in 0..receiver_count {
            let receiver: *mut AnyObject = msg_send![&*receivers, objectAtIndex: index];
            let state = state.clone();
            let reader = RcBlock::new(move |file: *mut NSURL, error: *mut NSError| {
                let path = if error.is_null() {
                    file.as_ref().and_then(|file| file.to_file_path())
                } else {
                    None
                };
                state.lock().receive(path);
            });
            let () = msg_send![
                receiver,
                receivePromisedFilesAtDestination: &*destination,
                options: &*options,
                operationQueue: &*queue,
                reader: &*reader
            ];
        }
    }
}

struct FilePromiseIvars {
    promise: FilePromise,
    queue: Retained<AnyObject>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and the class does not
    // implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "GPUIFilePromiseDelegate"]
    #[ivars = FilePromiseIvars]
    struct FilePromiseDelegate;

    unsafe impl NSObjectProtocol for FilePromiseDelegate {}

    // The methods of NSFilePromiseProviderDelegate.
    impl FilePromiseDelegate {
        #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
        fn file_name_for_type(&self, _provider: &AnyObject, _file_type: &NSString) -> Retained<NSString> {
            NSString::from_str(self.ivars().promise.file_name())
        }

        // Called on the queue below, so the promise may block while it writes.
        #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
        fn write_promise(
            &self,
            _provider: &AnyObject,
            url: &NSURL,
            completion_handler: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let written = match url.to_file_path() {
                Some(destination) => self.ivars().promise.write_to(&destination),
                None => Err(anyhow::anyhow!("the destination is no file")),
            };
            match written {
                Ok(()) => completion_handler.call((ptr::null_mut(),)),
                Err(error) => {
                    log::error!("a promised file was not written: {error:#}");
                    let domain = NSString::from_str("gpui.file-promise");
                    let error = NSError::new(1, &domain);
                    completion_handler.call((Retained::as_ptr(&error).cast_mut(),));
                }
            }
        }

        #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
        fn operation_queue(&self, _provider: &AnyObject) -> Retained<AnyObject> {
            self.ivars().queue.clone()
        }
    }
);

impl FilePromiseDelegate {
    fn new(promise: FilePromise) -> Retained<Self> {
        // SAFETY: `new` answers a retained, empty operation queue.
        let queue: Retained<AnyObject> = unsafe { msg_send![class!(NSOperationQueue), new] };
        let this = Self::alloc().set_ivars(FilePromiseIvars { promise, queue });
        // SAFETY: `NSObject`'s `init` is its designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// The uniform type of a file named `file_name`, by its extension; plain data when the
/// system has none for it.
fn file_type_for(file_name: &str) -> Retained<NSString> {
    let extension = Path::new(file_name)
        .extension()
        .and_then(|extension| extension.to_str());
    if let (Some(extension), Some(type_class)) = (extension, AnyClass::get(c"UTType")) {
        let extension = NSString::from_str(extension);
        // SAFETY: UTType (macOS 11) answers an optional type for an extension, and every
        // type has an identifier.
        let found: Option<Retained<AnyObject>> =
            unsafe { msg_send![type_class, typeWithFilenameExtension: &*extension] };
        if let Some(found) = found {
            let identifier: Retained<NSString> = unsafe { msg_send![&*found, identifier] };
            return identifier;
        }
    }
    NSString::from_str("public.data")
}

/// An `NSFilePromiseProvider` for `promise`, to be written to a dragging pasteboard.
pub(crate) fn file_promise_provider(promise: &FilePromise) -> Retained<AnyObject> {
    let delegate = FilePromiseDelegate::new(promise.clone());
    let file_type = file_type_for(promise.file_name());
    // SAFETY: NSFilePromiseProvider (macOS 10.12) is created with a file type and a delegate.
    unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class!(NSFilePromiseProvider), alloc];
        let provider: Retained<AnyObject> = msg_send![
            allocated,
            initWithFileType: &*file_type,
            delegate: &*delegate
        ];
        // The provider holds its delegate weakly; its user info keeps it as long as the provider.
        let () = msg_send![&*provider, setUserInfo: &*delegate];
        provider
    }
}

#[cfg(test)]
mod tests {
    use super::Reception;
    use futures::FutureExt as _;
    use gpui::PromisedFiles;
    use std::path::PathBuf;

    fn resolved(files: &PromisedFiles) -> Option<Vec<PathBuf>> {
        files.paths().now_or_never()
    }

    #[test]
    fn promised_files_resolve_once_each_was_written_or_failed() {
        let (files, writer) = PromisedFiles::new(3);
        let mut reception = Reception::new(3, writer);
        reception.receive(Some(PathBuf::from("/promised/a.png")));
        reception.receive(None);
        assert_eq!(resolved(&files), None);
        reception.receive(Some(PathBuf::from("/promised/b.png")));
        let written = vec![
            PathBuf::from("/promised/a.png"),
            PathBuf::from("/promised/b.png"),
        ];
        assert_eq!(resolved(&files), Some(written));
    }

    #[test]
    fn promised_files_resolve_to_those_written_when_the_system_lets_go_of_the_readers_early() {
        let (files, writer) = PromisedFiles::new(2);
        let mut reception = Reception::new(2, writer);
        reception.receive(Some(PathBuf::from("/promised/a.png")));
        assert_eq!(resolved(&files), None);
        drop(reception);
        assert_eq!(
            resolved(&files),
            Some(vec![PathBuf::from("/promised/a.png")])
        );
    }

    #[test]
    fn promised_files_written_beyond_the_count_change_nothing_resolved() {
        let (files, writer) = PromisedFiles::new(1);
        let mut reception = Reception::new(1, writer);
        reception.receive(Some(PathBuf::from("/promised/a.png")));
        reception.receive(Some(PathBuf::from("/promised/b.png")));
        drop(reception);
        assert_eq!(
            resolved(&files),
            Some(vec![PathBuf::from("/promised/a.png")])
        );
    }

    #[test]
    fn promised_files_none_written_resolve_to_none() {
        let (files, writer) = PromisedFiles::new(1);
        drop(Reception::new(1, writer));
        assert_eq!(resolved(&files), Some(Vec::new()));
    }
}

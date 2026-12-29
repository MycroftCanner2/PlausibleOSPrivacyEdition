//! PDFKit owns the printable view. AppKit owns the modal Print sheet,
//! including its Preview and Save as PDF actions. Only show() can run it.
use std::{
    cell::RefCell,
    ffi::{CString, c_void},
    ptr,
    sync::OnceLock,
};

use core_graphics_types::geometry::{CGRect, CGSize};
use objc::{
    declare::ClassDecl,
    msg_send,
    rc::{StrongPtr, autoreleasepool},
    runtime::{BOOL, Class, NO, Object, Sel, YES},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::appkit::{self, Native, sel};
use crate::printing::{MAX_PAGES, PrintDocument};

type Id = *mut Object;

// A direct reference keeps PDFKit linked even with dead-code stripping.
#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {
    #[link_name = "OBJC_CLASS_$_PDFDocument"]
    static PDF_DOCUMENT: Class;
}

const LETTER: CGSize = CGSize {
    width: 612.,
    height: 792.,
};
const MEDIA_BOX: isize = 0; // PDFDisplayBox.kPDFDisplayBoxMediaBox
const SCALE_DOWN: isize = 2; // PDFPrintScalingMode.kPDFPrintPageScaleDownToFit

const RESPONSE_OK: isize = 1; // NSModalResponseOK / NSPageLayoutResultChanged

fn require_idle() -> Result<(), String> {
    // SAFETY: Check the calling thread before accessing any AppKit objects.
    unsafe {
        let main: BOOL = msg_send![Class::get("NSThread").unwrap(), isMainThread];
        if main != YES {
            return Err("Printing requires the AppKit main thread.".into());
        }
        let current: Id = msg_send![Class::get("NSPrintOperation").unwrap(), currentOperation];
        if !current.is_null() {
            return Err("A print operation is already in progress.".into());
        }
    }
    Ok(())
}

thread_local! {
    // Session-local. Neither page setup nor printing edits sharedPrintInfo.
    static ACCEPTED: RefCell<Option<StrongPtr>> = const { RefCell::new(None) };
}

enum Settings {
    Session,
    Diagnostic,
}

impl Settings {
    /// The layout panel mutates its print info while it is open, even on
    /// Cancel. Always give it an independent copy. The print panel gets
    /// another copy so per-job choices do not overwrite Print Setup.
    fn draft(self) -> Result<StrongPtr, String> {
        // SAFETY: Only NSPrintInfo instances enter ACCEPTED. Both new and
        // copy return a +1 object. No retained borrow crosses a sheet call.
        unsafe {
            if matches!(self, Self::Session)
                && let Some(accepted) = ACCEPTED.with_borrow(Clone::clone)
            {
                let copy: Id = msg_send![*accepted, copy];
                if copy.is_null() {
                    return Err("Cannot copy page settings.".into());
                }
                return Ok(StrongPtr::new(copy));
            }
            let info: Id = msg_send![Class::get("NSPrintInfo").unwrap(), new];
            if info.is_null() {
                return Err("AppKit could not create print settings.".into());
            }
            let info = StrongPtr::new(info);
            let _: () = msg_send![*info, setPaperSize:LETTER];
            Ok(info)
        }
    }
}

struct Prepared {
    operation: StrongPtr,
    _pdf: StrongPtr,
    _data: StrongPtr,
    pages: usize,
    started: bool,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if self.started {
            // AppKit clears currentOperation when a modal operation completes.
            return;
        }
        // SAFETY: An unrun operation may be current on its creating thread.
        // Only detach our own diagnostic or aborted operation.
        unsafe {
            let class = Class::get("NSPrintOperation").unwrap();
            let current: Id = msg_send![class, currentOperation];
            if current == *self.operation {
                let _: () = msg_send![class, setCurrentOperation:ptr::null_mut::<Object>()];
            }
        }
    }
}

fn prepare(document: &PrintDocument, settings: Settings) -> Result<Prepared, String> {
    let title = CString::new(document.title.as_bytes()).map_err(|_| "Invalid print title")?;
    if !document.pdf.starts_with(b"%PDF-") {
        return Err("The print document is not a PDF.".into());
    }

    // SAFETY: AppKit work is restricted to the main thread. NSData copies
    // the Rust buffer. Keep the copy alive through PDFKit's lazy page reads.
    // NSPrintOperation copies its own NSPrintInfo.
    unsafe {
        require_idle()?;
        let data: Id = msg_send![Class::get("NSData").unwrap(),
            dataWithBytes:document.pdf.as_ptr() length:document.pdf.len()];
        if data.is_null() {
            return Err("Unable to copy the print data.".into());
        }
        let pdf: Id = msg_send![&PDF_DOCUMENT, alloc];
        let pdf: Id = msg_send![pdf, initWithData:data];
        if pdf.is_null() {
            return Err("PDFKit could not open this print document.".into());
        }
        let pdf = StrongPtr::new(pdf);
        let allowed: BOOL = msg_send![*pdf, allowsPrinting];
        let count: usize = msg_send![*pdf, pageCount];
        if allowed != YES || !(1..=MAX_PAGES).contains(&count) {
            return Err(format!("Invalid or unprintable PDF ({count} pages)."));
        }
        for i in 0..count {
            let page: Id = msg_send![*pdf, pageAtIndex:i];
            if page.is_null() {
                return Err(format!("Missing PDF page {}.", i + 1));
            }
            let rect: CGRect = msg_send![page, boundsForBox:MEDIA_BOX];
            let rotation: isize = msg_send![page, rotation];
            if rotation != 0
                || rect.origin.x != 0.
                || rect.origin.y != 0.
                || rect.size.width != LETTER.width
                || rect.size.height != LETTER.height
            {
                return Err(format!(
                    "Expected a portrait US Letter page at page {}.",
                    i + 1
                ));
            }
        }

        // Page geometry above describes the input PDF, independent of the
        // destination sheet dimensions chosen in Print Setup.
        let info = settings.draft()?;
        let operation: Id = msg_send![*pdf, printOperationForPrintInfo:*info
            scalingMode:SCALE_DOWN autoRotate:YES];
        if operation.is_null() {
            return Err("PDFKit could not prepare the print operation.".into());
        }
        let job = Prepared {
            operation: StrongPtr::retain(operation),
            _pdf: pdf,
            _data: StrongPtr::retain(data),
            pages: count,
            started: false,
        };
        let _: () = msg_send![operation, setJobTitle:appkit::string(&title)];
        let _: () = msg_send![operation, setShowsPrintPanel:YES];
        let _: () = msg_send![operation, setShowsProgressPanel:YES];
        let _: () = msg_send![operation, setCanSpawnSeparateThread:NO];
        let copying: BOOL = msg_send![operation, isCopyingOperation];
        let panel: BOOL = msg_send![operation, showsPrintPanel];
        let progress: BOOL = msg_send![operation, showsProgressPanel];
        if copying != NO || panel != YES || progress != YES {
            return Err("Printing requires an interactive print panel.".into());
        }
        Ok(job)
    }
}

/// Main-thread diagnostic. No window, sheet, run selector or spooling.
pub(super) fn inspect(document: &PrintDocument) -> Result<usize, String> {
    let pages = autoreleasepool(|| prepare(document, Settings::Diagnostic).map(|job| job.pages))?;
    // SAFETY: prepare verified both main-thread access and an empty slot
    // on entry. Check after releasing the job and draining its pool.
    let current: Id =
        unsafe { msg_send![Class::get("NSPrintOperation").unwrap(), currentOperation] };
    if !current.is_null() {
        return Err("An unrun print operation remained current.".into());
    }
    Ok(pages)
}

// A class object is an immortal delegate, so no delegate instance needs
// to release itself from inside its own completion callback.
fn completion_delegate() -> Result<&'static Class, String> {
    static DELEGATE: OnceLock<Option<&Class>> = OnceLock::new();
    DELEGATE
        .get_or_init(|| {
            let mut decl = ClassDecl::new("PlausibleOSPrintCompletion", Class::get("NSObject")?)?;
            // SAFETY: Signature specified by NSPrintOperation.h, including BOOL
            // and the opaque pointer passed through by runOperationModalForWindow.
            unsafe {
                decl.add_class_method(
                    sel!(printOperationDidRun:success:contextInfo:),
                    completed as extern "C" fn(&Class, Sel, Id, BOOL, *mut c_void),
                );
                // NSPageLayout.h uses NSInteger for returnCode, not BOOL.
                decl.add_class_method(
                    sel!(pageLayoutDidEnd:returnCode:contextInfo:),
                    setup_completed as extern "C" fn(&Class, Sel, Id, isize, *mut c_void),
                );
            }
            Some(decl.register())
        })
        .ok_or_else(|| "Unable to register the print completion handler.".into())
}

struct Context {
    _job: Prepared,
    _window: StrongPtr,
}

extern "C" fn completed(_: &Class, _: Sel, _: Id, _: BOOL, context: *mut c_void) {
    // SAFETY: AppKit returns this allocation exactly once on completion,
    // including cancellation. The native panel handles printer errors.
    if !context.is_null() {
        unsafe {
            drop(Box::from_raw(context.cast::<Context>()));
        }
    }
    appkit::send(Native::PrintDone);
}

fn sheet_parent(window: &Window) -> Result<StrongPtr, String> {
    if cfg!(test) || window.is_visible() != Some(true) {
        return Err("Printing requires a visible document window.".into());
    }
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("Printing requires an AppKit window.".into());
    };
    require_idle()?;
    // SAFETY: winit lends this NSView while its window is live. Keep a
    // strong reference to the parent until AppKit completes the sheet.
    unsafe {
        let view = handle.ns_view.as_ptr().cast::<Object>();
        let parent: Id = msg_send![view, window];
        if parent.is_null() {
            return Err("The document window is no longer available.".into());
        }
        let sheet: Id = msg_send![parent, attachedSheet];
        if !sheet.is_null() {
            return Err("Close the current sheet before printing.".into());
        }
        Ok(StrongPtr::retain(parent))
    }
}

struct SetupContext {
    draft: StrongPtr,
    _layout: StrongPtr,
    _window: StrongPtr,
}

extern "C" fn setup_completed(_: &Class, _: Sel, _: Id, result: isize, context: *mut c_void) {
    if !context.is_null() {
        // SAFETY: beginSheetWithPrintInfo returns our context exactly once.
        // Everything except an explicitly accepted draft is released here.
        let pending = unsafe { Box::from_raw(context.cast::<SetupContext>()) };
        if result == RESPONSE_OK {
            ACCEPTED.with(|slot| slot.replace(Some(pending.draft)));
        }
    }
    appkit::send(Native::PrintDone);
}

/// Only edits paper, orientation, scale and related page settings. This
/// path never creates a print operation or changes the system defaults.
pub(super) fn setup(window: &Window) -> Result<(), String> {
    autoreleasepool(|| {
        let parent = sheet_parent(window)?;
        let delegate = completion_delegate()?;
        let draft = Settings::Session.draft()?;
        // SAFETY: The delegate is an immortal class. The callback owns the
        // retained NSPageLayout, its working copy and the parent window.
        unsafe {
            let layout: Id = msg_send![Class::get("NSPageLayout").unwrap(), pageLayout];
            if layout.is_null() {
                return Err("The Mac Page Setup sheet is unavailable.".into());
            }
            let info = *draft;
            let window = *parent;
            let context = Box::into_raw(Box::new(SetupContext {
                draft,
                _layout: StrongPtr::retain(layout),
                _window: parent,
            }))
            .cast::<c_void>();
            let _: () = msg_send![layout, beginSheetWithPrintInfo:info
                modalForWindow:window delegate:delegate
                didEndSelector:sel!(pageLayoutDidEnd:returnCode:contextInfo:)
                contextInfo:context];
        }
        Ok(())
    })
}

pub(super) fn show(window: &Window, document: &PrintDocument) -> Result<(), String> {
    autoreleasepool(|| {
        let parent = sheet_parent(window)?;
        let mut job = prepare(document, Settings::Session)?;
        let delegate = completion_delegate()?;
        // SAFETY: Keep the operation, its PDF and the parent window alive
        // until the documented delegate callback consumes the allocation.
        unsafe {
            let operation = *job.operation;
            let panel: Id = msg_send![operation, printPanel];
            if panel.is_null() {
                return Err("The Mac print panel is unavailable.".into());
            }
            let parent_window = *parent;
            job.started = true;
            let context = Box::into_raw(Box::new(Context {
                _job: job,
                _window: parent,
            }))
            .cast::<c_void>();
            let _: () = msg_send![operation, runOperationModalForWindow:parent_window
                delegate:delegate didRunSelector:sel!(printOperationDidRun:success:contextInfo:)
                contextInfo:context];
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc::Encode;

    #[test]
    fn delegate_matches_appkit_completion_signature() {
        let class = completion_delegate().unwrap();
        let method = class
            .metaclass()
            .instance_method(sel!(printOperationDidRun:success:contextInfo:))
            .expect("missing print completion method");
        assert_eq!(method.arguments_count(), 5);
        assert_eq!(method.return_type(), <()>::encode());
        assert_eq!(method.argument_type(2), Some(Id::encode()));
        assert_eq!(method.argument_type(3), Some(BOOL::encode()));
        assert_eq!(method.argument_type(4), Some(<*mut c_void>::encode()));
    }

    #[test]
    fn cancellation_and_success_release_all_context_owners() {
        let delegate = completion_delegate().unwrap();
        for success in [NO, YES] {
            // SAFETY: Only an inert NSObject is created. All four slots own
            // the same sentinel so any leaked reference keeps it alive.
            // No NSPrintOperation, printer, panel or window exists here.
            unsafe {
                let raw: Id = msg_send![Class::get("NSObject").unwrap(), new];
                let token = StrongPtr::new(raw);
                let weak = token.weak();
                let context = Box::into_raw(Box::new(Context {
                    _job: Prepared {
                        operation: token.clone(),
                        _pdf: token.clone(),
                        _data: token.clone(),
                        pages: 1,
                        started: true,
                    },
                    _window: token,
                }))
                .cast::<c_void>();
                assert!(!weak.load().is_null());
                let _: () = msg_send![delegate, printOperationDidRun:raw
                    success:success contextInfo:context];
                assert!(weak.load().is_null());
            }
        }
    }

    #[test]
    fn setup_applies_only_accepted_changes_to_session_copies() {
        // Exercise the real NSPrintInfo copy contract and ObjC callback.
        // Inert NSObjects stand in for both the sheet and its parent.
        // No NSPageLayout, NSWindow or NSPrintOperation is constructed.
        autoreleasepool(|| unsafe {
            let delegate = completion_delegate().unwrap();
            let finish = |draft: StrongPtr, code: isize| {
                let raw: Id = msg_send![Class::get("NSObject").unwrap(), new];
                let token = StrongPtr::new(raw);
                let weak = token.weak();
                let context = Box::into_raw(Box::new(SetupContext {
                    draft,
                    _layout: token.clone(),
                    _window: token,
                }))
                .cast::<c_void>();
                let _: () = msg_send![delegate, pageLayoutDidEnd:raw
                    returnCode:code contextInfo:context];
                assert!(weak.load().is_null());
            };
            let values = |info: &StrongPtr| {
                let size: CGSize = msg_send![**info, paperSize];
                let orientation: isize = msg_send![**info, orientation];
                let scale: f64 = msg_send![**info, scalingFactor];
                (size.width, size.height, orientation, scale)
            };
            let first = Settings::Session.draft().unwrap();
            let initial = values(&first);
            // AppKit paper formats round-trip via printer measurement units.
            // Allow 0.01 pt here. Source PDF media boxes remain exact.
            let near = |actual: f64, expected: f64| (actual - expected).abs() < 0.01;
            assert!(near(initial.0, LETTER.width) && near(initial.1, LETTER.height));
            let legal = CGSize {
                width: 612.,
                height: 1008.,
            };
            let _: () = msg_send![*first, setPaperSize:legal];
            let _: () = msg_send![*first, setOrientation:1_isize];
            let _: () = msg_send![*first, setScalingFactor:0.75_f64];
            let accepted = values(&first);
            assert!(near(accepted.0, legal.height) && near(accepted.1, legal.width));
            assert_eq!(accepted.2, 1);
            assert_eq!(accepted.3, 0.75);
            finish(first, RESPONSE_OK);

            let second = Settings::Session.draft().unwrap();
            assert_eq!(values(&second), accepted);
            let _: () = msg_send![*second, setOrientation:0_isize];
            let _: () = msg_send![*second, setPaperSize:LETTER];
            let _: () = msg_send![*second, setScalingFactor:1.25_f64];
            assert_ne!(values(&second), accepted);
            finish(second, 0);
            assert_eq!(values(&Settings::Session.draft().unwrap()), accepted);
            assert_eq!(values(&Settings::Diagnostic.draft().unwrap()), initial);
            ACCEPTED.with(|slot| slot.take());
        });
    }

    #[test]
    fn invalid_documents_are_rejected_before_entering_appkit() {
        for (title, pdf) in [("bad", b"".as_slice()), ("invalid\0name", b"%PDF-1.4")] {
            let doc = PrintDocument {
                title: title.into(),
                pdf: pdf.to_vec(),
            };
            assert!(inspect(&doc).is_err());
        }
    }
}

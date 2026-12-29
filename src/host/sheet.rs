//! Parent the native panels to the Mac window without blocking winit's
//! event handler. AppKit wakes the loop when the user chooses or cancels.
use std::{
    future::Future,
    path::Path,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};

use rfd::AsyncFileDialog;
use winit::window::Window;

use super::appkit::{self, Native};
use crate::api::Input;

struct Completion;
impl Wake for Completion {
    fn wake(self: Arc<Self>) {
        appkit::send(Native::SheetReady);
    }
}

pub(super) struct Sheet(Pin<Box<dyn Future<Output = Input>>>);

impl Sheet {
    pub fn folder(window: &Window) -> Self {
        let dialog = AsyncFileDialog::new()
            .set_parent(window)
            .set_title("Choose Pi workspace");
        Self(Box::pin(async move {
            Input::Opened(dialog.pick_folder().await.map(|f| f.path().to_owned()))
        }))
    }

    pub fn open(window: &Window, extensions: &[&str]) -> Self {
        let mut dialog = AsyncFileDialog::new().set_parent(window).set_title("Open");
        if !extensions.is_empty() {
            dialog = dialog.add_filter("Supported files", extensions);
        }
        Self(Box::pin(async move {
            Input::Opened(dialog.pick_file().await.map(|f| f.path().to_owned()))
        }))
    }

    pub fn save(window: &Window, name: String, mut extensions: Vec<&str>) -> Self {
        prefer_current_type(&name, &mut extensions);
        let mut dialog = AsyncFileDialog::new()
            .set_parent(window)
            .set_title("Save As")
            .set_file_name(name)
            .set_can_create_directories(true);
        for ext in extensions {
            dialog = dialog.add_filter(ext.to_ascii_uppercase(), &[ext]);
        }
        Self(Box::pin(async move {
            Input::Saved(dialog.save_file().await.map(|f| f.path().to_owned()))
        }))
    }

    pub fn poll(&mut self) -> Poll<Input> {
        let waker: Waker = Arc::new(Completion).into();
        self.0.as_mut().poll(&mut Context::from_waker(&waker))
    }
}

fn prefer_current_type(name: &str, extensions: &mut [&str]) {
    let Some(ext) = Path::new(name).extension().and_then(|s| s.to_str()) else {
        return;
    };
    if let Some(index) = extensions.iter().position(|s| s.eq_ignore_ascii_case(ext)) {
        extensions[..=index].rotate_right(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn save_as_preserves_the_supported_type_by_default() {
        let mut formats = ["bmp", "png", "ico"];
        prefer_current_type("test.ICO", &mut formats);
        assert_eq!(formats, ["ico", "bmp", "png"]);
        prefer_current_type("Untitled", &mut formats);
        assert_eq!(formats, ["ico", "bmp", "png"]);
        prefer_current_type("untitled.gif", &mut formats);
        assert_eq!(formats, ["ico", "bmp", "png"]);
    }

    #[test]
    fn cancellation_and_success_keep_their_original_operation() {
        let mut open = Sheet(Box::pin(async { Input::Opened(None) }));
        assert!(matches!(open.poll(), Poll::Ready(Input::Opened(None))));
        let mut save = Sheet(Box::pin(async { Input::Saved(Some("file.bmp".into())) }));
        assert!(
            matches!(save.poll(),Poll::Ready(Input::Saved(Some(p))) if p==Path::new("file.bmp"))
        );
    }
}

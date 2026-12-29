//! The live host has no native audio device. Keep WAV editing and file I/O.
use super::wave::Wave;

pub(super) enum Output {}
impl Output {
    pub fn open(_: &Wave) -> Result<Self, String> {
        Err("Audio playback is unavailable in this host.".into())
    }
    pub fn seek(&self, _: f64) {
        match *self {}
    }
    pub fn play(&self) -> Result<(), String> {
        match *self {}
    }
    pub fn pause(&self) {
        match *self {}
    }
    pub fn position(&self) -> f64 {
        match *self {}
    }
    pub fn playing(&self) -> bool {
        match *self {}
    }
}

pub(super) enum InputDevice {}
impl InputDevice {
    pub fn record(_: f64) -> Result<Self, String> {
        Err("Audio recording is unavailable in this host.".into())
    }
    pub fn poll(&self) -> Option<(f64, u8)> {
        match *self {}
    }
    pub fn finish(self) -> Result<Wave, String> {
        match self {}
    }
}

#[cfg(test)]
pub(super) fn test_file() -> impl std::ops::Deref<Target = std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{fs::DirBuilder, os::unix::fs::DirBuilderExt, path::PathBuf};

    struct TestPath(PathBuf);
    impl std::ops::Deref for TestPath {
        type Target = PathBuf;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }
    impl Drop for TestPath {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = std::fs::remove_dir_all(parent);
            }
        }
    }
    static ID: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("plausible-wave-test-{}-{n}", std::process::id()));
        match DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return TestPath(dir.join("test.wav")),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
}

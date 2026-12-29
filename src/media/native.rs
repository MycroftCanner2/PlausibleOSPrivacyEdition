//! Native replacements for the Win16 wave mapper and MCI driver calls.
//! AVAudioPlayer consumes an in-memory PCM container. Only an explicit
//! Record activation reaches AVCaptureDevice or creates a temporary file.

use super::wave::Wave;
use block::ConcreteBlock;
use objc::{
    msg_send,
    rc::{StrongPtr, autoreleasepool},
    runtime::{BOOL, Class, Object, Sel, YES},
};
use std::{
    ffi::{CString, c_char},
    fs::{self, DirBuilder},
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::PathBuf,
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: *mut Object;
}

type Id = *mut Object;
macro_rules! sel {
    ($name:ident) => { Sel::register(stringify!($name)) };
    ($($name:ident:)+) => { Sel::register(concat!($(stringify!($name),":"),+)) };
}

fn class(name: &str) -> Result<&'static Class, String> {
    Class::get(name).ok_or_else(|| format!("macOS did not provide {name}."))
}

pub(super) struct Output(StrongPtr);
impl Output {
    pub fn open(wave: &Wave) -> Result<Self, String> {
        let bytes = wave.encode();
        // SAFETY: NSData copies the Rust slice. initWithData: returns +1,
        // retained here until Drop stops the player and StrongPtr releases it.
        autoreleasepool(|| unsafe {
            let data: Id =
                msg_send![class("NSData")?,dataWithBytes:bytes.as_ptr() length:bytes.len()];
            if data.is_null() {
                return Err("Cannot allocate audio data.".into());
            }
            let handle: Id = msg_send![class("AVAudioPlayer")?, alloc];
            let player: Id = msg_send![handle,initWithData:data error:ptr::null_mut::<Id>()];
            if player.is_null() {
                return Err("macOS cannot play this wave format.".into());
            }
            Ok(Self(StrongPtr::new(player)))
        })
    }
    pub fn seek(&self, seconds: f64) {
        // SAFETY: self owns a live AVAudioPlayer. NSTimeInterval is double.
        unsafe {
            let _: () = msg_send![*self.0,setCurrentTime:seconds];
        }
    }
    pub fn play(&self) -> Result<(), String> {
        if cfg!(test) {
            return Err("No playback during tests.".into());
        }
        // SAFETY: Only called on the owning app thread with a valid player.
        let started: BOOL = unsafe { msg_send![*self.0, play] };
        if started == YES {
            Ok(())
        } else {
            Err("Cannot start the audio output device.".into())
        }
    }
    pub fn pause(&self) {
        // SAFETY: self holds a retained AVAudioPlayer.
        unsafe {
            let _: () = msg_send![*self.0, pause];
        }
    }
    pub fn position(&self) -> f64 {
        // SAFETY: currentTime is NSTimeInterval (double).
        unsafe { msg_send![*self.0, currentTime] }
    }
    pub fn playing(&self) -> bool {
        // SAFETY: isPlaying is a BOOL property of the retained player.
        let playing: BOOL = unsafe { msg_send![*self.0, isPlaying] };
        playing == YES
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: StrongPtr is still retained here.
        unsafe {
            let _: () = msg_send![*self.0, stop];
        }
    }
}

// AVAudioRecorder writes a native file while recording. Never direct it
// at the source document. Every take owns its own private directory.
struct Take(PathBuf);
impl Take {
    fn create() -> Result<Self, String> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let id = SERIAL.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("plausible-voice-{}-{id}", std::process::id()));
            match DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => return Ok(Self(dir.join("take.wav"))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("Cannot create a private recording folder.".into())
    }
}
impl Drop for Take {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        if let Some(directory) = self.0.parent() {
            let _ = fs::remove_dir(directory);
        }
    }
}

pub(super) struct InputDevice {
    recorder: StrongPtr,
    take: Take,
}

impl InputDevice {
    pub fn record(seconds: f64) -> Result<Self, String> {
        if cfg!(test) {
            return Err("Microphone disabled during tests.".into());
        }
        // SAFETY: The selectors below mirror the macOS AVFoundation declarations.
        // Objects created by alloc/init are adopted by StrongPtr. NSURL copies
        // the native filesystem bytes before the CString goes out of scope.
        autoreleasepool(|| unsafe {
            let bundle: Id = msg_send![class("NSBundle")?, mainBundle];
            let key: Id = msg_send![class("NSString")?,stringWithUTF8String:c"NSMicrophoneUsageDescription".as_ptr()];
            let usage: Id = msg_send![bundle,objectForInfoDictionaryKey:key];
            if usage.is_null() {
                return Err("Open the installed PlausibleOS app to record sound.".into());
            }
            let device = class("AVCaptureDevice")?;
            let status: isize = msg_send![device,authorizationStatusForMediaType:AVMediaTypeAudio];
            match status {
                3 => (),
                0 => {
                    // Ask only from Record. Never begin recording later from
                    // a permission callback after the user may have left.
                    let reply = ConcreteBlock::new(|_: BOOL| {}).copy();
                    let _: () = msg_send![device,requestAccessForMediaType:AVMediaTypeAudio completionHandler:&*reply];
                    return Err("After allowing microphone access, press Record again.".into());
                }
                _ => {
                    return Err(
                        "Enable microphone access for PlausibleOS in System Settings.".into(),
                    );
                }
            }
            let take = Take::create()?;
            let name = CString::new(take.0.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
            let url: Id = msg_send![class("NSURL")?,fileURLWithFileSystemRepresentation:name.as_ptr() as *const c_char isDirectory:objc::runtime::NO relativeToURL:ptr::null_mut::<Object>()];
            if url.is_null() {
                return Err("Cannot create the recording URL.".into());
            }
            let handle: Id = msg_send![class("AVAudioFormat")?, alloc];
            // AVAudioPCMFormatInt16, original CreateDefaultWaveFormat.
            let format: Id = msg_send![handle,initWithCommonFormat:3usize sampleRate:22050.0f64 channels:1u32 interleaved:YES];
            if format.is_null() {
                return Err("The input device cannot record PCM.".into());
            }
            let format = StrongPtr::new(format);
            let handle: Id = msg_send![class("AVAudioRecorder")?, alloc];
            let obj: Id =
                msg_send![handle,initWithURL:url format:*format error:ptr::null_mut::<Id>()];
            if obj.is_null() {
                return Err("Cannot open the audio input device.".into());
            }
            let recorder = StrongPtr::new(obj);
            let _: () = msg_send![*recorder,setMeteringEnabled:YES];
            let ok: BOOL = msg_send![*recorder,recordForDuration:seconds];
            if ok != YES {
                return Err("Cannot start the audio input device.".into());
            }
            Ok(Self { recorder, take })
        })
    }

    pub fn poll(&self) -> Option<(f64, u8)> {
        // SAFETY: Metering was enabled on channel zero and the recorder
        // is retained throughout. currentTime is valid only when recording.
        unsafe {
            let recording: BOOL = msg_send![*self.recorder, isRecording];
            if recording != YES {
                return None;
            }
            let time: f64 = msg_send![*self.recorder, currentTime];
            let _: () = msg_send![*self.recorder, updateMeters];
            let db: f32 = msg_send![*self.recorder,peakPowerForChannel:0usize];
            let peak = (16.0 * 10.0f32.powf(db / 20.0)).clamp(0.0, 16.0) as u8;
            Some((time, peak))
        }
    }

    pub fn finish(self) -> Result<Wave, String> {
        self.stop();
        Wave::read(&self.take.0)
    }
    fn stop(&self) {
        // SAFETY: Stop closes the native output before reading or cleaning up.
        unsafe {
            let _: () = msg_send![*self.recorder, stop];
        }
    }
}
impl Drop for InputDevice {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
impl std::ops::Deref for Take {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

#[cfg(test)]
pub(super) fn test_file() -> impl std::ops::Deref<Target = PathBuf> {
    Take::create().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_decodes_silent_pcm_without_playback_or_capture() {
        let mut wave = Wave::silent(1);
        for (bits, channels) in [(8, 1), (8, 2), (16, 1), (16, 2)] {
            wave.bits = bits;
            wave.channels = channels;
            let output = Output::open(&wave).unwrap();
            // SAFETY: metadata access only. No prepareToPlay or play.
            let duration: f64 = unsafe { msg_send![*output.0, duration] };
            let expected = wave.frames() as f64 / wave.rate as f64;
            assert!((duration - expected).abs() < 1e-6);
            assert!(!output.playing());
        }
    }
}

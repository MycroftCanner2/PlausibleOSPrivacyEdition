//! SONIC/SOUNDREC/SOUNDREC.C SoundRecDlgProc, DoCommand, plus WAVE.C
//! RecordWave, WaveInData, StopWave and UpdateDisplay. The source build
//! uses the compact NEW_STUFF form of DIALOG.DLG. macOS supplies the audio
//! endpoints and file panels. No OLE server or emulated wave driver runs.

use super::{native::InputDevice, wave::Merge, *};
use crate::kernel::write_file;
use std::cell::RefCell;

thread_local! {
    // A copy remains independent of later edits and can be pasted into
    // another Sound Recorder window without replacing the system text.
    static CLIPBOARD: RefCell<Option<Wave>> = const { RefCell::new(None) };
}

struct Recording {
    input: InputDevice,
    start: usize,
    position: usize,
    limit: usize,
    meter: [u8; 131],
}

pub struct SoundRecorder {
    t: Transport,
    controls: Controls,
    recording: Option<Recording>,
    modified: bool,
    confirm: Option<confirm::Confirm>,
}

impl Default for SoundRecorder {
    fn default() -> Self {
        Self {
            t: Transport::default(),
            controls: Controls::new(Panel::Sound),
            recording: None,
            modified: false,
            confirm: None,
        }
    }
}
impl SoundRecorder {
    fn record(&mut self) -> Result<(), String> {
        self.t.stop();
        // WAVE.C RecordWave adds up to one minute at the current position.
        let start = self.t.frame;
        let samples = self
            .t
            .wave
            .at_ms(60_000)
            .min(self.t.wave.capacity_frames().saturating_sub(start));
        if samples < self.t.wave.rate {
            return Err("Not enough space to record another second.".into());
        }
        let input = InputDevice::record(samples as f64 / self.t.wave.rate as f64)?;
        self.recording = Some(Recording {
            input,
            start,
            position: start,
            limit: start + samples,
            meter: [0; 131],
        });
        self.controls.focus(Cmd::Stop);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        self.t.stop();
        if let Some(take) = self.recording.take() {
            let wave = take.input.finish()?;
            let frames = scale(wave.frames(), self.t.wave.rate, wave.rate);
            if self.t.wave.merge(&wave, take.start, Merge::Record)? {
                self.modified = true;
                self.t.frame = (take.start + frames).min(self.t.wave.frames());
            }
            self.controls.focus(Cmd::Record);
        } else if self.t.wave.frames() > 0 {
            self.controls.focus(Cmd::Play);
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<(), String> {
        if self.t.poll(false) {
            self.controls.focus(Cmd::Play);
        }
        if let Some(take) = &mut self.recording {
            if let Some((seconds, level)) = take.input.poll() {
                take.position = take
                    .start
                    .saturating_add((seconds * self.t.wave.rate as f64).round() as usize)
                    .min(take.limit);
                take.meter.rotate_left(1);
                take.meter[130] = level;
            } else {
                self.stop()?;
            }
        }
        Ok(())
    }

    fn position(&self) -> (usize, usize) {
        match &self.recording {
            Some(take) => (take.position, take.limit.max(self.t.wave.frames())),
            None => (self.t.frame, self.t.wave.frames()),
        }
    }
    fn buttons(&self) -> impl Fn(Cmd) -> bool + use<> {
        let frame = self.t.frame;
        let frames = self.t.wave.frames();
        let recording = self.recording.is_some();
        let running = recording || self.t.playing();
        move |cmd| match cmd {
            Cmd::Rewind => !recording && frame > 0,
            Cmd::Forward => !recording && frame < frames,
            Cmd::Play => !running && frames > 0,
            Cmd::Stop => running,
            Cmd::Record => !running,
            _ => false,
        }
    }
    fn slider(&self) -> usize {
        let (pos, len) = self.position();
        scale(pos, Panel::Sound.range(), len)
    }

    fn commit_edit(&mut self, cmd: &str) -> Result<(), String> {
        let playing = self.t.output.is_some();
        self.stop()?;
        if cmd == "revert" {
            if let Some(path) = self.t.path.clone() {
                self.load(&path)?;
            }
            return Ok(());
        }
        self.modified |= self.t.wave.effect(cmd, &mut self.t.frame)?;
        if playing && self.t.frame < self.t.wave.frames() {
            self.t.play()?;
            self.controls.focus(Cmd::Stop);
        }
        Ok(())
    }
    fn command(&mut self, cmd: &'static str) -> Result<Action, String> {
        if self.recording.is_some() {
            self.stop()?;
        }
        match cmd {
            "new" | "open" | "save" | "save_as" | "exit" => {
                self.stop()?;
                return Ok(match cmd {
                    "new" => Action::New,
                    "open" => Action::Open,
                    "save" => Action::Save,
                    "save_as" => Action::SaveAs,
                    _ => Action::Close,
                });
            }
            "revert" | "before" | "after" => {
                if cmd == "revert" {
                    self.stop()?;
                } else if self.t.playing() {
                    self.t.pause();
                }
                self.controls.cancel();
                self.confirm = Some(confirm::Confirm::new(cmd, self.t.wave.ms(self.t.frame)));
            }
            "insert" | "mix" => {
                self.stop()?;
                return Ok(Action::Import(cmd));
            }
            "copy" if self.t.wave.frames() > 0 => CLIPBOARD.set(Some(self.t.wave.clone())),
            "paste" | "paste_mix" => {
                self.stop()?;
                let mode = if cmd == "paste" {
                    Merge::Insert
                } else {
                    Merge::Mix
                };
                CLIPBOARD.with_borrow(|copied| -> Result<(), String> {
                    if let Some(wave) = copied {
                        self.modified |= self.t.wave.merge(wave, self.t.frame, mode)?;
                        self.controls.focus(Cmd::Play);
                    }
                    Ok(())
                })?;
            }
            "louder" | "quieter" | "faster" | "slower" | "echo" | "reverse" => {
                self.commit_edit(cmd)?
            }
            "about" => {
                let wave = &self.t.wave;
                let size = wave.frames() * wave.channels * wave.bits / 8;
                let about = format!("Sound Recorder\n{}\n{size} bytes", wave.info());
                return Ok(Action::Message("Sound Recorder".into(), about));
            }
            "help" | "search" | "usage" => {
                let help = concat!(
                    "Open an 8-bit or 16-bit PCM WAV or click the microphone to record up to ",
                    "60 seconds. Recording starts at the slider and stops on loss of focus.\n",
                    "Use Edit to insert, mix or trim. Copy and paste work between Sound ",
                    "Recorder windows.\nSave writes PCM sound only. Use Save As to preserve ",
                    "original metadata.",
                );
                return Ok(Action::Message("Sound Recorder Help".into(), help.into()));
            }
            _ => (),
        }
        Ok(Action::None)
    }
    fn dispatch(&mut self, e: Event) -> Result<Action, String> {
        if let Some(box_) = &mut self.confirm {
            if let Some(accepted) = box_.input(e) {
                let command = box_.command;
                self.confirm = None;
                if accepted {
                    self.commit_edit(command)?;
                } else if self.t.paused {
                    self.t.play()?;
                }
            }
            return Ok(Action::None);
        }
        match e {
            Event::Tick(_) => self.poll()?,
            Event::Blur if self.recording.is_some() => self.stop()?,
            Event::Command(cmd) => return self.command(cmd),
            Event::Key(Key::F(1), _) => return self.command("help"),
            Event::Key(Key::Insert, m) if m.shift => return self.command("paste"),
            Event::Key(Key::Insert, m) if m.shortcut() => return self.command("copy"),
            Event::Key(Key::Char(ch), m) if m.shortcut() => {
                let cmd = match ch {
                    'o' => "open",
                    'n' => "new",
                    's' if m.shift => "save_as",
                    's' => "save",
                    'c' => "copy",
                    'v' => "paste",
                    _ => return Ok(Action::None),
                };
                return self.command(cmd);
            }
            _ => (),
        }
        let was_tracking = self.controls.tracking();
        let request = self.controls.event(e, self.slider(), self.buttons());
        // SOUNDREC.C WM_HSCROLL Pause(TRUE) then Pause(FALSE) on
        // SB_ENDSCROLL. Only playback resumes, never the microphone.
        if !was_tracking && self.controls.tracking() && self.t.playing() {
            self.t.pause();
        }
        match request {
            Request::Button(Cmd::Stop) => self.stop()?,
            _ if self.recording.is_some() => (),
            Request::Button(Cmd::Record) => self.record()?,
            Request::Button(Cmd::Rewind) => {
                self.t.seek(0);
                self.controls.focus(Cmd::Forward);
            }
            Request::Button(Cmd::Forward) => {
                self.t.seek(self.t.wave.frames());
                self.controls.focus(Cmd::Rewind);
            }
            Request::Button(Cmd::Play) => {
                self.t.play()?;
                self.controls.focus(Cmd::Stop);
            }
            Request::Step(delta) => {
                let wave = &self.t.wave;
                self.t.seek(step(
                    self.t.frame,
                    delta,
                    wave.at_ms(100),
                    wave.at_ms(1000),
                    wave.frames(),
                ));
            }
            Request::Seek(slider) => {
                self.t
                    .seek(scale(slider, self.t.wave.frames(), Panel::Sound.range()))
            }
            _ => (),
        }
        if was_tracking && !self.controls.tracking() && self.t.paused {
            if self.t.frame == self.t.wave.frames() {
                self.t.stop();
            } else {
                self.t.play()?;
            }
        }
        Ok(Action::None)
    }
}

fn seconds(ms: usize) -> String {
    format!("{}.{:02} sec.", ms / 1000, (ms / 10) % 100)
}

impl App for SoundRecorder {
    fn title(&self) -> String {
        let label = if self.recording.is_some() {
            "Recording"
        } else {
            "Sound Recorder"
        };
        format!("{label} - {}", self.t.name())
    }
    fn menus(&self) -> Vec<Menu> {
        let has_audio = self.t.wave.frames() > 0;
        let paste = CLIPBOARD.with_borrow(Option::is_some);
        let button = |label, cmd| Item::new(label, cmd).enabled(has_audio);
        vec![
            (
                "&File",
                vec![
                    Item::new("&New", "new"),
                    Item::new("&Open...", "open"),
                    Item::new("&Save", "save").enabled(has_audio || self.dirty()),
                    Item::new("Save &As...", "save_as").enabled(has_audio || self.dirty()),
                    Item::new("&Revert...", "revert")
                        .enabled(self.modified && self.t.path.is_some()),
                    Item::sep(),
                    Item::new("E&xit", "exit"),
                ],
            ),
            (
                "&Edit",
                vec![
                    button("&Copy\tCtrl+C", "copy"),
                    Item::new("&Paste Insert\tCtrl+V", "paste").enabled(paste),
                    Item::new("Paste Mi&x", "paste_mix").enabled(paste),
                    Item::sep(),
                    Item::new("&Insert File...", "insert"),
                    Item::new("&Mix with File...", "mix"),
                    Item::sep(),
                    Item::new("Delete &Before Current Position", "before")
                        .enabled(self.t.frame > 0),
                    Item::new("Delete &After Current Position", "after")
                        .enabled(self.t.frame < self.t.wave.frames()),
                ],
            ),
            (
                "Effect&s",
                vec![
                    button("&Increase Volume (by 25%)", "louder"),
                    button("&Decrease Volume", "quieter"),
                    Item::sep(),
                    button("I&ncrease Speed (by 100%)", "faster"),
                    button("D&ecrease Speed", "slower"),
                    Item::sep(),
                    button("&Add Echo", "echo"),
                    button("&Reverse", "reverse"),
                ],
            ),
            help("&About Sound Recorder..."),
        ]
    }
    fn draw(&self, c: &mut Canvas, r: Rect, active: bool, _: u64) {
        c.fill(r, sys(15));
        let p = |x, y, w, h| Rect::new(r.x + x, r.y + y, w, h);
        let (position, length) = self.position();
        for (x, label, frame) in [(11, "Position:", position), (235, "Length:", length)] {
            controls::shadow(c, p(x, 7, 70, 37));
            controls::text(c, p(x + 3, 11, 63, 16), label);
            controls::text(c, p(x + 3, 28, 63, 13), &seconds(self.t.wave.ms(frame)));
        }
        let scope = p(91, 7, 133, 37);
        controls::shadow(c, scope);
        let area = scope.inset(1);
        c.fill(area, BLACK);
        let bars = if let Some(take) = &self.recording {
            take.meter.to_vec()
        } else {
            self.t
                .wave
                .bars(position, area.w as usize, self.t.playing())
        };
        for (i, &level) in bars.iter().enumerate() {
            let h = i32::from(level);
            c.fill(
                Rect::new(area.x + i as i32, area.y + area.h / 2 - h, 1, h * 2 + 1),
                0x00ff00,
            );
        }
        self.controls
            .draw(c, r, active, self.slider(), self.buttons());
    }
    fn inactive_title(&self) -> bool {
        self.confirm.is_some()
    }
    fn overlay(&self, c: &mut Canvas, client: Rect, _: u64) {
        if let Some(dialog) = &self.confirm {
            dialog.draw(c, client);
        }
    }
    fn event(&mut self, e: Event, _: i32, _: i32) -> Action {
        self.dispatch(e)
            .unwrap_or_else(|message| Action::Message("Sound Recorder".into(), message))
    }
    fn dirty(&self) -> bool {
        self.modified || self.recording.is_some()
    }
    fn path(&self) -> Option<&Path> {
        self.t.path.as_deref()
    }
    fn filename(&self) -> String {
        if self.t.path.is_some() {
            self.t.name()
        } else {
            "Untitled.wav".into()
        }
    }
    fn extensions(&self) -> Vec<&'static str> {
        vec!["wav"]
    }
    fn new_document(&mut self) {
        *self = Self::default();
    }
    fn load(&mut self, path: &Path) -> Result<(), String> {
        self.stop()?;
        self.t.load(path)?;
        self.modified = false;
        self.confirm = None;
        self.controls.cancel();
        self.controls.focus(if self.t.wave.frames() > 0 {
            Cmd::Play
        } else {
            Cmd::Record
        });
        Ok(())
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        self.stop()?;
        write_file(path, &self.t.wave.encode())?;
        self.t.path = Some(path.into());
        self.modified = false;
        Ok(())
    }
    fn import(&mut self, operation: &str, path: &Path) -> Result<(), String> {
        let mode = match operation {
            "mix" => Merge::Mix,
            "insert" => Merge::Insert,
            _ => return Err("Unknown sound operation.".into()),
        };
        self.stop()?;
        self.modified |= self.t.wave.merge(&Wave::read(path)?, self.t.frame, mode)?;
        self.controls.focus(Cmd::Play);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound() -> SoundRecorder {
        let mut app = SoundRecorder::default();
        app.t.wave = Wave::silent(2);
        app
    }

    #[test]
    fn scroll_trim_confirm_then_revert_preserves_saved_document() {
        let temp = native::test_file();
        let mut app = sound();
        app.save(&temp).unwrap();
        assert!(!app.dirty());
        app.dispatch(Event::Key(Key::PageDown, Mods::default()))
            .unwrap();
        assert_eq!(app.t.frame, 22050);
        app.command("before").unwrap();
        app.dispatch(Event::Key(Key::Escape, Mods::default()))
            .unwrap();
        assert_eq!(app.t.wave.frames(), 44100);
        assert!(!app.dirty());
        app.command("before").unwrap();
        app.dispatch(Event::Key(Key::Enter, Mods::default()))
            .unwrap();
        assert_eq!(app.t.wave.frames(), 22050);
        assert_eq!(app.t.frame, 0);
        assert!(app.dirty());
        app.command("revert").unwrap();
        app.dispatch(Event::Key(Key::Enter, Mods::default()))
            .unwrap();
        assert_eq!(app.t.wave.frames(), 44100);
        assert!(!app.dirty());
    }

    #[test]
    fn invalid_load_and_failed_save_preserve_modified_sound() {
        let temp = native::test_file();
        write_file(&temp, b"RIFF").unwrap();
        let mut app = sound();
        app.command("faster").unwrap();
        assert!(app.load(&temp).is_err());
        assert!(app.save(temp.parent().unwrap()).is_err());
        assert_eq!(app.t.wave.frames(), 22050);
        assert!(app.dirty());
        assert!(app.path().is_none());
    }

    #[test]
    fn copy_survives_new_document_and_import_is_distinct_from_open() {
        let temp = native::test_file();
        let mut a = sound();
        let mut b = SoundRecorder::default();
        a.command("copy").unwrap();
        a.command("faster").unwrap();
        a.save(&temp).unwrap();
        a.new_document();
        b.command("paste").unwrap();
        assert!(b.dirty());
        assert_eq!(b.t.wave.frames(), 44100);
        assert!(matches!(b.command("insert"), Ok(Action::Import("insert"))));
        b.import("insert", &temp).unwrap();
        assert_eq!(b.t.wave.frames(), 66150);
        b.import("mix", &temp).unwrap();
        assert_eq!(b.t.wave.frames(), 66150);
        assert!(b.path().is_none());
        b.save(&temp).unwrap();
        assert_eq!(Wave::read(&temp).unwrap(), b.t.wave);
        assert_eq!(b.path(), Some(temp.as_path()));
        assert!(!b.dirty());
        CLIPBOARD.set(None);
    }

    #[test]
    fn record_requires_a_complete_click_on_the_microphone() {
        let mut app = SoundRecorder::default();
        let m = Mods::default();
        for event in [
            Event::Tick(10),
            Event::Key(Key::Enter, m),
            Event::Key(Key::Space, m),
            Event::Command("record"),
            Event::Up(261, 81, Mouse::Left, m),
            Event::Down(261, 81, Mouse::Left, m, 1),
            Event::Blur,
            Event::Up(261, 81, Mouse::Left, m),
            Event::Down(261, 81, Mouse::Left, m, 1),
            Event::Up(0, 0, Mouse::Left, m),
        ] {
            assert!(matches!(app.dispatch(event), Ok(Action::None)));
        }
        assert!(app.recording.is_none());
        assert!(!app.dirty());
        // Exercise the control alone, without ever calling the input API.
        let mut controls = Controls::new(Panel::Sound);
        assert_eq!(
            controls.event(Event::Down(261, 81, Mouse::Left, m, 1), 0, app.buttons()),
            Request::None
        );
        assert_eq!(
            controls.event(Event::Up(261, 81, Mouse::Left, m), 0, app.buttons()),
            Request::Button(Cmd::Record)
        );
    }
}

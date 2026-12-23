use serde::{Deserialize, Deserializer, Serialize};
pub const RATE: u32 = 48_000;
pub const BLOCK: usize = 480;
pub type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum PlayMode {
    #[default]
    Restart,
    Overlap,
    Toggle,
    Loop,
}
impl PlayMode {
    pub const ALL: [Self; 4] = [Self::Restart, Self::Overlap, Self::Toggle, Self::Loop];
    pub fn label(self) -> &'static str {
        match self {
            Self::Restart => "Restart",
            Self::Overlap => "Overlap",
            Self::Toggle => "Toggle",
            Self::Loop => "Loop",
        }
    }
}
/// A Win32 virtual-key chord with independently selected modifier flags.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub vk: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}
impl Default for Shortcut {
    fn default() -> Self {
        Self {
            vk: 0x31,
            ctrl: true,
            alt: false,
            shift: false,
            win: false,
        }
    }
}
impl Shortcut {
    pub fn new(vk: u32) -> Self {
        Self {
            vk,
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
        }
    }
    pub fn label(self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        if self.win {
            s.push_str("Win+");
        }
        s.push_str(&key_label(self.vk));
        s
    }
    pub fn valid(self) -> bool {
        // Exclude mouse buttons, modifier-only keys and unknown/out-of-range codes.
        (0x08..=0xFE).contains(&self.vk)
            && !matches!(
                self.vk,
                0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0x7B | 0xA0..=0xA5 | 0xE7
            )
    }
}
pub fn key_label(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => return char::from_u32(vk).unwrap_or('?').to_string(),
        0x60..=0x69 => return format!("Numpad {}", vk - 0x60),
        0x70..=0x87 => return format!("F{}", vk - 0x70 + 1),
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x14 => "Caps Lock",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5D => "Menu",
        0x6A => "Numpad *",
        0x6B => "Numpad +",
        0x6D => "Numpad -",
        0x6E => "Numpad .",
        0x6F => "Numpad /",
        0x90 => "Num Lock",
        0x91 => "Scroll Lock",
        0xAD => "Mute media",
        0xAE => "Volume down",
        0xAF => "Volume up",
        0xB0 => "Next track",
        0xB1 => "Previous track",
        0xB2 => "Media stop",
        0xB3 => "Media play/pause",
        0xBA => "; / :",
        0xBB => "= / +",
        0xBC => ", / <",
        0xBD => "- / _",
        0xBE => ". / >",
        0xBF => "/ / ?",
        0xC0 => "` / ~",
        0xDB => "[ / {",
        0xDC => "Backslash",
        0xDD => "] / }",
        0xDE => "Quote",
        _ => return format!("VK 0x{vk:02X}"),
    }
    .into()
}
pub fn common_keys() -> Vec<u32> {
    let mut keys = Vec::new();
    keys.extend(0x41..=0x5A);
    keys.extend(0x30..=0x39);
    keys.extend((0x70..=0x87).filter(|k| *k != 0x7B));
    keys.extend(0x60..=0x69);
    keys.extend([
        0x6A, 0x6B, 0x6D, 0x6E, 0x6F, 0x20, 0x0D, 0x09, 0x08, 0x1B, 0x2D, 0x2E, 0x24, 0x23, 0x21,
        0x22, 0x25, 0x26, 0x27, 0x28, 0x2C, 0x13, 0x14, 0x90, 0x91, 0x5D, 0xBA, 0xBB, 0xBC, 0xBD,
        0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE, 0xAD, 0xAE, 0xAF, 0xB0, 0xB1, 0xB2, 0xB3,
    ]);
    keys
}
fn load_shortcut<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Shortcut>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Repr {
        New(Shortcut),
        Old(u32),
    }
    Ok(match Option::<Repr>::deserialize(d)? {
        Some(Repr::New(s)) if s.valid() => Some(s),
        Some(Repr::Old(k)) if (1..=9).contains(&k) => Some(Shortcut {
            vk: 0x30 + k,
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
        }),
        _ => None,
    })
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub name: String,
    pub file: String,
    #[serde(default)]
    pub artwork: Option<String>,
    pub board: String,
    #[serde(default, deserialize_with = "load_shortcut")]
    pub hotkey: Option<Shortcut>,
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub mode: PlayMode,
}
impl Clip {
    pub fn key(&self) -> PadKey {
        PadKey {
            board: self.board.clone(),
            id: self.id.clone(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PadKey {
    pub board: String,
    pub id: String,
}
/// Output transports are independent; existing sessions retain WASAPI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputBackend {
    #[default]
    Wasapi,
    Mme,
    VoicemeeterDirect,
}
impl OutputBackend {
    pub const ALL: [Self; 3] = [Self::Wasapi, Self::Mme, Self::VoicemeeterDirect];
    pub fn label(self) -> &'static str {
        match self {
            Self::Wasapi => "WASAPI",
            Self::Mme => "MME / WinMM",
            Self::VoicemeeterDirect => "Voicemeeter Direct (experimental)",
        }
    }
}
/// Default to the endpoint's actual shared-mode mix format. An explicit rate
/// is an opt-in override for matching an external virtual mixer clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputRate {
    #[default]
    Native,
    WindowsDefault,
    Hz44100,
    Hz48000,
    Hz96000,
    Hz192000,
}
impl OutputRate {
    pub const ALL: [Self; 6] = [
        Self::Native,
        Self::WindowsDefault,
        Self::Hz44100,
        Self::Hz48000,
        Self::Hz96000,
        Self::Hz192000,
    ];
    pub fn hz(self) -> Option<u32> {
        match self {
            Self::Native | Self::WindowsDefault => None,
            Self::Hz44100 => Some(44100),
            Self::Hz48000 => Some(48000),
            Self::Hz96000 => Some(96000),
            Self::Hz192000 => Some(192000),
        }
    }
    pub fn label_for(self, backend: OutputBackend) -> &'static str {
        if self == Self::Native && backend == OutputBackend::Mme {
            "Automatic (48 kHz preferred)"
        } else {
            self.label()
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "Selected endpoint mix format",
            Self::WindowsDefault => "Follow Windows default output",
            Self::Hz44100 => "44,100 Hz",
            Self::Hz48000 => "48,000 Hz",
            Self::Hz96000 => "96,000 Hz",
            Self::Hz192000 => "192,000 Hz",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputBuffer {
    #[default]
    Auto,
    Standard,
    Buffered,
    ExtraBuffered,
}
impl OutputBuffer {
    pub const ALL: [Self; 4] = [
        Self::Auto,
        Self::Standard,
        Self::Buffered,
        Self::ExtraBuffered,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic (Voicemeeter compatible)",
            Self::Standard => "Device default / low latency",
            Self::Buffered => "Buffered (80 ms)",
            Self::ExtraBuffered => "Extra buffered (120 ms)",
        }
    }
    /// WaveOut has fixed 20 ms blocks; the profile changes the number queued.
    pub fn mme_blocks(self) -> usize {
        match self {
            Self::Standard => 2,
            Self::Auto | Self::Buffered => 4,
            Self::ExtraBuffered => 6,
        }
    }
    pub fn label_for(self, backend: OutputBackend) -> &'static str {
        if backend == OutputBackend::Mme {
            match self {
                Self::Standard => "Low latency (40 ms)",
                Self::Auto => "Automatic (80 ms)",
                _ => self.label(),
            }
        } else {
            self.label()
        }
    }
    pub fn frames(self, endpoint: &str, rate: u32) -> Option<u32> {
        let ms = match self {
            Self::Standard => return None,
            Self::Auto if endpoint.to_ascii_lowercase().contains("voicemeeter") => 80,
            Self::Auto => return None,
            Self::Buffered => 80,
            Self::ExtraBuffered => 120,
        };
        Some(rate * ms / 1000)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub output_backend: OutputBackend,
    pub output: Option<String>,
    pub mme_output: Option<String>,
    pub direct_output: Option<String>,
    pub mme_rate: OutputRate,
    pub mme_buffer: OutputBuffer,
    pub output_rate: OutputRate,
    pub output_buffer: OutputBuffer,
    pub media_directory: Option<std::path::PathBuf>,
    pub master_db: f32,
    pub muted: bool,
    pub boards: Vec<String>,
    pub clips: Vec<Clip>,
    pub compact: bool,
    #[serde(default = "default_stop", deserialize_with = "load_shortcut")]
    pub stop_hotkey: Option<Shortcut>,
}
fn default_stop() -> Option<Shortcut> {
    Some(Shortcut {
        vk: 0x1B,
        ctrl: true,
        alt: true,
        shift: false,
        win: false,
    })
}
impl Default for Session {
    fn default() -> Self {
        Self {
            output_backend: OutputBackend::Wasapi,
            output: None,
            mme_output: None,
            direct_output: None,
            mme_rate: OutputRate::Native,
            mme_buffer: OutputBuffer::Auto,
            output_rate: OutputRate::Native,
            output_buffer: OutputBuffer::Auto,
            media_directory: None,
            master_db: -6.,
            muted: false,
            boards: vec!["My sounds".into()],
            clips: vec![],
            compact: false,
            stop_hotkey: default_stop(),
        }
    }
}
impl Session {
    /// Move only the pad's board membership, preserving all media and preferences.
    /// A duplicate content ID on the destination is rejected, never merged or overwritten.
    pub fn move_clip(&mut self, source: &PadKey, destination: &str) -> Result<PadKey, String> {
        if !self.boards.iter().any(|b| b == destination) {
            return Err("Destination board no longer exists".into());
        }
        let i = self
            .clips
            .iter()
            .position(|c| c.key() == *source)
            .ok_or("Soundbite no longer exists")?;
        if source.board == destination {
            return Ok(source.clone());
        }
        if self
            .clips
            .iter()
            .any(|c| c.id == source.id && c.board == destination)
        {
            return Err("That board already contains this sound".into());
        }
        self.clips[i].board = destination.to_owned();
        Ok(self.clips[i].key())
    }
    pub fn active_output(&self) -> &Option<String> {
        match self.output_backend {
            OutputBackend::Wasapi => &self.output,
            OutputBackend::Mme => &self.mme_output,
            OutputBackend::VoicemeeterDirect => &self.direct_output,
        }
    }
    pub fn active_output_mut(&mut self) -> &mut Option<String> {
        match self.output_backend {
            OutputBackend::Wasapi => &mut self.output,
            OutputBackend::Mme => &mut self.mme_output,
            OutputBackend::VoicemeeterDirect => &mut self.direct_output,
        }
    }
    pub fn active_rate(&self) -> OutputRate {
        match self.output_backend {
            OutputBackend::Wasapi => self.output_rate,
            OutputBackend::Mme => self.mme_rate,
            OutputBackend::VoicemeeterDirect => OutputRate::Native,
        }
    }
    pub fn set_active_rate(&mut self, rate: OutputRate) {
        match self.output_backend {
            OutputBackend::Wasapi => self.output_rate = rate,
            OutputBackend::Mme => self.mme_rate = rate,
            OutputBackend::VoicemeeterDirect => {}
        }
    }
    pub fn active_buffer(&self) -> OutputBuffer {
        match self.output_backend {
            OutputBackend::Wasapi => self.output_buffer,
            OutputBackend::Mme => self.mme_buffer,
            OutputBackend::VoicemeeterDirect => OutputBuffer::Auto,
        }
    }
    pub fn set_active_buffer(&mut self, buffer: OutputBuffer) {
        match self.output_backend {
            OutputBackend::Wasapi => self.output_buffer = buffer,
            OutputBackend::Mme => self.mme_buffer = buffer,
            OutputBackend::VoicemeeterDirect => {}
        }
    }
}
pub fn db_gain(db: f32) -> f32 {
    if db <= -100. {
        0.
    } else {
        10.0f32.powf(clean(db).clamp(-100., 12.) / 20.)
    }
}
pub fn gain_db(gain: f32) -> f32 {
    20. * gain.max(0.00001).log10()
}
pub fn clean(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_between_boards_preserves_soundbite_and_rejects_duplicates() {
        let mut session = Session::default();
        session.boards = vec!["Source".into(), "Destination".into()];
        let clip = Clip {
            id: "id".into(),
            name: "A sound".into(),
            file: "id.wav".into(),
            artwork: Some("picture.png".into()),
            board: "Source".into(),
            hotkey: Some(Shortcut {
                vk: 0x41,
                ctrl: true,
                alt: false,
                shift: false,
                win: false,
            }),
            gain_db: -8.,
            favorite: true,
            mode: PlayMode::Toggle,
        };
        let old_key = clip.key();
        session.clips.push(clip.clone());
        assert!(session.move_clip(&old_key, "Unknown").is_err());
        let new_key = session.move_clip(&old_key, "Destination").unwrap();
        let mut expected = clip.clone();
        expected.board = "Destination".into();
        assert_eq!(
            serde_json::to_value(&session.clips[0]).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        assert_eq!(session.move_clip(&new_key, "Destination").unwrap(), new_key);
        session.clips.push(clip);
        assert!(session.move_clip(&old_key, "Destination").is_err());
        assert_eq!(session.clips.len(), 2);
        assert_eq!(session.clips[1].key(), old_key);
    }
    #[test]
    fn migrates_old_shortcut() {
        let c: Clip = serde_json::from_str(
            r#"{"id":"x","name":"Clip","file":"x.wav","board":"B","hotkey":3}"#,
        )
        .unwrap();
        assert_eq!(c.hotkey.unwrap().label(), "Ctrl+Alt+3");
        assert_eq!(c.mode, PlayMode::Restart);
    }
    #[test]
    fn custom_chord_roundtrip() {
        let s = Shortcut {
            vk: 0x7A,
            ctrl: true,
            alt: false,
            shift: true,
            win: true,
        };
        let c = Clip {
            id: "x".into(),
            name: "x".into(),
            file: "x.wav".into(),
            artwork: None,
            board: "b".into(),
            hotkey: Some(s),
            gain_db: 0.,
            favorite: true,
            mode: PlayMode::Loop,
        };
        let restored: Clip = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(restored.hotkey, Some(s));
        assert_eq!(s.label(), "Ctrl+Shift+Win+F11");
        assert!(restored.favorite);
    }
    #[test]
    fn reserved_and_modifier_only_are_rejected() {
        assert!(!Shortcut::new(0x7B).valid());
        assert!(!Shortcut::new(0x11).valid());
        assert!(Shortcut::new(0x63).valid());
        assert!(Shortcut::new(0x87).valid());
    }
    #[test]
    fn output_settings_persist_and_legacy_defaults_are_safe() {
        let old: Session = serde_json::from_str("{}").unwrap();
        assert_eq!(old.output_rate, OutputRate::Native);
        assert_eq!(old.output_buffer, OutputBuffer::Auto);
        let configured = Session {
            output_rate: OutputRate::Hz192000,
            output_buffer: OutputBuffer::ExtraBuffered,
            ..old
        };
        let restored: Session =
            serde_json::from_str(&serde_json::to_string(&configured).unwrap()).unwrap();
        assert_eq!(restored.output_rate.hz(), Some(192_000));
        assert_eq!(restored.output_buffer, OutputBuffer::ExtraBuffered);
        assert_eq!(
            OutputBuffer::Auto.frames("VoiceMeeter Input", 48_000),
            Some(3840)
        );
        assert_eq!(
            OutputBuffer::Auto.frames("VoiceMeeter AUX Input", 192_000),
            Some(15360)
        );
        assert_eq!(
            OutputBuffer::Auto.frames("Speakers (FiiO Q series)", 192_000),
            None
        );
        assert_eq!(
            OutputBuffer::ExtraBuffered.frames("Any", 192_000),
            Some(23040)
        );
    }
    #[test]
    fn separate_backend_profiles_and_legacy_migration() {
        let mut s: Session =
            serde_json::from_str(r#"{"output":"VoiceMeeter AUX Input","output_rate":"Hz192000"}"#)
                .unwrap();
        assert_eq!(s.output_backend, OutputBackend::Wasapi);
        assert_eq!(s.active_rate(), OutputRate::Hz192000);
        s.output_backend = OutputBackend::Mme;
        assert_eq!(s.active_rate(), OutputRate::Native);
        assert!(s.active_output().is_none());
        *s.active_output_mut() = Some("mme-id".into());
        s.set_active_rate(OutputRate::Hz48000);
        s.set_active_buffer(OutputBuffer::ExtraBuffered);
        let mut restored: Session =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.active_output().as_deref(), Some("mme-id"));
        assert_eq!(restored.active_buffer().mme_blocks(), 6);
        restored.output_backend = OutputBackend::Wasapi;
        assert_eq!(
            restored.active_output().as_deref(),
            Some("VoiceMeeter AUX Input")
        );
        assert_eq!(restored.active_rate(), OutputRate::Hz192000);
        assert_eq!(OutputBuffer::Standard.mme_blocks(), 2);
        assert_eq!(OutputBuffer::Auto.mme_blocks(), 4);
    }
    #[test]
    fn direct_clock_is_automatic_and_profiles_are_independent() {
        let mut s = Session::default();
        s.output_rate = OutputRate::Hz192000;
        s.mme_rate = OutputRate::Hz48000;
        s.output_backend = OutputBackend::VoicemeeterDirect;
        *s.active_output_mut() = Some("vm-direct:aux".into());
        s.set_active_rate(OutputRate::Hz96000);
        s.set_active_buffer(OutputBuffer::ExtraBuffered);
        assert_eq!(s.active_rate(), OutputRate::Native);
        assert_eq!(s.active_buffer(), OutputBuffer::Auto);
        let mut restored: Session =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.active_output().as_deref(), Some("vm-direct:aux"));
        restored.output_backend = OutputBackend::Mme;
        assert_eq!(restored.active_rate(), OutputRate::Hz48000);
        restored.output_backend = OutputBackend::Wasapi;
        assert_eq!(restored.active_rate(), OutputRate::Hz192000);
    }
    #[test]
    fn old_mixer_does_not_choose_output() {
        let s: Session = serde_json::from_str(
            r#"{"mixer":{"buses":[{"endpoint":"Speakers"}]},"boards":["Old"],"clips":[]}"#,
        )
        .unwrap();
        assert!(s.output.is_none());
        assert_eq!(s.boards, vec!["Old"]);
    }
}

//! Sample-rate-native streaming mixer. Decode and disk IO stay on worker threads.
use crate::{media, model::*};
use rtrb::{Consumer, RingBuffer};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Duration,
};
pub const MAX_VOICES: usize = 8;
const BUFFER_MS: usize = 240;
#[cfg(test)]
const PRIME_MS: usize = 40;

#[derive(Clone, Debug)]
pub struct Playing {
    pub key: PadKey,
    pub seconds: f64,
}
struct Stream {
    rx: Consumer<Frame>,
    result: Receiver<Result<(), String>>,
    prime: usize,
    ready: bool,
}
enum Sample {
    Audio(Frame),
    Waiting,
    Starved,
    End,
    Error(String),
}
impl Stream {
    fn open(path: PathBuf, looping: bool, rate: u32, prime_ms: usize) -> Result<Self, String> {
        let queue_ms = BUFFER_MS.max(prime_ms * 3);
        let (mut tx, rx) = RingBuffer::new(rate as usize * queue_ms / 1000);
        let (complete, result) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("sboard-decode".into())
            .spawn(move || loop {
                let mut cancelled = false;
                let result = media::stream_at_rate(&path, rate, |frame| {
                    loop {
                        if tx.is_abandoned() {
                            cancelled = true;
                            return false;
                        }
                        if tx.push(frame).is_ok() {
                            return true;
                        }
                        // No busy spin; the bounded PCM queue gives decoder
                        // workers plenty of scheduling margin even at 192 kHz.
                        thread::sleep(Duration::from_millis(2));
                    }
                });
                if cancelled {
                    return;
                }
                if result.is_err() || !looping {
                    let _ = complete.send(result);
                    return;
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            rx,
            result,
            prime: rate as usize * prime_ms / 1000,
            ready: false,
        })
    }
    fn next(&mut self) -> Sample {
        if !self.ready {
            // Let short sounds and final partial buffers drain after producer EOF.
            if self.rx.slots() < self.prime && !self.rx.is_abandoned() {
                return Sample::Waiting;
            }
            self.ready = true;
        }
        match self.rx.pop() {
            Ok(frame) => Sample::Audio(frame),
            Err(_) if self.rx.is_abandoned() => {
                // A last frame can arrive between the failed pop and the producer drop.
                if let Ok(frame) = self.rx.pop() {
                    return Sample::Audio(frame);
                }
                // Producer posts completion before dropping its ring endpoint.
                match self.result.try_recv() {
                    Ok(Err(e)) => Sample::Error(e),
                    Ok(Ok(())) | Err(TryRecvError::Disconnected) => Sample::End,
                    Err(TryRecvError::Empty) => Sample::Waiting,
                }
            }
            Err(_) => {
                self.ready = false;
                Sample::Starved
            }
        }
    }
}
/// Open a source before passing it to the render callback. No file IO or thread
/// creation in the audio callback.
pub struct Prepared {
    key: PadKey,
    source: Stream,
    gain: f32,
    mode: PlayMode,
}
impl Prepared {
    #[cfg(test)]
    pub fn open(
        key: PadKey,
        path: PathBuf,
        gain: f32,
        mode: PlayMode,
        rate: u32,
    ) -> Result<Self, String> {
        Self::open_with_prime(key, path, gain, mode, rate, PRIME_MS)
    }
    pub fn open_with_prime(
        key: PadKey,
        path: PathBuf,
        gain: f32,
        mode: PlayMode,
        rate: u32,
        prime_ms: usize,
    ) -> Result<Self, String> {
        let source = Stream::open(path, mode == PlayMode::Loop, rate, prime_ms)?;
        Ok(Self {
            key,
            source,
            gain: clean(gain).clamp(0., 4.),
            mode,
        })
    }
}
struct Voice {
    key: PadKey,
    source: Stream,
    at: u64,
    fade_at: u32,
    gain: f32,
    target: f32,
    done: bool,
}
pub struct Player {
    voices: Vec<Voice>,
    gain: f32,
    errors: Vec<String>,
    rate: u32,
    pub starvation_events: u64,
}
impl Default for Player {
    fn default() -> Self {
        Self::new(RATE)
    }
}
impl Player {
    pub fn new(rate: u32) -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            gain: 0.,
            errors: Vec::new(),
            rate,
            starvation_events: 0,
        }
    }
    pub fn count(&self) -> usize {
        self.voices.len()
    }
    pub fn stop(&mut self) {
        self.voices.clear();
    }
    pub fn stop_pad(&mut self, key: &PadKey) {
        self.voices.retain(|v| &v.key != key);
    }
    pub fn pad_gain(&mut self, key: &PadKey, gain: f32) {
        for v in &mut self.voices {
            if &v.key == key {
                v.target = clean(gain).clamp(0., 4.);
            }
        }
    }
    /// Pointer clicks always toggle; shortcut retriggers retain the configured mode.
    pub fn start(&mut self, prepared: Prepared, click: bool) -> Result<(), String> {
        let Prepared {
            key,
            source,
            gain,
            mode,
        } = prepared;
        if self.voices.iter().any(|v| v.key == key)
            && (click || matches!(mode, PlayMode::Toggle | PlayMode::Loop))
        {
            self.stop_pad(&key);
            return Ok(());
        }
        if self
            .voices
            .iter()
            .filter(|v| mode == PlayMode::Overlap || v.key != key)
            .count()
            >= MAX_VOICES
        {
            return Err("Eight-voice playback limit reached".into());
        }
        if mode != PlayMode::Overlap {
            self.stop_pad(&key);
        }
        self.voices.push(Voice {
            key,
            source,
            at: 0,
            fade_at: 0,
            gain,
            target: gain,
            done: false,
        });
        Ok(())
    }
    #[cfg(test)]
    fn trigger(
        &mut self,
        key: PadKey,
        path: PathBuf,
        gain: f32,
        mode: PlayMode,
    ) -> Result<(), String> {
        self.start(Prepared::open(key, path, gain, mode, self.rate)?, false)
    }
    pub fn snapshot(&self) -> Vec<Playing> {
        self.voices
            .iter()
            .map(|v| Playing {
                key: v.key.clone(),
                seconds: v.at as f64 / self.rate as f64,
            })
            .collect()
    }
    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }
    pub fn render(&mut self, out: &mut [Frame], gain: f32) -> f32 {
        let gain = clean(gain).clamp(0., 4.);
        if self.voices.is_empty() {
            out.fill([0.; 2]);
            self.gain = gain;
            return 0.;
        }
        let mut peak = 0f32;
        let mut waiting = [false; MAX_VOICES];
        let ramp = (self.rate as f32 * 0.002).max(1.);
        let smoothing = (240. / self.rate as f32).clamp(0.0001, 0.05);
        for f in out {
            let mut sum = [0.; 2];
            for (idx, v) in self.voices.iter_mut().enumerate() {
                if v.done || waiting[idx] {
                    continue;
                }
                match v.source.next() {
                    Sample::Audio(frame) => {
                        let fade = (v.fade_at as f32 / ramp).min(1.);
                        v.fade_at = v.fade_at.saturating_add(1);
                        v.gain += (v.target - v.gain) * smoothing;
                        for (ch, dst) in sum.iter_mut().enumerate() {
                            *dst += clean(frame[ch]) * v.gain * fade;
                        }
                        v.at += 1;
                    }
                    Sample::Waiting => waiting[idx] = true,
                    Sample::Starved => {
                        waiting[idx] = true;
                        v.fade_at = 0;
                        self.starvation_events += 1;
                    }
                    Sample::End => v.done = true,
                    Sample::Error(e) => {
                        self.errors.push(format!("Playback decode failed: {e}"));
                        v.done = true;
                    }
                }
            }
            self.gain += (gain - self.gain) * smoothing;
            *f = sum.map(|s| clean(s * self.gain).clamp(-0.98, 0.98));
            peak = peak.max(f[0].abs().max(f[1].abs()));
        }
        self.voices.retain(|v| !v.done);
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn k(id: &str) -> PadKey {
        PadKey {
            board: "b".into(),
            id: id.into(),
        }
    }
    fn file() -> PathBuf {
        let p = std::env::temp_dir().join(format!("sboard-player-{}.wav", std::process::id()));
        // One shared test fixture initialized exactly once.
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            let mut w = hound::WavWriter::create(
                &p,
                hound::WavSpec {
                    channels: 1,
                    sample_rate: RATE,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )
            .unwrap();
            for _ in 0..2000 {
                w.write_sample(16000i16).unwrap();
            }
            w.finalize().unwrap();
        });
        p
    }
    fn wait_primed(p: &Player) {
        for _ in 0..1000 {
            if p.voices
                .iter()
                .all(|v| v.source.rx.slots() >= v.source.prime || v.source.rx.is_abandoned())
            {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("Decoder did not prime");
    }
    #[test]
    fn buffered_192khz_playback_multiple_callbacks() {
        let rate = 192_000;
        let mut p = Player::new(rate);
        p.start(
            Prepared::open_with_prime(k("a"), file(), 1., PlayMode::Loop, rate, 140).unwrap(),
            false,
        )
        .unwrap();
        let mut b = vec![[0.; 2]; 23_040]; // 120 ms at 192 kHz
        for _ in 0..4 {
            wait_primed(&p);
            assert!(p.render(&mut b, 1.) > 0.1);
            assert!(b[1500..].iter().all(|f| f[0] > 0.30 && f[0] <= 0.50));
        }
        assert_eq!(p.starvation_events, 0);
        assert!(p.take_errors().is_empty());
    }
    #[test]
    fn trigger_modes() {
        let mut p = Player::default();
        p.trigger(k("a"), file(), 1., PlayMode::Restart).unwrap();
        p.trigger(k("a"), file(), 1., PlayMode::Restart).unwrap();
        assert_eq!(p.count(), 1);
        p.trigger(k("a"), file(), 1., PlayMode::Overlap).unwrap();
        assert_eq!(p.count(), 2);
        p.trigger(k("a"), file(), 1., PlayMode::Toggle).unwrap();
        assert_eq!(p.count(), 0);
    }
    #[test]
    fn loop_toggles_and_one_shot_finishes() {
        let mut p = Player::default();
        let mut b = [[0.; 2]; 480];
        p.trigger(k("a"), file(), 1., PlayMode::Loop).unwrap();
        for _ in 0..30 {
            p.render(&mut b, 1.);
            thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(p.count(), 1);
        p.trigger(k("a"), file(), 1., PlayMode::Loop).unwrap();
        assert_eq!(p.count(), 0);
        p.trigger(k("b"), file(), 1., PlayMode::Restart).unwrap();
        for _ in 0..100 {
            p.render(&mut b, 1.);
            if p.count() == 0 {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(p.count(), 0);
        assert!(p.take_errors().is_empty());
    }
    #[test]
    fn bounded_voices_and_ceiling() {
        let mut p = Player::default();
        for i in 0..MAX_VOICES {
            p.trigger(k(&i.to_string()), file(), 3., PlayMode::Overlap)
                .unwrap();
        }
        assert!(p
            .trigger(k("extra"), file(), 1., PlayMode::Overlap)
            .is_err());
        wait_primed(&p);
        let mut b = [[0.; 2]; 1000];
        p.render(&mut b, 4.);
        assert!(b.iter().flatten().all(|x| x.abs() <= 0.98));
        assert!(b.iter().flatten().any(|x| x.abs() > 0.1));
    }
    #[test]
    fn active_gain_changes() {
        let mut p = Player::default();
        let mut b = [[0.; 2]; 480];
        p.trigger(k("a"), file(), 1., PlayMode::Loop).unwrap();
        wait_primed(&p);
        assert!(p.render(&mut b, 1.) > 0.1);
        p.pad_gain(&k("a"), 0.);
        for _ in 0..12 {
            p.render(&mut b, 1.);
        }
        assert!(p.render(&mut b, 1.) < 0.01);
    }
    #[test]
    fn tile_click_always_stops_regardless_of_shortcut_mode() {
        let mut p = Player::default();
        for mode in PlayMode::ALL {
            p.start(
                Prepared::open(k("a"), file(), 1., mode, RATE).unwrap(),
                true,
            )
            .unwrap();
            assert_eq!(p.count(), 1);
            p.start(
                Prepared::open(k("a"), file(), 1., mode, RATE).unwrap(),
                true,
            )
            .unwrap();
            assert_eq!(p.count(), 0);
        }
    }
    #[test]
    fn mme_48khz_twenty_ms_blocks_preserve_source_continuity() {
        // A defined signal with no repeated blocks makes skip/reorder errors
        // measurable. Test the shared mixer under WinMM's actual block sizing.
        let path =
            std::env::temp_dir().join(format!("sboard-mme-sequence-{}.wav", std::process::id()));
        let frames = 24_731usize;
        let mut w = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        let expected: Vec<i16> = (0..frames)
            .map(|n| {
                (3000. + 9000. * ((n as f64 * 0.093 + (n * n) as f64 * 0.0000002).sin())) as i16
            })
            .collect();
        for &v in &expected {
            w.write_sample(v).unwrap();
        }
        w.finalize().unwrap();
        let mut p = Player::new(RATE);
        p.start(
            Prepared::open_with_prime(k("mme"), path.clone(), 1., PlayMode::Restart, RATE, 100)
                .unwrap(),
            false,
        )
        .unwrap();
        let mut out = Vec::new();
        for _ in 0..(frames.div_ceil(960) + 1) {
            // Simulate the driver pacing a 20 ms block, while the decoder
            // prepares at least one complete block (or EOF).
            if !p.voices.is_empty() {
                for _ in 0..1000 {
                    let s = &p.voices[0].source;
                    if s.rx.slots() >= s.prime || s.rx.is_abandoned() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            }
            let mut block = [[0.; 2]; 960];
            p.render(&mut block, 1.);
            out.extend(block);
        }
        assert_eq!(p.count(), 0);
        assert_eq!(p.starvation_events, 0);
        assert!(p.take_errors().is_empty());
        for i in 4000..frames {
            let v = expected[i] as f32 / 32768.;
            assert!((out[i][0] - v).abs() < 0.0002, "mismatch at {i}");
        }
        assert!(out[frames..].iter().all(|x| *x == [0.; 2]));
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn native_192khz_callback_with_variable_buffer_sizes() {
        let rate = 192_000;
        let mut player = Player::new(rate);
        player
            .start(
                Prepared::open(k("a"), file(), 1., PlayMode::Restart, rate).unwrap(),
                false,
            )
            .unwrap();
        // Wait until the small source is fully published, no real hardware required.
        for _ in 0..500 {
            if player.voices[0].source.rx.is_abandoned() {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert!(player.voices[0].source.rx.is_abandoned());
        let mut total = Vec::new();
        for n in [111, 1024, 3840, 222, 4096] {
            let mut block = vec![[0.; 2]; n];
            player.render(&mut block, 1.);
            total.extend(block);
        }
        assert_eq!(player.count(), 0);
        assert_eq!(player.starvation_events, 0);
        assert!(player.take_errors().is_empty());
        // 2000 samples at 48 kHz become 7997 interpolated samples at 192 kHz.
        let last = total.iter().rposition(|x| x[0].abs() > 0.001).unwrap();
        assert_eq!(last + 1, 7997);
        assert!(total[1500..7997]
            .iter()
            .all(|f| f[0] > 0.30 && f[0] <= 0.50));
    }
}

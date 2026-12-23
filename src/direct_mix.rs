//! Portable Voicemeeter Banana pre-strip channel mapping and additive mixing.
//! See VB-Audio Remote API, "Voicemeeter Banana Input Channel Organization".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectTarget {
    Vaio,
    Aux,
}
impl DirectTarget {
    pub const ALL: [Self; 2] = [Self::Vaio, Self::Aux];
    pub fn key(self) -> &'static str {
        match self {
            Self::Vaio => "vm-direct:vaio",
            Self::Aux => "vm-direct:aux",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Vaio => "Voicemeeter VAIO (direct strip)",
            Self::Aux => "Voicemeeter AUX (direct strip)",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }
    pub fn stereo_index(self) -> usize {
        match self {
            Self::Vaio => 6,
            Self::Aux => 14,
        }
    }
}
/// Existing samples are preserved exactly for silence. No clipping or gain
/// changes are applied to unrelated audio; Banana retains its strip controls.
pub fn add_sample(existing: f32, sound: f32) -> f32 {
    if sound.is_finite() && sound != 0.0 {
        existing + sound
    } else {
        existing
    }
}
pub const MAX_CHANNELS: usize = 128;
const BANANA_CHANNELS: usize = 22;
pub const MAX_FRAMES: usize = 32_768;
/// Vendor C ABI uses signed 32-bit long and native-width pointers.
#[repr(C)]
pub struct AudioBuffer {
    pub sr: i32,
    pub frames: i32,
    pub inputs: i32,
    pub outputs: i32,
    pub read: [*const f32; MAX_CHANNELS],
    pub write: [*mut f32; MAX_CHANNELS],
}
impl AudioBuffer {
    pub fn valid_bounds(&self) -> bool {
        self.frames > 0
            && self.frames as usize <= MAX_FRAMES
            && self.inputs >= 0
            && self.outputs >= 0
            && self.inputs as usize <= MAX_CHANNELS
            && self.outputs as usize <= MAX_CHANNELS
    }
    /// Safety: the vendor owns valid channel arrays of at least frames samples
    /// for every non-null pointer, for the entire callback.
    pub unsafe fn passthrough(&self) {
        if !self.valid_bounds() {
            return;
        }
        let frames = self.frames as usize;
        // Banana uses only its first 22 channels even when the SDK reports
        // a larger array for other mixer editions.
        for ch in 0..(self.outputs as usize).min(BANANA_CHANNELS) {
            let dst = self.write[ch];
            if dst.is_null() {
                continue;
            }
            if ch < self.inputs as usize && !self.read[ch].is_null() {
                if !std::ptr::eq(self.read[ch], dst.cast_const()) {
                    std::ptr::copy(self.read[ch], dst, frames);
                }
            } else {
                std::ptr::write_bytes(dst, 0, frames);
            }
        }
    }
    pub fn valid_banana(&self, target: DirectTarget) -> bool {
        self.valid_bounds()
            && self.inputs == self.outputs
            && self.inputs >= BANANA_CHANNELS as i32
            && (8000..=384000).contains(&self.sr)
            && !self.write[target.stereo_index()].is_null()
            && !self.write[target.stereo_index() + 1].is_null()
            && self.write[target.stereo_index()] != self.write[target.stereo_index() + 1]
    }
    /// Safety: same pointer contract as passthrough; selected write channels
    /// are distinct. Call after preserving the existing signal.
    pub unsafe fn mix(&self, target: DirectTarget, pcm: &[f32]) -> bool {
        if !self.valid_banana(target) || pcm.len() != self.frames as usize * 2 {
            return false;
        }
        let base = target.stereo_index();
        let l = self.write[base];
        let r = self.write[base + 1];
        for (i, s) in pcm.chunks_exact(2).enumerate() {
            let a = l.add(i);
            let b = r.add(i);
            a.write(add_sample(a.read(), s[0]));
            b.write(add_sample(b.read(), s[1]));
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn banana_virtual_pairs_are_separate_from_hardware_inputs() {
        assert_eq!(DirectTarget::Vaio.stereo_index(), 6);
        assert_eq!(DirectTarget::Aux.stereo_index(), 14);
        assert_eq!(
            DirectTarget::from_key("vm-direct:aux"),
            Some(DirectTarget::Aux)
        );
        assert_eq!(DirectTarget::from_key("arbitrary device"), None);
    }
    #[test]
    fn full_callback_passes_all_other_channels_and_only_mixes_aux() {
        let original: Vec<Vec<f32>> = (0..22).map(|c| vec![c as f32 / 100.; 4]).collect();
        let mut output = vec![vec![9.; 4]; 22];
        let mut b = AudioBuffer {
            sr: 192000,
            frames: 4,
            inputs: 22,
            outputs: 22,
            read: [std::ptr::null(); MAX_CHANNELS],
            write: [std::ptr::null_mut(); MAX_CHANNELS],
        };
        for c in 0..22 {
            b.read[c] = original[c].as_ptr();
            b.write[c] = output[c].as_mut_ptr();
        }
        unsafe {
            b.passthrough();
            assert!(b.mix(
                DirectTarget::Aux,
                &[0.25, -0.25, 0.5, -0.5, 0., 0., 0.1, 0.2]
            ));
        }
        for c in 0..22 {
            if c != 14 && c != 15 {
                assert_eq!(output[c], original[c], "channel {c} changed");
            }
        }
        assert_eq!(output[14], vec![0.14 + 0.25, 0.14 + 0.5, 0.14, 0.14 + 0.1]);
        assert_eq!(output[15], vec![0.15 - 0.25, 0.15 - 0.5, 0.15, 0.15 + 0.2]);
        assert_eq!(std::mem::offset_of!(AudioBuffer, read), 16);
        assert_eq!(
            std::mem::size_of::<AudioBuffer>(),
            16 + 2 * MAX_CHANNELS * std::mem::size_of::<usize>()
        );
    }
    #[test]
    fn banana_passes_only_its_documented_channels_even_when_sdk_arrays_are_larger() {
        let input = vec![vec![0.5; 2]; 34];
        let mut output = vec![vec![9.; 2]; 34];
        let mut b = AudioBuffer {
            sr: 192000,
            frames: 2,
            inputs: 34,
            outputs: 34,
            read: [std::ptr::null(); MAX_CHANNELS],
            write: [std::ptr::null_mut(); MAX_CHANNELS],
        };
        for c in 0..34 {
            b.read[c] = input[c].as_ptr();
            b.write[c] = output[c].as_mut_ptr();
        }
        unsafe {
            b.passthrough();
            assert!(b.mix(DirectTarget::Aux, &[0.; 4]));
        }
        assert!(output[..22].iter().all(|v| v == &[0.5, 0.5]));
        assert!(output[22..].iter().all(|v| v == &[9., 9.]));
    }
    #[test]
    fn in_place_and_invalid_callback_layout() {
        let mut output = vec![vec![0.25; 2]; 22];
        let mut b = AudioBuffer {
            sr: 48000,
            frames: 2,
            inputs: 22,
            outputs: 22,
            read: [std::ptr::null(); MAX_CHANNELS],
            write: [std::ptr::null_mut(); MAX_CHANNELS],
        };
        for c in 0..22 {
            b.write[c] = output[c].as_mut_ptr();
            b.read[c] = b.write[c].cast_const();
        }
        unsafe {
            b.passthrough();
            assert!(b.mix(DirectTarget::Vaio, &[0., 0., 0.25, -0.25]));
        }
        assert_eq!(output[6], vec![0.25, 0.5]);
        assert_eq!(output[7], vec![0.25, 0.]);
        assert_eq!(output[0], vec![0.25, 0.25]);
        assert_eq!(output[14], vec![0.25, 0.25]);
        b.outputs = 2;
        assert!(!b.valid_banana(DirectTarget::Vaio));
        unsafe {
            assert!(!b.mix(DirectTarget::Vaio, &[0.5; 4]));
        }
    }
    #[test]
    fn additive_mix_preserves_existing_audio_and_ignores_nonfinite_sound() {
        assert_eq!(add_sample(0.3, 0.), 0.3);
        assert_eq!(add_sample(0.25, 0.5), 0.75);
        assert_eq!(add_sample(-0.5, 0.25), -0.25);
        assert_eq!(add_sample(0.4, f32::NAN), 0.4);
        assert_eq!(add_sample(-0.0, 0.).to_bits(), (-0.0f32).to_bits());
    }
}

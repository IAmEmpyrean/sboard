//! Local-only, streaming media ingestion and decoding. Archive reads are bounded.
//! Capture is spooled on disk and imported in bounded chunks.
use crate::model::*;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, formats::FormatOptions, io::MediaSourceStream,
    meta::MetadataOptions, probe::Hint,
};
pub type Result<T> = std::result::Result<T, String>;
const TOTAL: u64 = 1024 * 1024 * 1024;
static SEQ: AtomicU64 = AtomicU64::new(0);
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("SBoard")
}
pub fn load(root: &Path) -> Result<Session> {
    let p = root.join("session.json");
    if !p.exists() {
        return Ok(Session::default());
    }
    let f = File::open(p).map_err(err)?;
    if f.metadata().map_err(err)?.len() > 16 * 1024 * 1024 {
        return Err("Session exceeds 16 MiB".into());
    }
    let data: serde_json::Value = serde_json::from_reader(f).map_err(err)?;
    let mut s: Session = serde_json::from_value(data.clone()).map_err(err)?;
    if data.get("mixer").is_some() && data.get("output").is_none() {
        let backup = root.join("session.v0.1.json");
        if !backup.exists() {
            fs::copy(root.join("session.json"), backup).map_err(err)?;
        }
    }
    s.clips.retain(|c| valid_file(&c.file));
    for c in &mut s.clips {
        if c.artwork
            .as_ref()
            .is_some_and(|a| !crate::artwork::valid(a))
        {
            c.artwork = None;
        }
    }
    if s.boards.is_empty() {
        s.boards.push("My sounds".into());
    }
    for c in &s.clips {
        if !s.boards.contains(&c.board) {
            s.boards.push(c.board.clone());
        }
    }
    // Resolve duplicate shortcut assignments safely, preserving the first assignment.
    let mut used = std::collections::HashSet::new();
    if let Some(k) = s.stop_hotkey {
        used.insert(k);
    }
    for c in &mut s.clips {
        if let Some(k) = c.hotkey {
            if !used.insert(k) {
                c.hotkey = None;
            }
        }
    }
    Ok(s)
}
pub fn save(root: &Path, s: &Session) -> Result<()> {
    fs::create_dir_all(root).map_err(err)?;
    let p = root.join("session.json");
    let tmp = root.join("session.tmp");
    let mut f = File::create(&tmp).map_err(err)?;
    serde_json::to_writer_pretty(&mut f, s).map_err(err)?;
    f.flush().map_err(err)?;
    f.sync_all().map_err(err)?;
    drop(f);
    fs::rename(&tmp, &p).map_err(err)
}
fn valid_file(name: &str) -> bool {
    let Some((hash, ext)) = name.split_once('.') else {
        return false;
    };
    hash.len() == 64 && hash.bytes().all(|x| x.is_ascii_hexdigit()) && audio_ext(ext)
}
pub fn media_directory(root: &Path, session: &Session) -> PathBuf {
    session
        .media_directory
        .clone()
        .unwrap_or_else(|| root.join("media"))
}
pub fn clip_path(dir: &Path, clip: &Clip) -> Result<PathBuf> {
    if !valid_file(&clip.file) {
        return Err("Invalid media filename".into());
    }
    Ok(dir.join(&clip.file))
}
fn audio_ext(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "wav" | "mp3" | "ogg" | "flac" | "m4a" | "aac" | "aiff" | "aif"
    )
}
fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn clip_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|x| x.to_str())
        .unwrap_or("Untitled")
        .chars()
        .take(100)
        .collect()
}
fn add_reader(dir: &Path, path: &Path, source: impl Read, board: &str) -> Result<Clip> {
    let e = ext(path);
    if !audio_ext(&e) {
        return Err("Unsupported media".into());
    }
    fs::create_dir_all(dir).map_err(err)?;
    let tmp = dir.join(format!(
        "import-{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut out = File::options()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(err)?;
        let mut source = source;
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = source.read(&mut buf).map_err(err)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(err)?;
        }
        out.flush().map_err(err)?;
        drop(out);
        let id = format!("{:x}", hash.finalize());
        let file = format!("{id}.{e}");
        let dest = dir.join(&file);
        if !dest.exists() {
            // Decode only the first available frame to validate format; remaining frames
            // are decoded incrementally at playback time.
            decode_frames(&tmp, &e, RATE, |_| false)?;
            fs::rename(&tmp, &dest).map_err(err)?;
        }
        Ok(Clip {
            id,
            name: clip_name(path),
            file,
            artwork: None,
            board: board.into(),
            hotkey: None,
            gain_db: 0.,
            favorite: false,
            mode: PlayMode::Restart,
        })
    })();
    let _ = fs::remove_file(tmp);
    result
}
/// Copy referenced media before switching configuration. Never deletes originals.
/// Existing files must match their content-addressed filename.
pub fn relocate(old: &Path, new: &Path, clips: &[Clip]) -> Result<()> {
    fs::create_dir_all(new).map_err(err)?;
    if fs::canonicalize(old).ok() == fs::canonicalize(new).ok() {
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    for c in clips {
        if !seen.insert(c.file.clone()) {
            continue;
        }
        let source = clip_path(old, c)?;
        let dest = clip_path(new, c)?;
        let check = |p: &Path| -> Result<()> {
            let mut f = File::open(p).map_err(err)?;
            let mut hash = Sha256::new();
            io::copy(&mut f, &mut hash).map_err(err)?;
            if format!("{:x}", hash.finalize()) != c.file.split('.').next().unwrap_or("") {
                return Err(format!("Media hash mismatch: {}", p.display()));
            }
            Ok(())
        };
        if dest.exists() {
            check(&dest)?;
            continue;
        }
        let tmp = new.join(format!(
            "relocate-{}-{}.tmp",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let copy = (|| {
            let mut from = File::open(&source).map_err(err)?;
            let mut to = File::options()
                .create_new(true)
                .write(true)
                .open(&tmp)
                .map_err(err)?;
            io::copy(&mut from, &mut to).map_err(err)?;
            to.sync_all().map_err(err)?;
            drop(to);
            check(&tmp)?;
            fs::rename(&tmp, &dest).map_err(err)
        })();
        let _ = fs::remove_file(tmp);
        copy?;
    }
    Ok(())
}
#[derive(Default)]
pub struct ImportReport {
    pub clips: Vec<Clip>,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}
impl ImportReport {
    fn fail(&mut self, e: String) {
        self.skipped += 1;
        if self.errors.len() < 8 {
            self.errors.push(e);
        }
    }
}
pub fn import_paths(root: &Path, paths: Vec<PathBuf>, board: &str) -> ImportReport {
    let mut out = ImportReport::default();
    let mut total = 0u64;
    let mut walked = 0usize;
    let mut stack: Vec<_> = paths.into_iter().map(|p| (p, 0)).collect();
    while let Some((p, depth)) = stack.pop() {
        walked += 1;
        if walked > 20_000 || out.clips.len() >= 5000 {
            out.fail("Import batch limit reached".into());
            break;
        }
        let meta = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(e) => {
                out.fail(err(e));
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            out.fail("Skipped symbolic link".into());
            continue;
        }
        if meta.is_dir() {
            if depth < 12 {
                match fs::read_dir(&p) {
                    Ok(rd) => {
                        stack.extend(rd.flatten().take(20_000).map(|e| (e.path(), depth + 1)))
                    }
                    Err(e) => out.fail(err(e)),
                }
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let e = ext(&p);
        if e == "zip" {
            import_archive(root, &p, board, &mut out, &mut total);
            continue;
        }
        if !audio_ext(&e) {
            if depth == 0 || e == "vs2" {
                out.fail(format!("Unsupported file: {}", p.display()));
            }
            continue;
        }
        match File::open(&p)
            .map_err(err)
            .and_then(|f| add_reader(root, &p, f, board))
        {
            Ok(c) => out.clips.push(c),
            Err(e) => out.fail(format!("{}: {e}", p.display())),
        }
    }
    out
}
fn import_archive(root: &Path, p: &Path, board: &str, out: &mut ImportReport, total: &mut u64) {
    let f = match File::open(p) {
        Ok(f) => f,
        Err(e) => {
            out.fail(err(e));
            return;
        }
    };
    let mut z = match zip::ZipArchive::new(f) {
        Ok(z) => z,
        Err(_) => {
            out.fail(
                "Unrecognized ZIP archive. Use original audio files or a readable ZIP.".into(),
            );
            return;
        }
    };
    if z.len() > 20_000 {
        out.fail("Archive entry count exceeds limit".into());
        return;
    }
    for i in 0..z.len() {
        if *total >= TOTAL || out.clips.len() >= 5000 {
            out.fail("Archive import limit reached".into());
            break;
        }
        let mut a = match z.by_index(i) {
            Ok(a) => a,
            Err(e) => {
                out.fail(err(e));
                continue;
            }
        };
        let Some(path) = a.enclosed_name() else {
            out.fail("Unsafe archive path skipped".into());
            continue;
        };
        if !a.is_file() || !audio_ext(&ext(&path)) {
            continue;
        }
        if total.saturating_add(a.size()) > TOTAL {
            out.fail("Archive decompression budget exceeded".into());
            continue;
        }
        let size = a.size();
        *total += size;
        // ZIP reader validates CRC; cap decompression even for inconsistent headers.
        match add_reader(root, &path, (&mut a).take(size.saturating_add(1)), board) {
            Ok(c) => out.clips.push(c),
            Err(e) => out.fail(e),
        }
    }
}
#[cfg(test)]
pub fn decode(path: &Path) -> Result<Vec<Frame>> {
    let mut frames = Vec::new();
    decode_frames(path, &ext(path), RATE, |f| {
        frames.push(f);
        true
    })?;
    Ok(frames)
}
/// Streams resampled frames without allocating a whole clip. Return false to cancel.
pub fn stream(path: &Path, emit: impl FnMut(Frame) -> bool) -> Result<()> {
    stream_at_rate(path, RATE, emit)
}
pub fn stream_at_rate(
    path: &Path,
    target_rate: u32,
    emit: impl FnMut(Frame) -> bool,
) -> Result<()> {
    if !(8_000..=384_000).contains(&target_rate) {
        return Err("Unsupported playback sample rate".into());
    }
    decode_frames(path, &ext(path), target_rate, emit)
}
fn decode_frames(
    path: &Path,
    extension: &str,
    target_rate: u32,
    mut emit: impl FnMut(Frame) -> bool,
) -> Result<()> {
    let file = File::open(path).map_err(err)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(extension);
    let mut format = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(err)?
        .format;
    let track = format.default_track().ok_or("No audio track")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(err)?;
    let mut emitted = false;
    let mut position = 0f64;
    let mut prev = None;
    let mut rate = 0u32;
    let mut sample_index = 0f64;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(e))
                if e.kind() == io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(e) => return Err(err(e)),
        };
        if packet.track_id() != id {
            continue;
        }
        let buf = decoder.decode(&packet).map_err(err)?;
        let spec = *buf.spec();
        if spec.rate == 0 || !(1..=2).contains(&spec.channels.count()) {
            return Err("Only mono or stereo media supported".into());
        }
        if rate != 0 && rate != spec.rate {
            return Err("Changing sample rate unsupported".into());
        }
        rate = spec.rate;
        let mut samples = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
        samples.copy_interleaved_ref(buf);
        let n = spec.channels.count();
        let step = rate as f64 / target_rate as f64;
        for f in samples.samples().chunks_exact(n) {
            let current = [clean(f[0]), clean(if n == 1 { f[0] } else { f[1] })];
            if let Some(last) = prev {
                let last: Frame = last;
                while position <= sample_index {
                    let t = (position - (sample_index - 1.)).clamp(0., 1.) as f32;
                    if !emit(std::array::from_fn(|c| {
                        last[c] + (current[c] - last[c]) * t
                    })) {
                        return Ok(());
                    }
                    emitted = true;
                    position += step;
                }
            } else {
                if !emit(current) {
                    return Ok(());
                }
                emitted = true;
                position = step;
            }
            prev = Some(current);
            sample_index += 1.;
        }
    }
    if !emitted {
        Err("No decoded audio".into())
    } else {
        Ok(())
    }
}
/// A temporary, native-rate stereo PCM spool; removed when no longer needed.
#[derive(Debug)]
pub struct CaptureFile {
    path: PathBuf,
    rate: u32,
    frames: u64,
    keep: bool,
    pub warning: Option<String>,
}
impl Drop for CaptureFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// File writes happen only on the capture worker, never the audio callback.
pub struct CaptureWriter {
    writer: BufWriter<File>,
    capture: CaptureFile,
}
impl CaptureWriter {
    pub fn new(root: &Path, rate: u32) -> Result<Self> {
        if !(8_000..=384_000).contains(&rate) {
            return Err("Unsupported capture sample rate".into());
        }
        fs::create_dir_all(root).map_err(err)?;
        let path = root.join(format!(
            "capture-{rate}hz-{}-{}.pcm.tmp",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let file = File::options()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(err)?;
        Ok(Self {
            writer: BufWriter::with_capacity(64 * 1024, file),
            capture: CaptureFile {
                path,
                rate,
                frames: 0,
                keep: false,
                warning: None,
            },
        })
    }
    pub fn write(&mut self, frame: Frame) -> Result<()> {
        let mut bytes = [0; 4];
        for (channel, value) in frame.into_iter().enumerate() {
            let sample = (clean(value) * 32767.).round() as i16;
            bytes[channel * 2..channel * 2 + 2].copy_from_slice(&sample.to_le_bytes());
        }
        if let Err(e) = self.writer.write_all(&bytes) {
            self.capture.keep = true;
            return Err(format!(
                "Capture disk write failed: {e}. Partial PCM retained at {}",
                self.capture.path.display()
            ));
        }
        self.capture.frames += 1;
        Ok(())
    }
    pub fn elapsed_ms(&self) -> u64 {
        self.capture.frames.saturating_mul(1000) / u64::from(self.capture.rate)
    }
    pub fn finish(mut self) -> Result<CaptureFile> {
        if let Err(e) = self.writer.flush() {
            self.capture.keep = true;
            return Err(format!(
                "Capture flush failed: {e}. Partial PCM retained at {}",
                self.capture.path.display()
            ));
        }
        drop(self.writer);
        Ok(self.capture)
    }
}

// RIFF/WAVE has a 32-bit size field. Long recordings continue as additional
// WAV files rather than ending at the container size limit.
const MAX_WAV_FRAMES: u64 = (u32::MAX as u64 - 36) / 4;
fn wav_header(rate: u32, frames: u64) -> [u8; 44] {
    debug_assert!(frames <= MAX_WAV_FRAMES);
    let size = (frames * 4) as u32;
    let mut header = [0; 44];
    header[..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(size + 36).to_le_bytes());
    header[8..16].copy_from_slice(b"WAVEfmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&2u16.to_le_bytes());
    header[24..28].copy_from_slice(&rate.to_le_bytes());
    header[28..32].copy_from_slice(&(rate * 4).to_le_bytes());
    header[32..34].copy_from_slice(&4u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&size.to_le_bytes());
    header
}
fn import_capture_range(
    root: &Path,
    capture: &CaptureFile,
    board: &str,
    mut start: u64,
    end: u64,
    report: &mut ImportReport,
    index: &mut u64,
) {
    while start < end {
        let frames = (end - start).min(MAX_WAV_FRAMES);
        *index += 1;
        let name = format!("Capture {}.wav", index);
        let result = (|| {
            let mut f = File::open(&capture.path).map_err(err)?;
            f.seek(SeekFrom::Start(start * 4)).map_err(err)?;
            // Stream a WAV header and the PCM range directly into the regular
            // content-addressed importer; no large in-memory WAV or extra copy.
            let source =
                io::Cursor::new(wav_header(capture.rate, frames)).chain(f.take(frames * 4));
            add_reader(root, Path::new(&name), source, board)
        })();
        match result {
            Ok(c) => report.clips.push(c),
            Err(e) => {
                report.fail(e);
                break;
            }
        }
        start += frames;
    }
}

pub fn split_capture(
    root: &Path,
    mut capture: CaptureFile,
    board: &str,
    split: bool,
    threshold_db: f32,
) -> ImportReport {
    let mut report = ImportReport::default();
    if let Some(warning) = &capture.warning {
        report.warnings.push(warning.clone());
    }
    let mut index = 0;
    if fs::metadata(&capture.path).map(|m| m.len()).ok() != Some(capture.frames * 4) {
        capture.keep = true;
        report.fail(format!(
            "Capture file incomplete; PCM retained at {}",
            capture.path.display()
        ));
        return report;
    }
    if !split {
        import_capture_range(
            root,
            &capture,
            board,
            0,
            capture.frames,
            &mut report,
            &mut index,
        );
    } else {
        let result = (|| -> Result<()> {
            let rate = u64::from(capture.rate);
            let threshold = db_gain(threshold_db);
            let gap = rate * 350 / 1000;
            let margin = rate * 50 / 1000;
            let block = (rate / 100).max(1); // 10 ms, independent of device rate
            let mut reader =
                BufReader::with_capacity(64 * 1024, File::open(&capture.path).map_err(err)?);
            let mut buffer = vec![0u8; block as usize * 4];
            let mut start = None;
            let mut last = 0;
            let mut at = 0;
            while at < capture.frames {
                let n = block.min(capture.frames - at);
                let bytes = &mut buffer[..n as usize * 4];
                reader.read_exact(bytes).map_err(err)?;
                let peak = bytes
                    .chunks_exact(2)
                    .map(|x| (i16::from_le_bytes([x[0], x[1]]) as f32 / 32767.).abs())
                    .fold(0., f32::max);
                if peak >= threshold {
                    if start.is_none() {
                        start = Some(at.saturating_sub(margin));
                    }
                    last = at + n;
                }
                if let Some(s) = start {
                    if at.saturating_sub(last) >= gap {
                        if last - s >= rate / 8 {
                            import_capture_range(
                                root,
                                &capture,
                                board,
                                s,
                                (last + margin).min(capture.frames),
                                &mut report,
                                &mut index,
                            );
                        }
                        start = None;
                    }
                }
                at += n;
            }
            if let Some(s) = start {
                if last - s >= rate / 8 {
                    import_capture_range(
                        root,
                        &capture,
                        board,
                        s,
                        (last + margin).min(capture.frames),
                        &mut report,
                        &mut index,
                    );
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            report.fail(e);
        }
    }
    if report.clips.is_empty() && report.errors.is_empty() {
        report.fail(
            if split {
                "No audible clips detected. Check the source and threshold."
            } else {
                "No audio captured."
            }
            .into(),
        );
    }
    if !report.errors.is_empty() && capture.frames > 0 {
        capture.keep = true;
        report.warnings.push(format!(
            "Original PCM retained at {}",
            capture.path.display()
        ));
    }
    report
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "sboard-test-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn application_data_uses_sboard_folder() {
        let expected = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("SBoard");
        assert_eq!(root(), expected);
        assert_eq!(
            media_directory(&expected, &Session::default()),
            expected.join("media")
        );
    }
    fn wav() -> Vec<u8> {
        let mut buf = io::Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(
            &mut buf,
            hound::WavSpec {
                channels: 1,
                sample_rate: 24_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..2400 {
            w.write_sample(1000i16).unwrap();
        }
        w.finalize().unwrap();
        buf.into_inner()
    }
    #[test]
    fn legacy_session_backup_is_preserved() {
        let t = Temp::new();
        let original = br#"{"mixer":{},"boards":["Old"],"clips":[]}"#;
        fs::write(t.0.join("session.json"), original).unwrap();
        let s = load(&t.0).unwrap();
        assert_eq!(s.boards, vec!["Old"]);
        assert_eq!(fs::read(t.0.join("session.v0.1.json")).unwrap(), original);
        save(&t.0, &s).unwrap();
        assert_eq!(fs::read(t.0.join("session.v0.1.json")).unwrap(), original);
    }
    #[test]
    fn local_import_and_resample() {
        let t = Temp::new();
        let p = t.0.join("clip.wav");
        fs::write(&p, wav()).unwrap();
        let r = import_paths(&t.0, vec![p.clone(), p], "Board");
        assert_eq!(r.clips.len(), 2);
        assert_eq!(r.clips[0].id, r.clips[1].id);
        let f = decode(&clip_path(&t.0, &r.clips[0]).unwrap()).unwrap();
        assert!((f.len() as i32 - 4800).abs() <= 2);
        assert_eq!(f[100][0], f[100][1]);
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2);
    }
    #[test]
    fn long_and_large_audio_streams_beyond_previous_limits() {
        let t = Temp::new();
        let p = t.0.join("long.wav");
        let rate = 96_000u32;
        let duration = 95u32;
        let size = rate * duration * 4;
        let mut f = File::create(&p).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(size + 36).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        f.write_all(&(rate * 4).to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&size.to_le_bytes()).unwrap();
        f.set_len(44 + size as u64).unwrap();
        drop(f);
        assert!(fs::metadata(&p).unwrap().len() > 32 * 1024 * 1024);
        let dir = t.0.join("media");
        let r = import_paths(&dir, vec![p], "Board");
        assert_eq!(r.clips.len(), 1, "{:?}", r.errors);
        let mut frames = 0u64;
        stream(&clip_path(&dir, &r.clips[0]).unwrap(), |_| {
            frames += 1;
            true
        })
        .unwrap();
        assert_eq!(frames, RATE as u64 * duration as u64);
    }
    #[test]
    fn storage_migration_copies_and_verifies_without_deletion() {
        let t = Temp::new();
        let p = t.0.join("clip.wav");
        fs::write(&p, wav()).unwrap();
        let a = t.0.join("old");
        let b = t.0.join("new");
        let r = import_paths(&a, vec![p], "Board");
        let c = &r.clips[0];
        relocate(&a, &b, &r.clips).unwrap();
        let src = clip_path(&a, c).unwrap();
        let dst = clip_path(&b, c).unwrap();
        assert_eq!(fs::read(&src).unwrap(), fs::read(&dst).unwrap());
        relocate(&a, &b, &r.clips).unwrap();
        fs::write(&dst, b"unrelated file").unwrap();
        assert!(relocate(&a, &b, &r.clips).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"unrelated file");
        assert!(src.exists());
        let mut settings = Session::default();
        settings.media_directory = Some(b.clone());
        save(&t.0, &settings).unwrap();
        assert_eq!(media_directory(&t.0, &load(&t.0).unwrap()), b);
    }
    #[test]
    fn zip_audio_and_traversal() {
        let t = Temp::new();
        let p = t.0.join("backup.zip");
        let mut z = zip::ZipWriter::new(File::create(&p).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("board/clip.wav", opts).unwrap();
        z.write_all(&wav()).unwrap();
        z.start_file("../escape.wav", opts).unwrap();
        z.write_all(&wav()).unwrap();
        z.finish().unwrap();
        let r = import_paths(&t.0, vec![p], "Board");
        assert_eq!(r.clips.len(), 1);
        assert_eq!(r.skipped, 1);
        assert!(!t.0.join("escape.wav").exists());
    }
    #[test]
    fn unknown_vs2_rejected() {
        let t = Temp::new();
        let p = t.0.join("backup.vs2");
        fs::write(&p, b"UNKNOWN").unwrap();
        let r = import_paths(&t.0, vec![p], "Board");
        assert!(r.clips.is_empty() && r.skipped == 1);
    }
    #[test]
    fn capture_auto_split() {
        let t = Temp::new();
        let mut x = vec![[0.; 2]; RATE as usize * 2];
        x[9600..19200].fill([0.25; 2]);
        x[48000..57600].fill([0.4; 2]);
        let mut writer = CaptureWriter::new(&t.0, RATE).unwrap();
        for f in x {
            writer.write(f).unwrap();
        }
        let r = split_capture(&t.0, writer.finish().unwrap(), "Board", true, -42.);
        assert_eq!(r.clips.len(), 2);
    }
    #[test]
    fn long_capture_native_rate_without_split() {
        let t = Temp::new();
        let rate = 48_000;
        let mut writer = CaptureWriter::new(&t.0, rate).unwrap();
        let frames = rate as u64 * 75;
        for i in 0..frames {
            let v = if i == frames - 1 { 0.75 } else { 0.25 };
            writer.write([v, -v]).unwrap();
        }
        assert_eq!(writer.elapsed_ms(), 75_000);
        let capture = writer.finish().unwrap();
        let raw = capture.path.clone();
        assert_eq!(fs::metadata(&raw).unwrap().len(), frames * 4);
        let r = split_capture(&t.0, capture, "Board", false, -42.);
        assert_eq!(r.clips.len(), 1, "{:?}", r.errors);
        assert!(!raw.exists());
        let mut w = hound::WavReader::open(clip_path(&t.0, &r.clips[0]).unwrap()).unwrap();
        assert_eq!(w.spec().sample_rate, rate);
        assert_eq!(w.duration() as u64, frames);
        w.seek(frames as u32 - 1).unwrap();
        assert_eq!(
            w.samples::<i16>()
                .take(2)
                .collect::<std::result::Result<Vec<_>, _>>()
                .unwrap(),
            vec![24575, -24575]
        );
    }
    #[test]
    fn native_rate_capture_split_after_sixty_seconds() {
        let t = Temp::new();
        let rate = 96_000;
        let mut writer = CaptureWriter::new(&t.0, rate).unwrap();
        // Long quiet interval followed by two audio blocks with a silence gap.
        for i in 0..rate as u64 * 65 {
            let sample = if (i >= rate as u64 * 61 && i < rate as u64 * 62)
                || (i >= rate as u64 * 63 && i < rate as u64 * 64)
            {
                0.4
            } else {
                0.0
            };
            writer.write([sample; 2]).unwrap();
        }
        let r = split_capture(&t.0, writer.finish().unwrap(), "Board", true, -42.);
        assert_eq!(r.clips.len(), 2, "{:?}", r.errors);
        for c in r.clips {
            let w = hound::WavReader::open(clip_path(&t.0, &c).unwrap()).unwrap();
            assert_eq!(w.spec().sample_rate, rate);
            assert_eq!(w.duration(), rate * 11 / 10);
        }
    }
    #[test]
    fn dropped_files_and_folders_are_detected_and_validated() {
        let t = Temp::new();
        let folder = t.0.join("folder");
        fs::create_dir(&folder).unwrap();
        let direct = t.0.join("clip.WAV");
        let nested = folder.join("clip2.wav");
        let ignored = folder.join("cover.txt");
        let bad = t.0.join("bad.wav");
        let unsupported = t.0.join("notes.txt");
        fs::write(&direct, wav()).unwrap();
        fs::write(&nested, wav()).unwrap();
        fs::write(&ignored, b"ignore").unwrap();
        fs::write(&bad, b"not audio").unwrap();
        fs::write(&unsupported, b"not audio").unwrap();
        let dir = t.0.join("media");
        let r = import_paths(&dir, vec![direct, folder, bad, unsupported], "Target");
        assert_eq!(r.clips.len(), 2);
        assert_eq!(r.clips[0].id, r.clips[1].id);
        assert!(r.clips.iter().all(|c| c.board == "Target"));
        assert_eq!(r.skipped, 2);
    }
    #[test]
    fn maximum_riff_header_does_not_overflow() {
        let header = wav_header(192_000, MAX_WAV_FRAMES);
        let size = u32::from_le_bytes(header[40..44].try_into().unwrap());
        assert_eq!(size as u64, MAX_WAV_FRAMES * 4);
        assert_eq!(
            u32::from_le_bytes(header[4..8].try_into().unwrap()),
            size + 36
        );
        assert!(MAX_WAV_FRAMES * 4 + 36 + 4 > u32::MAX as u64);
    }
    #[test]
    fn capture_no_audio_keeps_original_for_recovery() {
        let t = Temp::new();
        let mut writer = CaptureWriter::new(&t.0, RATE).unwrap();
        writer.write([0.; 2]).unwrap();
        let capture = writer.finish().unwrap();
        let raw = capture.path.clone();
        let r = split_capture(&t.0, capture, "Board", true, -42.);
        assert!(r.clips.is_empty() && r.skipped == 1);
        assert!(raw.exists() && !r.warnings.is_empty());
    }
    #[test]
    fn session_roundtrip_and_path_protection() {
        let t = Temp::new();
        let mut s = Session::default();
        s.boards.push("Work".into());
        save(&t.0, &s).unwrap();
        assert_eq!(load(&t.0).unwrap().boards, s.boards);
        assert!(!valid_file("../secret.wav"));
        assert!(!valid_file("C:\\secret.wav"));
    }
    #[test]
    fn native_output_rate_preserves_duration_and_tone() {
        let t = Temp::new();
        let p = t.0.join("tone.wav");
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
        for i in 0..RATE {
            w.write_sample(
                (0.7 * (2. * std::f64::consts::PI * 440. * i as f64 / RATE as f64).sin() * 32767.)
                    as i16,
            )
            .unwrap();
        }
        w.finalize().unwrap();
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let mut n = 0;
            let mut crossings = 0;
            let mut prev = 0.;
            stream_at_rate(&p, rate, |f| {
                if prev < 0. && f[0] >= 0. {
                    crossings += 1;
                }
                prev = f[0];
                n += 1;
                true
            })
            .unwrap();
            assert!((n as i64 - rate as i64).abs() <= 4, "{rate}: {n}");
            assert!((crossings as i32 - 440).abs() <= 1, "{rate}: {crossings}");
        }
    }
}

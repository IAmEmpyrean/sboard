//! WASAPI through CPAL or MME through WinMM. Both render the same native-rate mixer.
//! One playback endpoint and an independent, explicitly selected capture source.
use crate::{
    media::{CaptureFile, CaptureWriter},
    mme,
    model::*,
    player::{Player, Playing, Prepared},
    vm_direct,
};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    BufferSize, Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
const REL: Ordering = Ordering::Relaxed;
pub type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub key: String,
    pub label: String,
    pub loopback: bool,
}
fn host() -> Result<cpal::Host> {
    cpal::host_from_id(cpal::HostId::Wasapi).map_err(|e| e.to_string())
}
fn enumerate(h: &cpal::Host, output: bool) -> Result<Vec<(Endpoint, Device)>> {
    let devices = if output {
        h.output_devices()
    } else {
        h.input_devices()
    }
    .map_err(|e| e.to_string())?;
    let raw: Vec<_> = devices
        .filter_map(|d| d.name().ok().map(|n| (n, d)))
        .collect();
    let mut list = Vec::new();
    // CPAL 0.15 exposes names, not persistent endpoint IDs. Refuse ambiguous names.
    for (name, dev) in &raw {
        if raw.iter().filter(|(n, _)| n == name).count() != 1 {
            continue;
        }
        list.push((
            Endpoint {
                key: name.clone(),
                label: name.clone(),
                loopback: false,
            },
            dev.clone(),
        ));
    }
    Ok(list)
}
pub fn endpoints(backend: OutputBackend) -> Result<(Vec<Endpoint>, Vec<Endpoint>)> {
    let h = host()?;
    let mut ins: Vec<_> = enumerate(&h, false)?.into_iter().map(|(e, _)| e).collect();
    let outs: Vec<_> = enumerate(&h, true)?.into_iter().map(|(e, _)| e).collect();
    ins.extend(outs.iter().map(|e| Endpoint {
        key: format!("loopback::{}", e.key),
        label: format!("Loopback · {}", e.label),
        loopback: true,
    }));
    Ok((
        ins,
        match backend {
            OutputBackend::Mme => mme::endpoints(),
            OutputBackend::VoicemeeterDirect => vm_direct::endpoints(),
            OutputBackend::Wasapi => outs,
        },
    ))
}
fn resolve(h: &cpal::Host, key: &str, out: bool) -> Result<(Device, bool)> {
    let loopback = !out && key.starts_with("loopback::");
    let name = if loopback {
        &key["loopback::".len()..]
    } else {
        key
    };
    enumerate(h, out || loopback)?
        .into_iter()
        .find(|(e, _)| e.key == name)
        .map(|(_, d)| (d, loopback))
        .ok_or_else(|| format!("Endpoint missing or ambiguous: {key}"))
}
#[derive(Default)]
pub struct Meters {
    pub peak: AtomicU32,
    pub connected: AtomicBool,
    pub capturing: AtomicBool,
    pub active: Mutex<Vec<Playing>>,
    pub underruns: AtomicU64,
    pub output_rate: AtomicU32,
    pub transport: Mutex<String>,
    pub driver_queue_empty: AtomicU64,
    pub direct_sync: AtomicU32,
    pub direct_busy: AtomicU64,
    pub rendered_frames: AtomicU64,
    pub clock_frames: AtomicU64,
    pub clock_ms: AtomicU64,
    pub last_fault: Mutex<String>,
    pub requested_buffer_frames: AtomicU32,
    pub output_channels: AtomicU32,
    pub output_format: Mutex<String>,
    pub callback_frames: AtomicU32,
    pub overruns: AtomicU64,
    pub faults: AtomicU64,
    pub playing: AtomicU32,
    pub recording_ms: AtomicU64,
}
impl Meters {
    pub fn read(x: &AtomicU32) -> f32 {
        f32::from_bits(x.load(REL))
    }
    fn store(x: &AtomicU32, v: f32) {
        x.store(v.to_bits(), REL)
    }
}
pub enum Command {
    Connect(OutputBackend, Option<String>, OutputRate, OutputBuffer),
    Volume {
        gain: f32,
    },
    Play {
        key: PadKey,
        path: std::path::PathBuf,
        gain: f32,
        mode: PlayMode,
        epoch: u64,
        click: bool,
    },
    PadGain(PadKey, f32),
    StopPad(PadKey),
    Stop,
    StartCapture(String, PathBuf),
    StopCapture,
    Shutdown,
}
pub enum Event {
    Status(String),
    Notice(String),
    Captured(CaptureFile),
    CaptureFailed(String),
}
pub struct Engine {
    tx: SyncSender<Command>,
    pub events: Receiver<Event>,
    pub meters: Arc<Meters>,
    pub epoch: Arc<AtomicU64>,
}
impl Engine {
    pub fn start(
        backend: OutputBackend,
        output: Option<String>,
        output_rate: OutputRate,
        output_buffer: OutputBuffer,
        gain: f32,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let (et, events) = mpsc::sync_channel(8);
        let meters = Arc::new(Meters::default());
        let m = meters.clone();
        let epoch = Arc::new(AtomicU64::new(0));
        let e = epoch.clone();
        thread::Builder::new()
            .name("sboard-player".into())
            .spawn(move || {
                run(
                    backend,
                    output,
                    output_rate,
                    output_buffer,
                    gain,
                    rx,
                    et,
                    m,
                    e,
                )
            })
            .expect("mixer thread");
        Self {
            tx,
            events,
            meters,
            epoch,
        }
    }
    pub fn sender(&self) -> SyncSender<Command> {
        self.tx.clone()
    }
    pub fn send(&self, c: Command) -> Result<()> {
        self.tx.try_send(c).map_err(|e| match e {
            TrySendError::Full(_) => "Engine busy; retry".into(),
            TrySendError::Disconnected(_) => "Engine stopped".into(),
        })
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.try_send(Command::Shutdown);
    }
}
enum RenderCommand {
    Start(Prepared, bool, u64),
    Volume(f32),
    PadGain(PadKey, f32),
    StopPad(PadKey),
    Stop,
}
enum Transport {
    Wasapi { _stream: Stream },
    Mme { _stream: mme::MmeStream },
    VoicemeeterDirect { stream: vm_direct::DirectStream },
}
struct Out {
    _transport: Transport,
    label: String,
    commands: SyncSender<RenderCommand>,
    rate: u32,
    prime_ms: usize,
}
impl Out {
    fn send(&self, command: RenderCommand) -> Result<()> {
        self.commands
            .try_send(command)
            .map_err(|_| "Audio command queue busy; retry".into())
    }
}

fn capture_t<T>(
    dev: &Device,
    conf: &StreamConfig,
    mut prod: Producer<Frame>,
    m: Arc<Meters>,
    failed: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
) -> Result<Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = conf.channels as usize;
    let faults = m.clone();
    dev.build_input_stream::<T, _, _>(
        conf,
        move |data, _| {
            for f in data.chunks_exact(channels) {
                let l = clean(f[0].to_sample::<f32>());
                let r = if channels > 1 {
                    clean(f[1].to_sample::<f32>())
                } else {
                    l
                };
                if prod.push([l, r]).is_err() {
                    m.overruns.fetch_add(1, REL);
                    dropped.fetch_add(1, REL);
                }
            }
        },
        move |_| {
            faults.faults.fetch_add(1, REL);
            failed.store(true, REL);
        },
        None,
    )
    .map_err(|e| e.to_string())
}
fn renderer<T>(
    n: usize,
    rate: u32,
    commands: Receiver<RenderCommand>,
    mut gain: f32,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
    reports: SyncSender<Event>,
) -> impl FnMut(&mut [T]) + Send + 'static
where
    T: SizedSample + FromSample<f32>,
{
    let mut player = Player::new(rate);
    let mut seen_epoch = epoch.load(REL);
    let mut last_snapshot = Instant::now();
    let mut peak = 0f32;
    let mut previous_starvation = 0u64;
    let mut clock_start: Option<Instant> = None;
    let mut first_frames = 0u64;
    move |data| {
        let nframes = (data.len() / n) as u64;
        let total = m.rendered_frames.fetch_add(nframes, REL) + nframes;
        if let Some(start) = clock_start {
            m.clock_frames
                .store(total.saturating_sub(first_frames), REL);
            m.clock_ms.store(start.elapsed().as_millis() as u64, REL);
        } else {
            clock_start = Some(Instant::now());
            first_frames = total;
        }
        let current = epoch.load(REL);
        let mut changed = false;
        if current != seen_epoch {
            player.stop();
            seen_epoch = current;
            changed = true;
        }
        for _ in 0..32 {
            match commands.try_recv() {
                Ok(RenderCommand::Start(prepared, click, at)) => {
                    if at == epoch.load(REL) {
                        if let Err(e) = player.start(prepared, click) {
                            let _ = reports.try_send(Event::Notice(e));
                        }
                        changed = true;
                    }
                }
                Ok(RenderCommand::Volume(g)) => gain = g,
                Ok(RenderCommand::PadGain(k, g)) => player.pad_gain(&k, g),
                Ok(RenderCommand::StopPad(k)) => {
                    player.stop_pad(&k);
                    changed = true;
                }
                Ok(RenderCommand::Stop) => {
                    player.stop();
                    changed = true;
                }
                Err(_) => break,
            }
        }
        m.callback_frames.store((data.len() / n) as u32, REL);
        // The transport completion callback is the only output clock. Process exactly its
        // requested frames, in bounded stack chunks, at its native rate.
        let before = player.count();
        let mut buf = [[0.; 2]; BLOCK];
        for part in data.chunks_mut(n * BLOCK) {
            let count = part.len() / n;
            peak = peak.max(player.render(&mut buf[..count], gain));
            for (dst, v) in part.chunks_exact_mut(n).zip(buf[..count].iter()) {
                if n == 1 {
                    dst[0] = T::from_sample((v[0] + v[1]) * 0.5);
                } else {
                    dst[0] = T::from_sample(v[0]);
                    dst[1] = T::from_sample(v[1]);
                    for s in &mut dst[2..] {
                        *s = T::from_sample(0.);
                    }
                }
            }
        }
        let starved = player.starvation_events;
        if starved > previous_starvation {
            m.underruns.fetch_add(starved - previous_starvation, REL);
            previous_starvation = starved;
        }
        for error in player.take_errors() {
            let _ = reports.try_send(Event::Notice(error));
        }
        if changed
            || before != player.count()
            || last_snapshot.elapsed() >= Duration::from_millis(80)
        {
            m.playing.store(player.count() as u32, REL);
            Meters::store(&m.peak, peak);
            peak = 0.;
            if let Ok(mut active) = m.active.try_lock() {
                *active = player.snapshot();
            }
            last_snapshot = Instant::now();
        }
    }
}
fn mark_fault(m: &Meters, error: String) {
    m.faults.fetch_add(1, REL);
    if let Ok(mut s) = m.last_fault.lock() {
        *s = error;
    }
    m.connected.store(false, REL);
}
fn render_t<T>(
    dev: &Device,
    conf: &StreamConfig,
    commands: Receiver<RenderCommand>,
    gain: f32,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
    reports: SyncSender<Event>,
) -> Result<Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let mut render = renderer::<T>(
        conf.channels as usize,
        conf.sample_rate.0,
        commands,
        gain,
        m.clone(),
        epoch,
        reports,
    );
    dev.build_output_stream::<T, _, _>(
        conf,
        move |data, _| render(data),
        move |e| mark_fault(&m, e.to_string()),
        None,
    )
    .map_err(|e| e.to_string())
}

fn open_in(
    h: &cpal::Host,
    key: &str,
    m: Arc<Meters>,
    failed: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
) -> Result<(Stream, Consumer<Frame>, u32)> {
    let (d, loopback) = resolve(h, key, false)?;
    let sc = if loopback {
        d.default_output_config()
    } else {
        d.default_input_config()
    }
    .map_err(|e| e.to_string())?;
    let fmt = sc.sample_format();
    let conf: StreamConfig = sc.into();
    let rate = conf.sample_rate.0;
    if !(8_000..=384_000).contains(&rate) || conf.channels == 0 {
        return Err("Unsupported capture format".into());
    }
    // Two seconds of native-rate stereo frames; bounded regardless of duration.
    let (p, c) = RingBuffer::new(rate as usize * 2);
    let stream = match fmt {
        SampleFormat::F32 => capture_t::<f32>(&d, &conf, p, m, failed, dropped),
        SampleFormat::I16 => capture_t::<i16>(&d, &conf, p, m, failed, dropped),
        SampleFormat::U16 => capture_t::<u16>(&d, &conf, p, m, failed, dropped),
        SampleFormat::I32 => capture_t::<i32>(&d, &conf, p, m, failed, dropped),
        _ => Err(format!("Unsupported capture format: {fmt:?}")),
    }?;
    Ok((stream, c, rate))
}

fn open_out(
    h: &cpal::Host,
    key: &str,
    selected_rate: OutputRate,
    buffer: OutputBuffer,
    gain: f32,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
    reports: SyncSender<Event>,
) -> Result<Out> {
    let (d, _) = resolve(h, key, true)?;
    let default = d.default_output_config().map_err(|e| e.to_string())?;
    // The default device is used only as a clock reference, never as a route.
    // Read its shared mix format on connect/reconnect.
    let requested_rate = if selected_rate == OutputRate::WindowsDefault {
        let reference = h
            .default_output_device()
            .ok_or("No Windows default playback device. Choose a fixed rate instead.")?;
        Some(
            reference
                .default_output_config()
                .map_err(|e| format!("Cannot read Windows default output format: {e}"))?
                .sample_rate()
                .0,
        )
    } else {
        selected_rate.hz()
    };
    let sc = match requested_rate {
        None => default,
        Some(rate) if rate == default.sample_rate().0 => default,
        Some(rate) => {
            // Ask WASAPI for supported formats on the selected device. Refuse
            // an unsupported override rather than silently changing the clock.
            d.supported_output_configs().map_err(|e|e.to_string())?
                .filter(|c| c.channels() == default.channels() && c.min_sample_rate().0 <= rate && c.max_sample_rate().0 >= rate)
                .filter(|c| matches!(c.sample_format(),SampleFormat::F32|SampleFormat::I16|SampleFormat::I32|SampleFormat::U16))
                .min_by_key(|c| if c.sample_format()==default.sample_format(){0}else if c.sample_format()==SampleFormat::F32{1}else{2})
                .map(|c|c.with_sample_rate(cpal::SampleRate(rate)))
                .ok_or_else(|| format!("Selected endpoint does not support {rate} Hz in its current mix format. Choose Device mix format, or match Windows and Voicemeeter sample rates."))?
        }
    };
    let frames = buffer.frames(key, sc.sample_rate().0);
    // Default low-latency output remains intact for physical headphones.
    // Explicit overprovisioning avoids the virtual driver being fed at
    // the very small implicit WASAPI device-period buffer.
    open_out_config(&d, sc, frames, gain, m, epoch, reports, key)
}
fn open_out_config(
    d: &Device,
    sc: cpal::SupportedStreamConfig,
    frames: Option<u32>,
    gain: f32,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
    reports: SyncSender<Event>,
    label: &str,
) -> Result<Out> {
    let fmt = sc.sample_format();
    let mut conf: StreamConfig = sc.into();
    let rate = conf.sample_rate.0;
    if !(8_000..=384_000).contains(&rate) || conf.channels == 0 {
        return Err("Unsupported output device format".into());
    }
    if let Some(n) = frames {
        conf.buffer_size = BufferSize::Fixed(n);
    }
    let (commands, rx) = mpsc::sync_channel(8);
    let stream = match fmt {
        SampleFormat::F32 => render_t::<f32>(d,&conf,rx,gain,m.clone(),epoch,reports),
        SampleFormat::I16 => render_t::<i16>(d,&conf,rx,gain,m.clone(),epoch,reports),
        SampleFormat::U16 => render_t::<u16>(d,&conf,rx,gain,m.clone(),epoch,reports),
        SampleFormat::I32 => render_t::<i32>(d,&conf,rx,gain,m.clone(),epoch,reports),
        _ => Err(format!("Unsupported render format: {fmt:?}")),
    }.map_err(|e| if frames.is_some(){format!("{e}. If this endpoint rejects a buffered stream, select Device default / low latency in Settings.")}else{e})?;
    stream.play().map_err(|e| e.to_string())?;
    m.output_rate.store(rate, REL);
    m.requested_buffer_frames.store(frames.unwrap_or(0), REL);
    m.output_channels.store(conf.channels as u32, REL);
    if let Ok(mut s) = m.output_format.lock() {
        *s = format!("{fmt:?}");
    }
    Ok(Out {
        _transport: Transport::Wasapi { _stream: stream },
        label: label.to_owned(),
        commands,
        rate,
        prime_ms: frames
            .map(|f| (f as usize * 1000 / rate as usize) + 20)
            .unwrap_or(40),
    })
}
fn open_mme(
    h: &cpal::Host,
    key: &str,
    selected_rate: OutputRate,
    buffer: OutputBuffer,
    gain: f32,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
    reports: SyncSender<Event>,
) -> Result<Out> {
    let (id, label) = mme::resolve(key)?;
    let requested = if selected_rate == OutputRate::WindowsDefault {
        Some(
            h.default_output_device()
                .ok_or("No Windows default playback device; choose a fixed MME rate")?
                .default_output_config()
                .map_err(|e| e.to_string())?
                .sample_rate()
                .0,
        )
    } else {
        selected_rate.hz()
    };
    let rate = mme::choose_rate(id, requested)?;
    let blocks = buffer.mme_blocks();
    let frames = rate / 50; // one 20 ms stereo buffer
    let (commands, rx) = mpsc::sync_channel(8);
    let render = renderer::<i16>(2, rate, rx, gain, m.clone(), epoch, reports);
    let queue_meter = m.clone();
    let fault_meter = m.clone();
    let stream = mme::MmeStream::start(
        id,
        rate,
        blocks,
        render,
        move || {
            queue_meter.driver_queue_empty.fetch_add(1, REL);
        },
        move |e| mark_fault(&fault_meter, e),
    )?;
    m.output_rate.store(rate, REL);
    m.requested_buffer_frames.store(frames * blocks as u32, REL);
    m.callback_frames.store(frames, REL);
    m.output_channels.store(2, REL);
    if let Ok(mut s) = m.output_format.lock() {
        *s = "PCM I16".into();
    }
    Ok(Out {
        _transport: Transport::Mme { _stream: stream },
        label,
        commands,
        rate,
        prime_ms: blocks * 20 + 20,
    })
}

fn open_direct(
    key: &str,
    gain: f32,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
    reports: SyncSender<Event>,
) -> Result<Out> {
    let (commands, rx) = mpsc::sync_channel(8);
    let meter = m.clone();
    let stream = vm_direct::DirectStream::open(key, m.clone(), move |rate| {
        Box::new(renderer::<f32>(2, rate, rx, gain, meter, epoch, reports))
    })?;
    let rate = stream.rate();
    let block = stream.block();
    m.output_rate.store(rate, REL);
    m.output_channels.store(2, REL);
    m.callback_frames.store(block, REL);
    if let Ok(mut f) = m.output_format.lock() {
        *f = "F32 planar / Banana engine".into();
    }
    let label = crate::direct_mix::DirectTarget::from_key(key)
        .map(|t| t.label())
        .unwrap_or("Voicemeeter direct")
        .to_string();
    let prime_ms = ((block as usize * 2000 / rate as usize) + 20).clamp(40, 140);
    Ok(Out {
        _transport: Transport::VoicemeeterDirect { stream },
        label,
        commands,
        rate,
        prime_ms,
    })
}

struct Recording {
    stop: Arc<AtomicBool>,
    result: Receiver<Result<CaptureFile>>,
}
impl Recording {
    fn start(key: String, root: PathBuf, m: Arc<Meters>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let (tx, result) = mpsc::sync_channel(1);
        m.recording_ms.store(0, REL);
        m.capturing.store(false, REL);
        thread::Builder::new()
            .name("sboard-capture".into())
            .spawn(move || {
                let r = record_to_disk(&key, root, &signal, &m);
                m.capturing.store(false, REL);
                let _ = tx.send(r);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { stop, result })
    }
    fn stop(&self) {
        self.stop.store(true, REL);
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}
fn record_to_disk(
    key: &str,
    root: PathBuf,
    stop: &AtomicBool,
    m: &Arc<Meters>,
) -> Result<CaptureFile> {
    let h = host()?;
    let failed = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicU64::new(0));
    let (stream, mut ring, rate) = open_in(&h, key, m.clone(), failed.clone(), dropped.clone())?;
    let mut writer = CaptureWriter::new(&root, rate)?;
    stream.play().map_err(|e| e.to_string())?;
    m.capturing.store(true, REL);
    // Drain actual captured device frames, never synthesize a timer-clock stream.
    while !stop.load(REL) && !failed.load(REL) {
        let available = ring.slots();
        for _ in 0..available {
            if let Ok(frame) = ring.pop() {
                writer.write(frame)?;
            }
        }
        m.recording_ms.store(writer.elapsed_ms(), REL);
        thread::sleep(Duration::from_millis(4));
    }
    // CPAL stops the callback on stream destruction; drain the final queued frames.
    drop(stream);
    while let Ok(frame) = ring.pop() {
        writer.write(frame)?;
    }
    m.recording_ms.store(writer.elapsed_ms(), REL);
    let mut capture = writer.finish()?;
    let lost = dropped.load(REL);
    if failed.load(REL) || lost != 0 {
        capture.warning = Some(format!(
            "Capture may contain gaps: {} dropped frames{}",
            lost,
            if failed.load(REL) {
                "; source disconnected or failed"
            } else {
                ""
            }
        ));
    }
    Ok(capture)
}
fn event(tx: &SyncSender<Event>, e: Event) {
    let _ = tx.try_send(e);
}
fn connect(
    h: &cpal::Host,
    backend: OutputBackend,
    key: Option<&str>,
    rate: OutputRate,
    buffer: OutputBuffer,
    gain: f32,
    epoch: &Arc<AtomicU64>,
    m: &Arc<Meters>,
    tx: &SyncSender<Event>,
) -> Option<Out> {
    m.connected.store(false, REL);
    m.output_rate.store(0, REL);
    m.requested_buffer_frames.store(0, REL);
    m.callback_frames.store(0, REL);
    m.output_channels.store(0, REL);
    m.underruns.store(0, REL);
    m.overruns.store(0, REL);
    m.faults.store(0, REL);
    m.driver_queue_empty.store(0, REL);
    m.direct_sync.store(0, REL);
    m.direct_busy.store(0, REL);
    m.rendered_frames.store(0, REL);
    m.clock_frames.store(0, REL);
    m.clock_ms.store(0, REL);
    if let Ok(mut s) = m.last_fault.lock() {
        s.clear();
    }
    if let Ok(mut s) = m.transport.lock() {
        *s = backend.label().into();
    }
    if let Ok(mut s) = m.output_format.lock() {
        s.clear();
    }
    m.playing.store(0, REL);
    if let Ok(mut active) = m.active.lock() {
        active.clear();
    }
    let Some(k) = key else {
        event(tx, Event::Status("Select a playback endpoint".into()));
        return None;
    };
    // Mark connected before opening: error callback can clear it.
    m.connected.store(true, REL);
    let result = match backend {
        OutputBackend::Wasapi => open_out(
            h,
            k,
            rate,
            buffer,
            gain,
            m.clone(),
            epoch.clone(),
            tx.clone(),
        ),
        OutputBackend::Mme => open_mme(
            h,
            k,
            rate,
            buffer,
            gain,
            m.clone(),
            epoch.clone(),
            tx.clone(),
        ),
        OutputBackend::VoicemeeterDirect => {
            open_direct(k, gain, m.clone(), epoch.clone(), tx.clone())
        }
    };
    match result {
        Ok(o) => {
            event(
                tx,
                Event::Status(format!(
                    "Connected · {} · {} · {} Hz",
                    backend.label(),
                    o.label,
                    o.rate
                )),
            );
            Some(o)
        }
        Err(e) => {
            m.connected.store(false, REL);
            event(
                tx,
                Event::Status(format!("{} output unavailable: {e}", backend.label())),
            );
            None
        }
    }
}
fn run(
    initial_backend: OutputBackend,
    initial: Option<String>,
    initial_rate: OutputRate,
    initial_buffer: OutputBuffer,
    mut gain: f32,
    rx: Receiver<Command>,
    tx: SyncSender<Event>,
    m: Arc<Meters>,
    epoch: Arc<AtomicU64>,
) {
    let h = match host() {
        Ok(h) => h,
        Err(e) => {
            event(&tx, Event::Status(e));
            return;
        }
    };
    let mut out = connect(
        &h,
        initial_backend,
        initial.as_deref(),
        initial_rate,
        initial_buffer,
        gain,
        &epoch,
        &m,
        &tx,
    );
    let mut rec: Option<Recording> = None;
    let mut pending: Option<Event> = None;
    loop {
        if let Some(e) = pending.take() {
            match tx.try_send(e) {
                Ok(()) => {}
                Err(TrySendError::Full(e)) => pending = Some(e),
                Err(TrySendError::Disconnected(_)) => return,
            }
        }
        for _ in 0..16 {
            match rx.try_recv() {
                Ok(Command::Connect(backend, k, rate, buffer)) => {
                    drop(out.take());
                    out = connect(
                        &h,
                        backend,
                        k.as_deref(),
                        rate,
                        buffer,
                        gain,
                        &epoch,
                        &m,
                        &tx,
                    );
                }
                Ok(Command::Volume { gain: g }) => {
                    gain = g;
                    if let Some(o) = &out {
                        let _ = o.send(RenderCommand::Volume(g));
                    }
                }
                Ok(Command::Play {
                    key,
                    path,
                    gain,
                    mode,
                    epoch: trigger_epoch,
                    click,
                }) => {
                    if trigger_epoch != epoch.load(REL) {
                        continue;
                    }
                    if out.is_none() || !m.connected.load(REL) {
                        event(
                            &tx,
                            Event::Notice("Choose a connected playback endpoint first".into()),
                        );
                        continue;
                    }
                    if let Some(o) = &out {
                        let result =
                            Prepared::open_with_prime(key, path, gain, mode, o.rate, o.prime_ms)
                                .and_then(|p| {
                                    o.send(RenderCommand::Start(p, click, trigger_epoch))
                                });
                        if let Err(e) = result {
                            event(&tx, Event::Notice(e));
                        }
                    }
                }
                Ok(Command::PadGain(k, g)) => {
                    if let Some(o) = &out {
                        if let Err(e) = o.send(RenderCommand::PadGain(k, g)) {
                            event(&tx, Event::Notice(e));
                        }
                    }
                }
                Ok(Command::StopPad(k)) => {
                    if let Some(o) = &out {
                        if let Err(e) = o.send(RenderCommand::StopPad(k)) {
                            event(&tx, Event::Notice(e));
                        }
                    }
                }
                Ok(Command::Stop) => {
                    if let Some(o) = &out {
                        let _ = o.send(RenderCommand::Stop);
                    }
                }
                Ok(Command::StartCapture(k, root)) => {
                    if rec.is_some() || pending.is_some() {
                        event(
                            &tx,
                            Event::Notice("Capture or import delivery already running".into()),
                        );
                        continue;
                    }
                    match Recording::start(k, root, m.clone()) {
                        Ok(recording) => rec = Some(recording),
                        Err(e) => pending = Some(Event::CaptureFailed(e)),
                    }
                }
                Ok(Command::StopCapture) => {
                    if let Some(r) = &rec {
                        r.stop();
                    }
                }
                Ok(Command::Shutdown) | Err(mpsc::TryRecvError::Disconnected) => return,
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if let Some(Out {
            _transport: Transport::VoicemeeterDirect { stream },
            ..
        }) = out.as_ref()
        {
            if let Some(e) = stream.fault() {
                mark_fault(&m, e);
            }
        }
        if out.is_some() && !m.connected.load(REL) {
            out = None;
            m.playing.store(0, REL);
            m.output_rate.store(0, REL);
            if let Ok(mut active) = m.active.lock() {
                active.clear();
            }
            event(
                &tx,
                Event::Status(format!(
                    "Output disconnected: {}. Refresh and reconnect.",
                    m.last_fault.lock().map(|s| s.clone()).unwrap_or_default()
                )),
            );
        }
        if let Some(r) = rec.as_ref() {
            let result = match r.result.try_recv() {
                Ok(Ok(capture)) => Some(Event::Captured(capture)),
                Ok(Err(e)) => Some(Event::CaptureFailed(e)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Event::CaptureFailed("Capture worker stopped".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(e) = result {
                rec = None;
                m.capturing.store(false, REL);
                pending = Some(e);
            }
        }
        thread::sleep(Duration::from_millis(if out.is_some() || rec.is_some() {
            4
        } else {
            20
        }));
    }
}

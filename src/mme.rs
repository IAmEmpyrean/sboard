//! Windows Multimedia (waveOut) compatibility transport.
//! Device IDs are resolved anew on every connection. The sole worker owns the
//! handle, the event and stable buffers until WinMM returns each header.
use crate::engine::{Endpoint, Result};
use std::{
    cell::UnsafeCell,
    mem::{size_of, zeroed},
    ptr::{addr_of, null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_FAILED},
    Media::{
        Audio::*,
        Multimedia::{DRV_QUERYFUNCTIONINSTANCEID, DRV_QUERYFUNCTIONINSTANCEIDSIZE},
    },
    System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject},
};

const BLOCK_MS: u32 = 20;
const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;
fn mm_error(op: &str, rc: u32) -> String {
    let mut buf = [0u16; 256];
    let msg = unsafe { waveOutGetErrorTextW(rc, buf.as_mut_ptr(), buf.len() as u32) };
    let detail = if msg == 0 {
        wide(&buf)
    } else {
        "Unknown MMRESULT".into()
    };
    format!("{op}: {detail} ({rc})")
}
fn checked(op: &str, rc: u32) -> Result<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(mm_error(op, rc))
    }
}
fn wide(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())])
}
fn stable_id(id: u32) -> Option<String> {
    // The documented query messages take the device number as a pseudo-handle.
    let handle = id as usize as HWAVEOUT;
    let mut bytes: u32 = 0;
    unsafe {
        if waveOutMessage(
            handle,
            DRV_QUERYFUNCTIONINSTANCEIDSIZE,
            (&mut bytes as *mut u32) as usize,
            0,
        ) != 0
            || bytes < 2
            || bytes > 64 * 1024
            || bytes % 2 != 0
        {
            return None;
        }
        let mut buf = vec![0u16; bytes as usize / 2];
        if waveOutMessage(
            handle,
            DRV_QUERYFUNCTIONINSTANCEID,
            buf.as_mut_ptr() as usize,
            bytes as usize,
        ) != 0
        {
            return None;
        }
        let s = wide(&buf);
        if s.is_empty() {
            None
        } else {
            Some(format!("mme-id:{s}"))
        }
    }
}
fn devices() -> Vec<(Endpoint, u32)> {
    let mut list = Vec::new();
    for id in 0..unsafe { waveOutGetNumDevs() } {
        let mut caps: WAVEOUTCAPSW = unsafe { zeroed() };
        if unsafe { waveOutGetDevCapsW(id as usize, &mut caps, size_of::<WAVEOUTCAPSW>() as u32) }
            != 0
        {
            continue;
        }
        let pname = caps.szPname;
        let name = wide(&pname);
        if name.is_empty() {
            continue;
        }
        let key = stable_id(id).unwrap_or_else(|| format!("mme-name:{name}"));
        list.push((
            Endpoint {
                key,
                label: name,
                loopback: false,
            },
            id,
        ));
    }
    // A legacy name fallback is safe only when it identifies exactly one device.
    let keys: Vec<_> = list.iter().map(|(e, _)| e.key.clone()).collect();
    list.retain(|(e, _)| keys.iter().filter(|k| *k == &e.key).count() == 1);
    let names: Vec<_> = list.iter().map(|(e, _)| e.label.clone()).collect();
    for (e, id) in &mut list {
        if names.iter().filter(|n| *n == &e.label).count() > 1 {
            e.label = format!("{} (MME #{id})", e.label);
        }
    }
    list
}
pub fn endpoints() -> Vec<Endpoint> {
    devices().into_iter().map(|(e, _)| e).collect()
}
pub fn resolve(key: &str) -> Result<(u32, String)> {
    devices()
        .into_iter()
        .find(|(e, _)| e.key == key)
        .map(|(e, id)| (id, e.label))
        .ok_or_else(|| "MME output device missing or ambiguous; refresh and select it again".into())
}
fn format(rate: u32) -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}
pub fn choose_rate(id: u32, requested: Option<u32>) -> Result<u32> {
    // Query WaveOut itself rather than CPAL's separate WASAPI format list.
    let candidates = [48000, 44100, 96000, 192000];
    let choices = requested
        .as_ref()
        .map(std::slice::from_ref)
        .unwrap_or(&candidates);
    for &rate in choices {
        if !(8000..=384000).contains(&rate) {
            continue;
        }
        let rc = unsafe { waveOutOpen(null_mut(), id, &format(rate), 0, 0, WAVE_FORMAT_QUERY) };
        if rc == 0 {
            return Ok(rate);
        }
        if requested.is_some() {
            return Err(mm_error(
                &format!("MME cannot open stereo PCM at {rate} Hz"),
                rc,
            ));
        }
    }
    Err("MME found no supported stereo 16-bit PCM sample rate; select a different output".into())
}

// WAVEHDR is packed in windows-sys, but dwFlags is naturally aligned at offset
// 24 on x64 (16 on x86). Align the allocation for the volatile completion read.
#[repr(align(8))]
struct Header(UnsafeCell<WAVEHDR>);
struct Slot {
    hdr: Box<Header>,
    pcm: Box<[i16]>,
    prepared: bool,
}
impl Slot {
    fn new(frames: usize) -> Self {
        let mut pcm = vec![0i16; frames * 2].into_boxed_slice();
        let mut hdr: WAVEHDR = unsafe { zeroed() };
        hdr.lpData = pcm.as_mut_ptr().cast();
        hdr.dwBufferLength = (pcm.len() * size_of::<i16>()) as u32;
        Self {
            hdr: Box::new(Header(UnsafeCell::new(hdr))),
            pcm,
            prepared: false,
        }
    }
    fn ptr(&self) -> *mut WAVEHDR {
        self.hdr.0.get()
    }
    fn done(&self) -> bool {
        // WinMM documents polling WHDR_DONE. The driver owns this field while
        // queued; no Rust reference into the header is created.
        unsafe { addr_of!((*self.ptr()).dwFlags).read_volatile() & WHDR_DONE != 0 }
    }
}
struct Device {
    handle: HWAVEOUT,
    event: HANDLE,
    slots: Vec<Slot>,
}
impl Device {
    fn open(id: u32, rate: u32, blocks: usize) -> Result<Self> {
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            return Err(format!(
                "MME CreateEvent: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut handle = null_mut();
        let rc = unsafe {
            waveOutOpen(
                &mut handle,
                id,
                &format(rate),
                event as usize,
                0,
                CALLBACK_EVENT,
            )
        };
        if rc != 0 {
            unsafe {
                CloseHandle(event);
            }
            return Err(mm_error("waveOutOpen", rc));
        }
        let mut device = Self {
            handle,
            event,
            slots: Vec::with_capacity(blocks),
        };
        let frames = (rate * BLOCK_MS / 1000) as usize;
        for _ in 0..blocks {
            let slot = Slot::new(frames);
            device.slots.push(slot);
            let s = device.slots.last_mut().unwrap();
            checked("waveOutPrepareHeader", unsafe {
                waveOutPrepareHeader(handle, s.ptr(), HEADER_SIZE)
            })?;
            s.prepared = true;
        }
        if unsafe { ResetEvent(event) } == 0 {
            return Err("MME ResetEvent failed".into());
        }
        // Begin with a bounded queue of silence. The render worker refills in
        // device completion order, never by a sleeping software audio clock.
        for i in 0..blocks {
            device.write(i)?;
        }
        Ok(device)
    }
    fn write(&self, i: usize) -> Result<()> {
        checked("waveOutWrite", unsafe {
            waveOutWrite(self.handle, self.slots[i].ptr(), HEADER_SIZE)
        })
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.handle);
        }
        // If a faulty driver refuses to return an allocation, leak that small
        // allocation rather than freeing memory still owned by the driver.
        for slot in self.slots.drain(..) {
            if slot.prepared
                && unsafe { waveOutUnprepareHeader(self.handle, slot.ptr(), HEADER_SIZE) } != 0
            {
                std::mem::forget(slot);
            }
        }
        if unsafe { waveOutClose(self.handle) } == 0 {
            unsafe {
                CloseHandle(self.event);
            }
        }
    }
}

pub struct MmeStream {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl MmeStream {
    pub fn start(
        id: u32,
        rate: u32,
        blocks: usize,
        mut render: impl FnMut(&mut [i16]) + Send + 'static,
        mut empty_queue: impl FnMut() + Send + 'static,
        mut fault: impl FnMut(String) + Send + 'static,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = stop.clone();
        let (ready, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("sboard-winmm".into())
            .spawn(move || {
                let mut device = match Device::open(id, rate, blocks) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                let mut run = || -> Result<()> {
                    let mut next = 0;
                    let mut progress = Instant::now();
                    while !shutdown.load(Ordering::Acquire) {
                        if unsafe { ResetEvent(device.event) } == 0 {
                            return Err("MME ResetEvent failed".into());
                        }
                        if device.slots.iter().all(Slot::done) {
                            empty_queue();
                        }
                        // Completion order is FIFO. Refill only buffers the driver
                        // has returned; do not overwrite or skip queued PCM.
                        for _ in 0..blocks {
                            if !device.slots[next].done() || shutdown.load(Ordering::Acquire) {
                                break;
                            }
                            render(&mut device.slots[next].pcm);
                            device.write(next)?;
                            next = (next + 1) % blocks;
                            progress = Instant::now();
                        }
                        if progress.elapsed() > Duration::from_secs(2) {
                            return Err("MME output stopped returning buffers".into());
                        }
                        if unsafe { WaitForSingleObject(device.event, 100) } == WAIT_FAILED {
                            return Err(format!(
                                "MME wait failed: {}",
                                std::io::Error::last_os_error()
                            ));
                        }
                    }
                    Ok(())
                };
                if let Err(e) = run() {
                    fault(e);
                }
            })
            .map_err(|e| e.to_string())?;
        match rx.recv() {
            Ok(Ok(())) => Ok(Self {
                stop,
                worker: Some(worker),
            }),
            Ok(Err(e)) => {
                let _ = worker.join();
                Err(e)
            }
            Err(_) => {
                let _ = worker.join();
                Err("MME worker failed during startup".into())
            }
        }
    }
}
impl Drop for MmeStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

//! Optional, documented Voicemeeter Remote API input-insert transport.
//! Load the installed 64-bit DLL by absolute path; no driver, no audio
//! settings, registry or mixer routing changes. Windows callback pass-through
//! is mandatory for every channel; S&Board only adds to the selected stereo pair.
use crate::{
    direct_mix::{AudioBuffer, DirectTarget, MAX_FRAMES},
    engine::{Endpoint, Meters, Result},
};
use std::{
    ffi::{c_void, OsStr},
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::{
        LibraryLoader::{
            GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        },
        Registry::{
            RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY,
            RRF_SUBKEY_WOW6464KEY,
        },
    },
};
const REL: Ordering = Ordering::Relaxed;
const MODE_IN: i32 = 1;
const CMD_END: i32 = 2;
const CMD_CHANGE: i32 = 3;
const CMD_BUFFER_IN: i32 = 10;
const BANANA: i32 = 2;
const INSTALL_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\VB:Voicemeeter {17359A74-1236-5467}";
const DLL: &str = "VoicemeeterRemote64.dll";
static CLEANUP_FAILED: AtomicBool = AtomicBool::new(false);

type Callback = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, i32) -> i32;
type Simple = unsafe extern "system" fn() -> i32;
type GetType = unsafe extern "system" fn(*mut i32) -> i32;
type Register = unsafe extern "system" fn(i32, Callback, *mut c_void, *mut u8) -> i32;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
fn registry_string(value: &str, view: u32) -> Option<String> {
    let key = wide(OsStr::new(INSTALL_KEY));
    let val = wide(OsStr::new(value));
    let mut bytes = 0u32;
    let flags = RRF_RT_REG_SZ | view;
    unsafe {
        if RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            val.as_ptr(),
            flags,
            null_mut(),
            null_mut(),
            &mut bytes,
        ) != 0
            || bytes < 2
            || bytes > 65536
            || bytes % 2 != 0
        {
            return None;
        }
        let mut buf = vec![0u16; bytes as usize / 2];
        if RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            val.as_ptr(),
            flags,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        ) != 0
        {
            return None;
        }
        let end = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}
fn uninstall_executable(s: &str) -> Option<PathBuf> {
    let s = s.trim();
    let exe = if let Some(rest) = s.strip_prefix('"') {
        rest.split_once('"')?.0
    } else {
        let end = s.to_ascii_lowercase().find(".exe")? + 4;
        &s[..end]
    };
    let p = PathBuf::from(exe);
    p.is_absolute().then_some(p)
}
fn dll_path() -> Result<PathBuf> {
    let mut candidates = Vec::new();
    for view in [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY] {
        if let Some(s) = registry_string("InstallLocation", view) {
            candidates.push(PathBuf::from(s.trim().trim_matches('"')).join(DLL));
        }
        if let Some(p) = registry_string("UninstallString", view)
            .as_deref()
            .and_then(uninstall_executable)
        {
            if let Some(dir) = p.parent() {
                candidates.push(dir.join(DLL));
            }
        }
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(p) = std::env::var_os(var) {
            candidates.push(PathBuf::from(p).join("VB").join("Voicemeeter").join(DLL));
        }
    }
    candidates.into_iter().find(|p|p.is_absolute()&&p.is_file())
        .ok_or_else(||"Installed VoicemeeterRemote64.dll not found. Install/open official Voicemeeter Banana, then reconnect.".into())
}
struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Api {
    _module: Module,
    login: Simple,
    logout: Simple,
    get_type: GetType,
    register: Register,
    start: Simple,
    stop: Simple,
    unregister: Simple,
}
impl Api {
    fn load() -> Result<Self> {
        let path = dll_path()?;
        let w = wide(path.as_os_str());
        let handle = unsafe {
            LoadLibraryExW(
                w.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        };
        if handle.is_null() {
            return Err(format!(
                "Cannot load installed Voicemeeter Remote DLL: {}",
                std::io::Error::last_os_error()
            ));
        }
        let module = Module(handle);
        macro_rules! proc {
            ($name:literal,$ty:ty) => {{
                let p = unsafe { GetProcAddress(handle, concat!($name, "\0").as_ptr()) }
                    .ok_or_else(|| format!("Installed Voicemeeter DLL lacks {}", $name))?;
                // Each function signature is specified by the vendor SDK.
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(p) }
            }};
        }
        Ok(Self {
            login: proc!("VBVMR_Login", Simple),
            logout: proc!("VBVMR_Logout", Simple),
            get_type: proc!("VBVMR_GetVoicemeeterType", GetType),
            register: proc!("VBVMR_AudioCallbackRegister", Register),
            start: proc!("VBVMR_AudioCallbackStart", Simple),
            stop: proc!("VBVMR_AudioCallbackStop", Simple),
            unregister: proc!("VBVMR_AudioCallbackUnregister", Simple),
            _module: module,
        })
    }
}
type Render = Box<dyn FnMut(&mut [f32]) + Send>;
struct RenderSlot {
    render: Render,
    pcm: Vec<f32>,
}
struct State {
    target: DirectTarget,
    meters: Arc<Meters>,
    rate: AtomicU32,
    block: AtomicU32,
    error: AtomicU32,
    last_ms: AtomicU64,
    started: Instant,
    closing: AtomicBool,
    ready: AtomicBool,
    job: Mutex<Option<RenderSlot>>,
}
impl State {
    fn new(target: DirectTarget, meters: Arc<Meters>) -> Self {
        Self {
            target,
            meters,
            rate: AtomicU32::new(0),
            block: AtomicU32::new(0),
            error: AtomicU32::new(0),
            last_ms: AtomicU64::new(0),
            started: Instant::now(),
            closing: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            job: Mutex::new(None),
        }
    }
    fn fail(&self, code: u32) {
        let _ = self.error.compare_exchange(0, code, REL, REL);
    }
    fn error_text(&self) -> Option<String> {
        let code = self.error.load(REL);
        match code {
            0 => None,
            1 => Some(
                "Voicemeeter audio engine stopped or changed format; reconnect Direct playback"
                    .into(),
            ),
            2 => Some("Unexpected Voicemeeter callback format or channel layout; reconnect".into()),
            3 => Some(
                "Voicemeeter callback rate changed; reconnect to use the new engine clock".into(),
            ),
            4 => Some("Voicemeeter callback is missing the selected stereo buffers".into()),
            _ => {
                Some("Voicemeeter callback failed; reconnect using MME or WASAPI if needed".into())
            }
        }
    }
    /// The vendor owns the planar buffers for the duration of this callback.
    /// Validate limits before accessing them. Preserve every existing channel
    /// even during startup, idle, format changes, or shutdown.
    unsafe fn process(&self, b: &AudioBuffer, synchro: i32) {
        if !b.valid_bounds() {
            self.fail(2);
            return;
        }
        b.passthrough();
        let frames = b.frames as usize;
        if self.closing.load(Ordering::Acquire) || self.error.load(REL) != 0 {
            return;
        }
        if !b.valid_banana(self.target) {
            self.fail(2);
            return;
        }
        self.block.store(frames as u32, REL);
        self.last_ms
            .store(self.started.elapsed().as_millis() as u64, REL);
        self.meters.direct_sync.store(synchro as u32, REL);
        let prev = self
            .rate
            .compare_exchange(0, b.sr as u32, Ordering::Release, Ordering::Relaxed)
            .unwrap_or_else(|x| x);
        if prev != 0 && prev != b.sr as u32 {
            self.fail(3);
            return;
        }
        self.meters.callback_frames.store(frames as u32, REL);
        if !self.ready.load(Ordering::Acquire) {
            return;
        }
        match self.job.try_lock() {
            Ok(mut slot) => {
                if let Some(j) = slot.as_mut() {
                    let pcm = &mut j.pcm[..frames * 2];
                    (j.render)(pcm);
                    // Add only to the selected pair; preserve every other strip.
                    if !b.mix(self.target, pcm) {
                        self.fail(4);
                    }
                }
            }
            Err(_) => {
                self.meters.direct_busy.fetch_add(1, REL);
            }
        }
    }
}
unsafe extern "system" fn callback(
    user: *mut c_void,
    command: i32,
    data: *mut c_void,
    synchro: i32,
) -> i32 {
    if user.is_null() {
        return 0;
    }
    let s = &*user.cast::<State>();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match command {
        CMD_BUFFER_IN if !data.is_null() => s.process(&*data.cast::<AudioBuffer>(), synchro),
        CMD_END | CMD_CHANGE if s.rate.load(REL) != 0 && !s.closing.load(Ordering::Acquire) => {
            s.fail(1)
        }
        _ => {}
    }));
    if result.is_err() {
        s.fail(5);
    }
    0
}
pub fn endpoints() -> Vec<Endpoint> {
    DirectTarget::ALL
        .into_iter()
        .map(|t| Endpoint {
            key: t.key().into(),
            label: t.label().into(),
            loopback: false,
        })
        .collect()
}
pub struct DirectStream {
    api: Option<Api>,
    state: Option<Box<State>>,
    logged_in: bool,
    registered: bool,
}
impl DirectStream {
    pub fn open(
        key: &str,
        meters: Arc<Meters>,
        make_renderer: impl FnOnce(u32) -> Render,
    ) -> Result<Self> {
        if CLEANUP_FAILED.load(REL) {
            return Err("Previous Direct callback could not unregister. Restart S&Board before using Direct again.".into());
        }
        let target =
            DirectTarget::from_key(key).ok_or("Choose a Banana VAIO or AUX direct strip")?;
        let api = Api::load()?;
        let mut stream = Self {
            api: Some(api),
            state: Some(Box::new(State::new(target, meters))),
            logged_in: false,
            registered: false,
        };
        let a = stream.api.as_ref().unwrap();
        let login = unsafe { (a.login)() };
        stream.logged_in = login >= 0;
        if login != 0 {
            return Err(format!(
                "Voicemeeter Remote login returned {login}. Open Banana and reconnect."
            ));
        }
        // Login can succeed before parameter/type exchange finishes.
        let mut kind = 0i32;
        for _ in 0..20 {
            if unsafe { (a.get_type)(&mut kind) } == 0 && kind != 0 {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if kind != BANANA {
            return Err(format!("Direct playback currently supports Voicemeeter Banana only (reported type {kind})."));
        }
        let state = stream.state.as_ref().unwrap();
        let mut name = [0u8; 64];
        name[..6].copy_from_slice(b"SBoard");
        let user = (&**state as *const State).cast_mut().cast::<c_void>();
        let rc = unsafe { (a.register)(MODE_IN, callback, user, name.as_mut_ptr()) };
        if rc != 0 {
            let end = name.iter().position(|&x| x == 0).unwrap_or(name.len());
            let owner = String::from_utf8_lossy(&name[..end]);
            return Err(if rc == 1 {
                format!("Voicemeeter input callback is already in use ({owner}). Close the conflicting insert client, or use MME/WASAPI.")
            } else {
                format!("Voicemeeter callback registration failed ({rc})")
            });
        }
        stream.registered = true;
        let rc = unsafe { (a.start)() };
        if rc != 0 {
            return Err(format!("Voicemeeter callback start failed ({rc})"));
        }
        let start = Instant::now();
        let rate = loop {
            if let Some(e) = state.error_text() {
                return Err(e);
            }
            let r = state.rate.load(Ordering::Acquire);
            if r != 0 {
                break r;
            }
            if start.elapsed() > Duration::from_secs(3) {
                return Err("No audio callback received from Banana. Check that its audio engine is running, then reconnect.".into());
            }
            thread::sleep(Duration::from_millis(10));
        };
        let job = RenderSlot {
            render: make_renderer(rate),
            pcm: vec![0.; MAX_FRAMES * 2],
        };
        *state
            .job
            .lock()
            .map_err(|_| "Direct render initialization failed")? = Some(job);
        state.ready.store(true, Ordering::Release);
        Ok(stream)
    }
    pub fn rate(&self) -> u32 {
        self.state.as_ref().unwrap().rate.load(REL)
    }
    pub fn block(&self) -> u32 {
        self.state.as_ref().unwrap().block.load(REL)
    }
    pub fn fault(&self) -> Option<String> {
        let s = self.state.as_ref().unwrap();
        s.error_text().or_else(|| {
            let now = s.started.elapsed().as_millis() as u64;
            (now.saturating_sub(s.last_ms.load(REL)) > 2000)
                .then(|| "Voicemeeter stopped sending audio callbacks; reconnect.".into())
        })
    }
}
impl Drop for DirectStream {
    fn drop(&mut self) {
        if let Some(s) = &self.state {
            s.closing.store(true, Ordering::Release);
        }
        if let Some(a) = &self.api {
            if self.registered {
                unsafe {
                    (a.stop)();
                }
                let rc = unsafe { (a.unregister)() };
                // A failed unregister means the foreign DLL may still call
                // the pointer. Retain its context and library until process
                // exit rather than risking use-after-free.
                if rc != 0 && rc != 1 {
                    CLEANUP_FAILED.store(true, REL);
                    if let Some(s) = self.state.take() {
                        std::mem::forget(s);
                    }
                    if let Some(a) = self.api.take() {
                        std::mem::forget(a);
                    }
                    return;
                }
            }
            if self.logged_in {
                unsafe {
                    (a.logout)();
                }
            }
        }
    }
}

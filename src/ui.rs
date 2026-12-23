use eframe::egui::{self, Align, Color32, Layout, Pos2, Rect, RichText, Stroke, Vec2};
use sboard::{
    artwork,
    engine::{self, Command, Endpoint, Engine, Event, Meters},
    hotkeys::Hotkeys,
    media,
    model::*,
    player::Playing,
};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};
const BG: Color32 = Color32::from_rgb(15, 17, 23);
const PANEL: Color32 = Color32::from_rgb(23, 26, 35);
const TILE: Color32 = Color32::from_rgb(35, 40, 53);
const INK: Color32 = Color32::from_rgb(231, 239, 245);
const MUTED: Color32 = Color32::from_rgb(180, 190, 207);
const ACCENT: Color32 = Color32::from_rgb(127, 218, 199);
const AMBER: Color32 = Color32::from_rgb(245, 181, 92);
const REL: Ordering = Ordering::Relaxed;
#[derive(Clone, PartialEq, Eq)]
enum Scope {
    All,
    Favorites,
    Board(String),
}
enum Job {
    Import(Vec<PathBuf>, String),
    Capture(media::CaptureFile, String, bool, f32),
}
#[derive(Clone)]
enum Target {
    Stop,
    Pad(PadKey),
}
struct ShortcutEdit {
    target: Target,
    draft: Shortcut,
    recording: bool,
    accept_bare: bool,
    advanced: bool,
    error: String,
}
#[derive(Clone)]
enum ShortcutAction {
    Stop,
    Play(Clip),
}
struct App {
    root: PathBuf,
    session: Session,
    engine: Engine,
    inputs: Vec<Endpoint>,
    outputs: Vec<Endpoint>,
    scope: Scope,
    board: String,
    search: String,
    new_board: String,
    selected: Option<PadKey>,
    show_settings: bool,
    show_import: bool,
    show_details: bool,
    capture_source: Option<String>,
    capture_pending: bool,
    capture_finishing: bool,
    capture_board: String,
    split: bool,
    threshold: f32,
    system_status: String,
    notice: String,
    last_faults: u64,
    last_gain: f32,
    dirty: bool,
    last_save: Instant,
    save_blocked: bool,
    imports: mpsc::SyncSender<(PathBuf, Job)>,
    storage_move: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    import_results: mpsc::Receiver<media::ImportReport>,
    import_busy: bool,
    hotkeys: Option<Hotkeys>,
    hotkeys_enabled: bool,
    hotkeys_dirty: bool,
    last_keys: Instant,
    hotkey_status: String,
    shortcut_edit: Option<ShortcutEdit>,
    active: Vec<Playing>,
    art_cache: VecDeque<(String, Option<egui::TextureHandle>)>,
    art_job: Option<mpsc::Receiver<(PadKey, Result<String, String>)>>,
}
pub fn run() -> eframe::Result<()> {
    let icon_img = image::load_from_memory(include_bytes!("../assets/sboard.png"))
        .expect("embedded S&Board icon")
        .to_rgba8();
    let icon = egui::IconData {
        width: icon_img.width(),
        height: icon_img.height(),
        rgba: icon_img.into_raw(),
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("S&Board — Soundboard")
            .with_icon(icon)
            .with_decorations(false)
            .with_drag_and_drop(true)
            .with_inner_size([1160., 760.])
            .with_min_inner_size([720., 520.]),
        vsync: true,
        ..Default::default()
    };
    eframe::run_native("S&Board", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
fn style(ctx: &egui::Context) {
    // Lock the theme rather than inheriting the Windows light/dark preference.
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut s = (*ctx.style()).clone();
    s.visuals = egui::Visuals::dark();
    s.visuals.panel_fill = BG;
    s.visuals.window_fill = PANEL;
    s.visuals.extreme_bg_color = BG;
    s.visuals.faint_bg_color = TILE;
    s.visuals.override_text_color = Some(INK);
    s.visuals.window_stroke = Stroke::new(1_f32, Color32::from_rgb(58, 66, 82));
    s.visuals.window_corner_radius = egui::CornerRadius::same(12);
    s.visuals.selection.bg_fill = Color32::from_rgb(43, 78, 80);
    s.visuals.selection.stroke = Stroke::new(1_f32, INK);
    s.visuals.hyperlink_color = ACCENT;
    for (widget, fill, stroke) in [
        (&mut s.visuals.widgets.noninteractive, PANEL, MUTED),
        (&mut s.visuals.widgets.inactive, TILE, INK),
        (
            &mut s.visuals.widgets.hovered,
            Color32::from_rgb(50, 59, 75),
            INK,
        ),
        (
            &mut s.visuals.widgets.active,
            Color32::from_rgb(58, 82, 89),
            INK,
        ),
        (&mut s.visuals.widgets.open, TILE, INK),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1_f32, Color32::from_rgb(63, 72, 90));
        widget.fg_stroke = Stroke::new(1.5_f32, stroke);
        widget.corner_radius = egui::CornerRadius::same(7);
    }
    s.spacing.item_spacing = Vec2::new(9., 9.);
    s.spacing.button_padding = Vec2::new(12., 7.);
    s.spacing.interact_size.y = 28.;
    s.spacing.slider_width = 140.;
    for (style, size) in [
        (egui::TextStyle::Body, 14.),
        (egui::TextStyle::Button, 13.),
        (egui::TextStyle::Small, 12.),
        (egui::TextStyle::Heading, 24.),
    ] {
        s.text_styles
            .insert(style, egui::FontId::proportional(size));
    }
    ctx.set_style_of(egui::Theme::Dark, s.clone());
    ctx.set_style_of(egui::Theme::Light, s);
}
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (r, mut response) = ui.allocate_exact_size(Vec2::new(48., 26.), egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui.ctx().animate_bool(response.id, *on);
    ui.painter().rect_filled(
        r,
        13.,
        if *on {
            Color32::from_rgb(43, 118, 105)
        } else {
            Color32::from_rgb(58, 65, 81)
        },
    );
    ui.painter().circle_filled(
        Pos2::new(
            egui::lerp((r.left() + 13.)..=(r.right() - 13.), t),
            r.center().y,
        ),
        9.,
        INK,
    );
    response.on_hover_text(if *on {
        "Disable global shortcuts"
    } else {
        "Enable global shortcuts"
    })
}
fn primary(ui: &mut egui::Ui, s: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(s).color(INK).strong())
            .fill(Color32::from_rgb(34, 104, 93)),
    )
}
fn muted(ui: &mut egui::Ui, s: impl Into<String>) {
    ui.label(RichText::new(s.into()).color(MUTED).size(12.));
}
fn heading(ui: &mut egui::Ui, s: &str) {
    ui.label(RichText::new(s).size(25.).strong());
}
fn frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(12)
        .corner_radius(9)
}
fn meter(ui: &mut egui::Ui, peak: f32, w: f32) {
    let db = gain_db(peak);
    let v = ((db + 60.) / 60.).clamp(0., 1.);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 7.), egui::Sense::hover());
    ui.painter().rect_filled(r, 3., BG);
    ui.painter().rect_filled(
        Rect::from_min_size(r.min, Vec2::new(r.width() * v, r.height())),
        3.,
        if peak >= 0.95 { AMBER } else { ACCENT },
    );
}
fn voice_rank(label: &str) -> u8 {
    let s = label.to_lowercase();
    if s.contains("voicemeeter") && s.contains("aux") {
        0
    } else if s.contains("voicemeeter") {
        1
    } else {
        2
    }
}
fn endpoint_combo(
    ui: &mut egui::Ui,
    id: &str,
    current: &mut Option<String>,
    endpoints: &[Endpoint],
    width: f32,
) {
    let label = current
        .as_ref()
        .and_then(|s| {
            endpoints
                .iter()
                .find(|e| &e.key == s)
                .map(|e| e.label.as_str())
        })
        .unwrap_or(if current.is_some() {
            "Unavailable endpoint"
        } else {
            "Select an endpoint"
        });
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.selectable_value(current, None, "Not connected");
            for e in endpoints {
                ui.selectable_value(current, Some(e.key.clone()), &e.label);
            }
        });
}
fn actual_gain(s: &Session) -> f32 {
    if s.muted {
        0.
    } else {
        db_gain(s.master_db)
    }
}
fn key_from_event(k: egui::Key) -> Option<u32> {
    let n = format!("{k:?}");
    if n.len() == 1 {
        let c = n.as_bytes()[0];
        if c.is_ascii_uppercase() {
            return Some(c as u32);
        }
    }
    if let Some(s) = n.strip_prefix("Num") {
        if let Ok(v) = s.parse::<u32>() {
            if v < 10 {
                return Some(0x30 + v);
            }
        }
    }
    if let Some(s) = n.strip_prefix("F") {
        if let Ok(v) = s.parse::<u32>() {
            if (1..=24).contains(&v) {
                return Some(0x6F + v);
            }
        }
    }
    use egui::Key::*;
    Some(match k {
        ArrowDown => 0x28,
        ArrowLeft => 0x25,
        ArrowRight => 0x27,
        ArrowUp => 0x26,
        Escape => 0x1B,
        Tab => 0x09,
        Backspace => 0x08,
        Enter => 0x0D,
        Space => 0x20,
        Insert => 0x2D,
        Delete => 0x2E,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        Colon | Semicolon => 0xBA,
        Comma => 0xBC,
        Backslash | Pipe => 0xDC,
        Slash | Questionmark => 0xBF,
        OpenBracket | OpenCurlyBracket => 0xDB,
        CloseBracket | CloseCurlyBracket => 0xDD,
        Backtick => 0xC0,
        Minus => 0xBD,
        Period => 0xBE,
        Plus | Equals => 0xBB,
        Quote => 0xDE,
        _ => return None,
    })
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        style(&cc.egui_ctx);
        let root = media::root();
        let exists = root.join("session.json").exists();
        let (session, notice, save_blocked) = match media::load(&root) {
            Ok(s) => (s, String::new(), false),
            Err(e) => (
                Session::default(),
                format!("Session could not be read; saving disabled: {e}"),
                true,
            ),
        };
        if session.compact {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::AlwaysOnTop,
                ));
        }
        let (inputs, mut outputs) = engine::endpoints(session.output_backend).unwrap_or_default();
        outputs.sort_by_key(|e| voice_rank(&e.label));
        let last_gain = actual_gain(&session);
        let engine = Engine::start(
            session.output_backend,
            session.active_output().clone(),
            session.active_rate(),
            session.active_buffer(),
            last_gain,
        );
        let board = session
            .boards
            .first()
            .cloned()
            .unwrap_or("My sounds".into());
        let (imports, ir) = mpsc::sync_channel::<(PathBuf, Job)>(1);
        let (it, import_results) = mpsc::sync_channel(2);
        thread::spawn(move || {
            while let Ok((r, j)) = ir.recv() {
                let res = match j {
                    Job::Import(p, b) => media::import_paths(&r, p, &b),
                    Job::Capture(f, b, s, t) => media::split_capture(&r, f, &b, s, t),
                };
                if it.send(res).is_err() {
                    break;
                }
            }
        });
        Self {
            root,
            session,
            engine,
            inputs,
            outputs,
            scope: Scope::Board(board.clone()),
            board: board.clone(),
            search: String::new(),
            new_board: String::new(),
            selected: None,
            show_settings: false,
            show_import: false,
            show_details: false,
            capture_source: None,
            capture_pending: false,
            capture_finishing: false,
            capture_board: board,
            split: true,
            threshold: -42.,
            system_status: "Opening audio…".into(),
            notice,
            last_faults: 0,
            last_gain,
            dirty: !exists,
            last_save: Instant::now(),
            save_blocked,
            imports,
            import_results,
            import_busy: false,
            storage_move: None,
            hotkeys: None,
            hotkeys_enabled: false,
            hotkeys_dirty: false,
            last_keys: Instant::now(),
            hotkey_status: "Global shortcuts disabled".into(),
            shortcut_edit: None,
            active: vec![],
            art_cache: VecDeque::new(),
            art_job: None,
        }
    }
    fn send(&mut self, c: Command) -> bool {
        match self.engine.send(c) {
            Ok(()) => true,
            Err(e) => {
                self.notice = e;
                false
            }
        }
    }
    fn clip_index(&self, k: &PadKey) -> Option<usize> {
        self.session
            .clips
            .iter()
            .position(|c| c.id == k.id && c.board == k.board)
    }
    fn play(&mut self, i: usize) {
        self.play_with(i, false);
    }
    fn play_with(&mut self, i: usize, click: bool) {
        if self.storage_move.is_some() {
            self.notice = "Wait for storage copy to finish".into();
            return;
        }
        if !self.engine.meters.connected.load(REL) {
            self.notice = "Choose a playback endpoint in Audio settings first".into();
            self.show_settings = true;
            return;
        }
        if let Some(c) = self.session.clips.get(i) {
            let dir = media::media_directory(&self.root, &self.session);
            match media::clip_path(&dir, c) {
                Ok(path) => {
                    self.send(Command::Play {
                        key: c.key(),
                        path,
                        gain: db_gain(c.gain_db),
                        mode: c.mode,
                        epoch: self.engine.epoch.load(REL),
                        click,
                    });
                }
                Err(e) => self.notice = e,
            }
        }
    }
    fn artwork_texture(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        if let Some(i) = self.art_cache.iter().position(|(n, _)| n == name) {
            let entry = self.art_cache.remove(i).unwrap();
            let texture = entry.1.clone();
            self.art_cache.push_front(entry);
            return texture;
        }
        let texture = artwork::load(&self.root, name).ok().map(|img| {
            ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        self.art_cache.push_front((name.into(), texture.clone()));
        while self.art_cache.len() > 64 {
            self.art_cache.pop_back();
        }
        texture
    }
    fn choose_artwork(&mut self, key: PadKey) {
        if self.art_job.is_some() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp"])
            .set_title("Choose soundbite picture")
            .pick_file()
        else {
            return;
        };
        let root = self.root.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.art_job = Some(rx);
        thread::spawn(move || {
            let result = artwork::import(&root, &path);
            let _ = tx.send((key, result));
        });
    }
    fn stop(&mut self) {
        self.engine.epoch.fetch_add(1, REL);
        self.send(Command::Stop);
    }
    fn import_available(&self) -> bool {
        !self.import_busy
            && !self.capture_pending
            && self.storage_move.is_none()
            && !self.save_blocked
    }
    fn import(&mut self, j: Job) -> bool {
        if !self.import_available() {
            self.notice = if self.save_blocked {
                "Library saving is unavailable; resolve the session error before importing".into()
            } else {
                "Finish the current import, capture or storage change first".into()
            };
            return false;
        }
        match self
            .imports
            .try_send((media::media_directory(&self.root, &self.session), j))
        {
            Ok(()) => {
                self.import_busy = true;
                self.notice = "Importing audio locally…".into();
                true
            }
            Err(_) => {
                self.notice = "Import worker busy".into();
                false
            }
        }
    }
    fn files(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(
                "Audio and archives",
                &[
                    "wav", "mp3", "flac", "ogg", "m4a", "aac", "aiff", "aif", "zip",
                ],
            )
            .pick_files()
        {
            self.import(Job::Import(p, self.board.clone()));
        }
    }
    fn folder(&mut self) {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            self.import(Job::Import(vec![p], self.board.clone()));
        }
    }
    fn change_storage(&mut self) {
        if self.import_busy
            || self.capture_pending
            || self.storage_move.is_some()
            || self.save_blocked
        {
            return;
        }
        let old = media::media_directory(&self.root, &self.session);
        if let Some(new) = rfd::FileDialog::new()
            .set_directory(&old)
            .set_title("Choose S&Board soundbite storage folder")
            .pick_folder()
        {
            if new == old {
                return;
            }
            self.stop();
            self.hotkeys.take();
            let clips = self.session.clips.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            self.storage_move = Some(rx);
            self.notice = "Copying and verifying soundbite files…".into();
            thread::spawn(move || {
                let result = media::relocate(&old, &new, &clips).map(|_| new);
                let _ = tx.send(result);
            });
        }
    }
    fn refresh(&mut self) {
        match engine::endpoints(self.session.output_backend) {
            Ok((i, mut o)) => {
                o.sort_by_key(|e| voice_rank(&e.label));
                self.inputs = i;
                self.outputs = o;
                self.notice = "Endpoints refreshed".into();
            }
            Err(e) => self.notice = e,
        }
    }
    fn connect(&mut self) {
        self.stop();
        let key = self.session.active_output().clone();
        self.send(Command::Connect(
            self.session.output_backend,
            key,
            self.session.active_rate(),
            self.session.active_buffer(),
        ));
        self.dirty = true;
    }
    fn keys_changed(&mut self) {
        self.hotkeys_dirty = true;
        self.last_keys = Instant::now();
        self.dirty = true;
    }
    fn rebuild_keys(&mut self) {
        self.hotkeys.take();
        self.hotkeys_dirty = false;
        if !self.hotkeys_enabled || self.storage_move.is_some() {
            self.hotkey_status = "Global shortcuts disabled".into();
            return;
        }
        let mut assigned = HashSet::new();
        let mut shortcuts = Vec::new();
        let mut actions = Vec::new();
        if let Some(k) = self.session.stop_hotkey {
            if assigned.insert(k) {
                shortcuts.push(k);
                actions.push(ShortcutAction::Stop);
            }
        }
        for c in &self.session.clips {
            if let Some(k) = c.hotkey {
                if assigned.insert(k) {
                    shortcuts.push(k);
                    actions.push(ShortcutAction::Play(c.clone()));
                }
            }
        }
        let dir = media::media_directory(&self.root, &self.session);
        let epoch = self.engine.epoch.clone();
        let tx = self.engine.sender();
        self.hotkeys = Some(Hotkeys::start(shortcuts, move |i| {
            if let Some(a) = actions.get(i) {
                match a {
                    ShortcutAction::Stop => {
                        epoch.fetch_add(1, REL);
                        let _ = tx.try_send(Command::Stop);
                    }
                    ShortcutAction::Play(c) => {
                        if let Ok(path) = media::clip_path(&dir, c) {
                            let _ = tx.try_send(Command::Play {
                                key: c.key(),
                                path,
                                gain: db_gain(c.gain_db),
                                mode: c.mode,
                                epoch: epoch.load(REL),
                                click: false,
                            });
                        }
                    }
                }
            }
        }));
        self.hotkey_status = "Registering shortcuts…".into();
    }
    fn edit_shortcut(&mut self, target: Target, current: Option<Shortcut>) {
        self.hotkeys.take();
        self.hotkey_status = "Shortcuts paused while editing".into();
        self.shortcut_edit = Some(ShortcutEdit {
            target,
            draft: current.unwrap_or_default(),
            recording: false,
            accept_bare: false,
            advanced: false,
            error: String::new(),
        });
    }
    fn shortcut_conflict(&self, target: &Target, k: Shortcut) -> Option<String> {
        if !matches!(target, Target::Stop) && self.session.stop_hotkey == Some(k) {
            return Some("Already assigned to Stop all".into());
        }
        for c in &self.session.clips {
            if c.hotkey == Some(k) && !matches!(target,Target::Pad(p) if *p==c.key()) {
                return Some(format!("Already assigned to {} / {}", c.board, c.name));
            }
        }
        None
    }
    fn set_shortcut(&mut self, target: &Target, k: Option<Shortcut>) {
        match target {
            Target::Stop => self.session.stop_hotkey = k,
            Target::Pad(p) => {
                if let Some(i) = self.clip_index(p) {
                    self.session.clips[i].hotkey = k;
                }
            }
        }
        self.keys_changed();
        self.notice = if let Some(k) = k {
            format!("Shortcut saved: {}", k.label())
        } else {
            "Shortcut cleared".into()
        };
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.art_job {
            match rx.try_recv() {
                Ok((key, result)) => {
                    self.art_job = None;
                    match result {
                        Ok(name) => {
                            if let Some(i) = self.clip_index(&key) {
                                self.art_cache.retain(|(n, _)| n != &name);
                                self.session.clips[i].artwork = Some(name);
                                self.dirty = true;
                                self.notice = "Soundbite picture saved".into();
                            } else {
                                self.notice =
                                    "Soundbite changed before picture import finished".into();
                            }
                        }
                        Err(e) => self.notice = format!("Picture import failed: {e}"),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.art_job = None;
                    self.notice = "Picture import interrupted".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        while let Ok(e) = self.engine.events.try_recv() {
            match e {
                Event::Status(s) => self.system_status = s,
                Event::Notice(s) => self.notice = s,
                Event::CaptureFailed(s) => {
                    self.capture_pending = false;
                    self.capture_finishing = false;
                    self.notice = format!("Capture failed: {s}");
                }
                Event::Captured(f) => {
                    self.capture_pending = false;
                    self.capture_finishing = false;
                    self.import(Job::Capture(
                        f,
                        self.capture_board.clone(),
                        self.split,
                        self.threshold,
                    ));
                }
            }
        }
        while let Ok(r) = self.import_results.try_recv() {
            self.import_busy = false;
            let mut ids: HashSet<_> = self.session.clips.iter().map(Clip::key).collect();
            let mut n = 0;
            let mut dup = 0;
            for c in r.clips {
                if ids.insert(c.key()) {
                    self.session.clips.push(c);
                    n += 1;
                } else {
                    dup += 1;
                }
            }
            let messages: Vec<_> = r.errors.iter().chain(r.warnings.iter()).cloned().collect();
            self.notice = format!(
                "{n} imported · {dup} duplicate · {} skipped{}",
                r.skipped,
                if messages.is_empty() {
                    String::new()
                } else {
                    format!(" — {}", messages.join("; "))
                }
            );
            self.dirty = true;
        }
        if let Some(rx) = &self.storage_move {
            match rx.try_recv() {
                Ok(result) => {
                    self.storage_move = None;
                    self.hotkeys_dirty = true;
                    match result {
                        Ok(dir) => {
                            let mut next = self.session.clone();
                            next.media_directory = Some(dir);
                            match media::save(&self.root, &next) {
                                Ok(()) => {
                                    self.session = next;
                                    self.notice =
                                        "Storage folder changed. Original files retained.".into();
                                    self.keys_changed();
                                }
                                Err(e) => self.notice = format!("Folder unchanged: {e}"),
                            }
                        }
                        Err(e) => self.notice = format!("Folder unchanged: {e}"),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.storage_move = None;
                    self.hotkeys_dirty = true;
                    self.notice = "Storage copy interrupted; folder unchanged.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(h) = &self.hotkeys {
            while let Ok(s) = h.status.try_recv() {
                self.hotkey_status = s;
            }
        }
        if self.hotkeys_dirty
            && self.storage_move.is_none()
            && self.shortcut_edit.is_none()
            && self.last_keys.elapsed() > Duration::from_millis(250)
        {
            self.rebuild_keys();
        }
        let gain = actual_gain(&self.session);
        if (gain - self.last_gain).abs() > 0.0001 && self.send(Command::Volume { gain }) {
            self.last_gain = gain;
            self.dirty = true;
        }
        if let Ok(a) = self.engine.meters.active.lock() {
            self.active.clone_from(&a);
        }
        let faults = self.engine.meters.faults.load(REL);
        if faults > self.last_faults {
            self.notice = "Audio endpoint reported a stream fault. Reconnect if needed.".into();
        }
        self.last_faults = faults;
        if self.dirty && !self.save_blocked && self.last_save.elapsed() > Duration::from_secs(1) {
            match media::save(&self.root, &self.session) {
                Ok(()) => self.dirty = false,
                Err(e) => self.notice = format!("Save failed: {e}"),
            }
            self.last_save = Instant::now();
        }
    }
    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("titlebar")
            .exact_height(44.)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(26., 30.), egui::Sense::hover());
                    for (i, h) in [8., 16., 25., 15., 7.].iter().enumerate() {
                        let x = r.left() + 3. + i as f32 * 4.8;
                        ui.painter().line_segment(
                            [
                                Pos2::new(x, r.center().y - h / 2.),
                                Pos2::new(x, r.center().y + h / 2.),
                            ],
                            Stroke::new(3_f32, ACCENT),
                        );
                    }
                    ui.label(RichText::new("S&Board").color(INK).size(21.).strong());
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    // Leave a real, non-button drag target between the branding and controls.
                    let (drag, rsp) = ui.allocate_exact_size(
                        Vec2::new((ui.available_width() - 134.).max(10.), 30.),
                        egui::Sense::click_and_drag(),
                    );
                    if rsp.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if rsp.double_clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    ui.painter().text(
                        drag.left_center() + Vec2::new(8., 0.),
                        egui::Align2::LEFT_CENTER,
                        "Soundboard",
                        egui::FontId::proportional(12.),
                        MUTED,
                    );
                    if ui
                        .add_sized([36., 30.], egui::Button::new("−"))
                        .on_hover_text("Minimize")
                        .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if ui
                        .add_sized(
                            [36., 30.],
                            egui::Button::new(if maximized { "❐" } else { "□" }),
                        )
                        .on_hover_text("Maximize / restore")
                        .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    if ui
                        .add_sized(
                            [36., 30.],
                            egui::Button::new("×").fill(Color32::from_rgb(73, 42, 52)),
                        )
                        .on_hover_text("Close")
                        .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let connected = self.engine.meters.connected.load(REL);
                    ui.label(
                        RichText::new(if connected {
                            "●  Audio connected"
                        } else {
                            "○  Audio disconnected"
                        })
                        .color(if connected { ACCENT } else { AMBER })
                        .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(RichText::new("■  Stop all").color(AMBER).strong())
                            .clicked()
                        {
                            self.stop();
                        }
                        if ui.button("Settings").clicked() {
                            self.show_settings = true;
                        }
                        muted(
                            ui,
                            format!("{} playing", self.engine.meters.playing.load(REL)),
                        );
                    });
                });
            });
    }
    fn footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("transport")
            .frame(frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    self.dirty |= ui.checkbox(&mut self.session.muted, "Mute").changed();
                    ui.label("Output");
                    if ui
                        .add(
                            egui::Slider::new(&mut self.session.master_db, -60.0..=6.0)
                                .suffix(" dB"),
                        )
                        .changed()
                    {
                        self.dirty = true;
                    }
                    meter(ui, Meters::read(&self.engine.meters.peak), 100.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, grip) =
                            ui.allocate_exact_size(Vec2::splat(18.), egui::Sense::drag());
                        if grip.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                        }
                        for d in [4., 8., 12.] {
                            ui.painter().line_segment(
                                [
                                    r.right_bottom() - Vec2::new(d, 0.),
                                    r.right_bottom() - Vec2::new(0., d),
                                ],
                                Stroke::new(1.5_f32, MUTED),
                            );
                        }
                        if grip.drag_started() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(
                                egui::ResizeDirection::SouthEast,
                            ));
                        }
                        muted(
                            ui,
                            if self.shortcut_edit.is_some() {
                                "Shortcuts paused"
                            } else if self.hotkeys_enabled {
                                "Global shortcuts on"
                            } else {
                                "Global shortcuts off"
                            },
                        );
                    });
                });
                ui.add(
                    egui::Label::new(RichText::new(&self.system_status).color(MUTED).size(11.))
                        .truncate(),
                );
                if !self.notice.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(&self.notice).color(AMBER).size(12.))
                            .truncate(),
                    )
                    .on_hover_text(&self.notice);
                }
                if self.capture_pending {
                    self.capture_controls(ui);
                }
            });
    }
    fn capture_controls(&mut self, ui: &mut egui::Ui) {
        let seconds = self.engine.meters.recording_ms.load(REL) / 1000;
        ui.horizontal(|ui| {
            let label = if self.capture_finishing {
                "Finishing capture…".to_owned()
            } else if !self.engine.meters.capturing.load(REL) {
                "Opening capture source…".to_owned()
            } else {
                format!(
                    "Recording · {:02}:{:02}:{:02}",
                    seconds / 3600,
                    seconds / 60 % 60,
                    seconds % 60
                )
            };
            ui.label(RichText::new(label).color(AMBER));
            if ui
                .add_enabled(
                    !self.capture_finishing,
                    egui::Button::new("Finish & import"),
                )
                .clicked()
                && self.send(Command::StopCapture)
            {
                self.capture_finishing = true;
            }
        });
    }
    fn move_pad(&mut self, key: &PadKey, board: &str) {
        if key.board == board {
            return;
        }
        if self.storage_move.is_some()
            || self.art_job.is_some()
            || self.shortcut_edit.is_some()
            || self.save_blocked
        {
            self.notice = "Finish the current library edit before moving sounds".into();
            return;
        }
        match self.session.move_clip(key, board) {
            Ok(new_key) => {
                // Stop stale-key playback before re-registering shortcut actions.
                self.hotkeys.take();
                if !self.send(Command::StopPad(key.clone())) {
                    let _ = self.session.move_clip(&new_key, &key.board);
                    self.keys_changed();
                    return;
                }
                if self.selected.as_ref() == Some(key) {
                    self.selected = Some(new_key);
                }
                self.keys_changed();
                self.notice = format!("Moved soundbite to {board}");
            }
            Err(e) => self.notice = e,
        }
    }
    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("boards")
            .resizable(false)
            .default_width(170.)
            .frame(frame())
            .show(ctx, |ui| {
                ui.label(RichText::new("LIBRARY").color(MUTED).size(11.).strong());
                if ui
                    .selectable_label(self.scope == Scope::All, "All sounds")
                    .clicked()
                {
                    self.scope = Scope::All;
                }
                if ui
                    .selectable_label(self.scope == Scope::Favorites, "★ Favorites")
                    .clicked()
                {
                    self.scope = Scope::Favorites;
                }
                ui.add_space(12.);
                ui.label(RichText::new("BOARDS").color(MUTED).size(11.).strong());
                egui::ScrollArea::vertical()
                    .max_height((ui.available_height() - 110.).max(100.))
                    .show(ui, |ui| {
                        for b in self.session.boards.clone() {
                            let response = ui.add_sized(
                                [ui.available_width(), 26.],
                                egui::Button::new(&b)
                                    .selected(self.scope == Scope::Board(b.clone())),
                            );
                            if let Some(source) = response.dnd_hover_payload::<PadKey>() {
                                let valid = source.board != b
                                    && !self
                                        .session
                                        .clips
                                        .iter()
                                        .any(|c| c.id == source.id && c.board == b);
                                ui.painter().rect_stroke(
                                    response.rect,
                                    6.,
                                    Stroke::new(2_f32, if valid { ACCENT } else { AMBER }),
                                    egui::StrokeKind::Inside,
                                );
                                ui.ctx().set_cursor_icon(if valid {
                                    egui::CursorIcon::Grabbing
                                } else {
                                    egui::CursorIcon::NotAllowed
                                });
                            }
                            if let Some(source) = response.dnd_release_payload::<PadKey>() {
                                self.move_pad(&source, &b);
                            } else if response.clicked() {
                                self.board = b.clone();
                                self.scope = Scope::Board(b);
                            }
                        }
                    });
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_board)
                        .hint_text("Board name")
                        .desired_width(135.),
                );
                if ui.button("+ New board").clicked() {
                    let n = self.new_board.trim().chars().take(80).collect::<String>();
                    if !n.is_empty() && !self.session.boards.contains(&n) {
                        self.session.boards.push(n.clone());
                        self.board = n.clone();
                        self.scope = Scope::Board(n);
                        self.new_board.clear();
                        self.dirty = true;
                    }
                }
                if matches!(self.scope, Scope::Board(_)) && self.session.boards.len() > 1 {
                    let empty = !self.import_busy
                        && !self.capture_pending
                        && !self.session.clips.iter().any(|c| c.board == self.board);
                    if ui
                        .add_enabled(empty, egui::Button::new("Delete empty board"))
                        .clicked()
                    {
                        self.session.boards.retain(|b| b != &self.board);
                        self.board = self.session.boards[0].clone();
                        self.scope = Scope::Board(self.board.clone());
                        self.dirty = true;
                    }
                }
            });
    }
    fn grid(&mut self, ui: &mut egui::Ui) {
        let title = match &self.scope {
            Scope::All => "All sounds".to_string(),
            Scope::Favorites => "Favorites".into(),
            Scope::Board(s) => s.clone(),
        };
        ui.horizontal(|ui| {
            heading(ui, &title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary(ui, "+ Add sounds").clicked() {
                    self.files();
                }
                if ui.button("Import").clicked() {
                    self.show_import = true;
                }
            });
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search soundbites")
                    .desired_width(ui.available_width().min(320.)),
            );
            if !self.search.is_empty() && ui.small_button("Clear").clicked() {
                self.search.clear();
            }
        });
        let query = self.search.to_lowercase();
        let mut indices: Vec<_> = self
            .session
            .clips
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                let scope = match &self.scope {
                    Scope::All => true,
                    Scope::Favorites => c.favorite,
                    Scope::Board(b) => &c.board == b,
                };
                scope && (query.is_empty() || c.name.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        indices.sort_by(|&a, &b| {
            self.session.clips[b]
                .favorite
                .cmp(&self.session.clips[a].favorite)
                .then_with(|| a.cmp(&b))
        });
        ui.horizontal(|ui| {
            muted(ui, format!("{} sounds", indices.len()));
            if self.import_busy {
                ui.spinner();
                muted(ui, "Importing…");
            } else {
                muted(ui, "Drop files or folders · drag tiles to boards");
            }
        });
        if indices.is_empty() {
            frame().show(ui, |ui| {
                ui.set_min_height(160.);
                ui.vertical_centered(|ui| {
                    ui.add_space(24.);
                    ui.label(
                        RichText::new(if self.search.is_empty() {
                            "Make this board your own"
                        } else {
                            "No matching soundbites"
                        })
                        .size(19.)
                        .strong(),
                    );
                    muted(ui, "Drop audio files or folders here, or capture audio.");
                    if primary(ui, "Add audio").clicked() {
                        self.files();
                    }
                });
            });
            return;
        }
        const SIDE: f32 = 96.;
        const CELL: f32 = 114.;
        const CELL_H: f32 = 148.;
        let spacing = ui.spacing().item_spacing.x;
        let cols =
            (((ui.available_width() - 12. + spacing) / (CELL + spacing)).floor() as usize).max(1);
        let rows = indices.len().div_ceil(cols);
        let active = self.active.clone();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, CELL_H, rows, |ui, range| {
                for row in range {
                    ui.horizontal_top(|ui| {
                        for &i in &indices[row * cols..((row + 1) * cols).min(indices.len())] {
                            let c = self.session.clips[i].clone();
                            let key = c.key();
                            let playing = active.iter().any(|p| p.key == key);
                            let selected = self.selected.as_ref() == Some(&key);
                            let texture = c
                                .artwork
                                .as_deref()
                                .and_then(|n| self.artwork_texture(ui.ctx(), n));
                            let mut clicked = false;
                            let mut details = false;
                            let mut shortcut = false;
                            ui.push_id((&key.id, &key.board), |ui| {
                                // Exactly sized cell; every child is laid out at an explicit rectangle.
                                let (cell, _) = ui.allocate_exact_size(
                                    Vec2::new(CELL, CELL_H),
                                    egui::Sense::hover(),
                                );
                                // Child UI never advances the row's cursor when placing labels.
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(cell)
                                        .layout(Layout::top_down(Align::Center)),
                                );
                                child.set_clip_rect(ui.clip_rect().intersect(cell));
                                let ui = &mut child;
                                let square = Rect::from_min_size(
                                    Pos2::new(cell.center().x - SIDE / 2., cell.min.y),
                                    Vec2::splat(SIDE),
                                );
                                let resp = ui.interact(
                                    square,
                                    ui.id().with("play"),
                                    egui::Sense::click_and_drag(),
                                );
                                resp.dnd_set_drag_payload(key.clone());
                                let p = ui.painter();
                                let hue = c.id.as_bytes().first().copied().unwrap_or(b'a') % 4;
                                let palette = [
                                    Color32::from_rgb(32, 66, 71),
                                    Color32::from_rgb(52, 47, 85),
                                    Color32::from_rgb(38, 57, 90),
                                    Color32::from_rgb(68, 46, 67),
                                ];
                                p.rect_filled(square, 9., palette[hue as usize]);
                                if let Some(tex) = &texture {
                                    egui::Image::new((tex.id(), square.size()))
                                        .corner_radius(9)
                                        .paint_at(ui, square);
                                    if playing || resp.hovered() {
                                        p.rect_filled(square, 9., Color32::from_black_alpha(75));
                                    }
                                } else {
                                    let mid = square.center();
                                    for (j, h) in
                                        [12., 27., 42., 31., 19., 32., 12.].iter().enumerate()
                                    {
                                        let x = square.left() + 12. + j as f32 * (SIDE - 24.) / 6.;
                                        p.line_segment(
                                            [
                                                Pos2::new(x, mid.y - h / 2.),
                                                Pos2::new(x, mid.y + h / 2.),
                                            ],
                                            Stroke::new(
                                                2.5_f32,
                                                Color32::from_rgba_unmultiplied(180, 221, 225, 100),
                                            ),
                                        );
                                    }
                                }
                                // Idle artwork is unobstructed; show the play affordance on hover.
                                if texture.is_none() || playing || resp.hovered() {
                                    let m = square.center();
                                    p.circle_filled(m, 18., Color32::from_black_alpha(200));
                                    if playing {
                                        p.rect_filled(
                                            Rect::from_center_size(m, Vec2::splat(13.)),
                                            2.,
                                            ACCENT,
                                        );
                                    } else {
                                        p.add(egui::Shape::convex_polygon(
                                            vec![
                                                m + Vec2::new(-5., -8.),
                                                m + Vec2::new(-5., 8.),
                                                m + Vec2::new(9., 0.),
                                            ],
                                            INK,
                                            Stroke::NONE,
                                        ));
                                    }
                                }
                                p.rect_stroke(
                                    square,
                                    9.,
                                    Stroke::new(
                                        if playing { 2_f32 } else { 1_f32 },
                                        if selected || playing {
                                            ACCENT
                                        } else {
                                            Color32::from_rgb(73, 81, 98)
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if c.favorite {
                                    p.text(
                                        square.right_top() + Vec2::new(-5., 5.),
                                        egui::Align2::RIGHT_TOP,
                                        "★",
                                        egui::FontId::proportional(14.),
                                        ACCENT,
                                    );
                                }
                                clicked = resp.clicked();
                                details = resp.secondary_clicked();
                                let _ = resp.on_hover_text(if playing {
                                    "Stop soundbite · drag to a board to move"
                                } else {
                                    "Play soundbite · drag to a board to move"
                                });
                                let name_rect = Rect::from_min_size(
                                    Pos2::new(cell.min.x, square.max.y + 5.),
                                    Vec2::new(CELL, 20.),
                                );
                                details |= ui
                                    .put(
                                        name_rect,
                                        egui::Label::new(
                                            RichText::new(&c.name).color(INK).strong().size(12.),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    )
                                    .on_hover_text(format!("{} — open details", &c.name))
                                    .clicked();
                                let hotkey_rect = Rect::from_min_size(
                                    Pos2::new(cell.min.x, square.max.y + 27.),
                                    Vec2::new(CELL, 24.),
                                );
                                let caption = c
                                    .hotkey
                                    .map(|s| s.label())
                                    .unwrap_or("+ Add shortcut".into());
                                shortcut = ui
                                    .put(
                                        hotkey_rect,
                                        egui::Button::new(
                                            RichText::new(caption).size(11.).color(INK),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text("Configure shortcut")
                                    .clicked();
                            });
                            if clicked || details || shortcut {
                                self.selected = Some(key.clone());
                                self.show_details = true;
                            }
                            if clicked {
                                self.play_with(i, true);
                                ui.ctx().request_repaint_after(Duration::from_millis(35));
                            }
                            if shortcut {
                                self.edit_shortcut(Target::Pad(key), c.hotkey);
                            }
                        }
                    });
                }
            });
    }
    fn details(&mut self, ctx: &egui::Context) {
        if !self.show_details {
            return;
        }
        let Some(i) = self.selected.as_ref().and_then(|k| self.clip_index(k)) else {
            self.show_details = false;
            return;
        };
        let mut open = self.show_details;
        let mut edit = false;
        let mut remove = false;
        let mut changed = false;
        let before = self.session.clips[i].key();
        let old_board = self.session.clips[i].board.clone();
        let old_gain = self.session.clips[i].gain_db;
        let wide = ctx.screen_rect().width() >= 950.;
        let mut content = |ui: &mut egui::Ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Soundbite").size(19.).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("×").on_hover_text("Close details").clicked() {
                        open = false;
                    }
                });
            });
            if let Some(a) = self.active.iter().find(|a| a.key == before) {
                ui.label(
                    RichText::new(format!(
                        "● Playing  {:02}:{:02}",
                        a.seconds as u64 / 60,
                        a.seconds as u64 % 60
                    ))
                    .color(ACCENT),
                );
            } else {
                muted(ui, "Ready");
            }
            ui.horizontal(|ui| {
                if primary(ui, "Play").clicked() {
                    self.play(i);
                }
                if ui.button("Stop").clicked() {
                    self.send(Command::StopPad(before.clone()));
                }
            });
            ui.add_space(8.);
            let art_name = self.session.clips[i].artwork.clone();
            if let Some(name) = art_name.as_deref() {
                if let Some(tex) = self.artwork_texture(ui.ctx(), name) {
                    ui.add(egui::Image::new((tex.id(), Vec2::splat(76.))).corner_radius(8));
                }
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.art_job.is_none(),
                        egui::Button::new(if art_name.is_some() {
                            "Change picture…"
                        } else {
                            "Add picture…"
                        }),
                    )
                    .clicked()
                {
                    self.choose_artwork(before.clone());
                }
                if art_name.is_some() && ui.small_button("Remove picture").clicked() {
                    self.session.clips[i].artwork = None;
                    changed = true;
                }
                if self.art_job.is_some() {
                    ui.spinner();
                }
            });
            ui.add_space(6.);
            let c = &mut self.session.clips[i];
            ui.label("Name");
            changed |= ui.text_edit_singleline(&mut c.name).changed();
            ui.horizontal(|ui| {
                ui.label("Board");
                egui::ComboBox::from_id_salt("move_board")
                    .selected_text(&c.board)
                    .show_ui(ui, |ui| {
                        for b in &self.session.boards {
                            changed |= ui.selectable_value(&mut c.board, b.clone(), b).changed();
                        }
                    });
            });
            changed |= ui.checkbox(&mut c.favorite, "Favorite").changed();
            ui.separator();
            ui.label("Playback behavior");
            egui::ComboBox::from_id_salt("play_mode")
                .selected_text(c.mode.label())
                .show_ui(ui, |ui| {
                    for m in PlayMode::ALL {
                        changed |= ui.selectable_value(&mut c.mode, m, m.label()).changed();
                    }
                });
            muted(
                ui,
                match c.mode {
                    PlayMode::Restart => "Retrigger restarts this sound.",
                    PlayMode::Overlap => "Retrigger creates another voice.",
                    PlayMode::Toggle => "Retrigger stops an active sound.",
                    PlayMode::Loop => "Repeats until triggered again or stopped.",
                },
            );
            ui.add_space(6.);
            ui.label(RichText::new("Soundbite volume").size(16.).strong());
            let mut volume = if c.gain_db <= -99. {
                0.
            } else {
                db_gain(c.gain_db) * 100.
            };
            if ui
                .add(
                    egui::Slider::new(&mut volume, 0.0..=400.0)
                        .suffix("%")
                        .fixed_decimals(0),
                )
                .changed()
            {
                c.gain_db = if volume <= 0. {
                    -100.
                } else {
                    gain_db(volume / 100.).clamp(-100., 12.)
                };
                changed = true;
            }
            if ui.small_button("Reset to 100%").clicked() {
                c.gain_db = 0.;
                changed = true;
            }
            ui.separator();
            ui.label("Global shortcut");
            ui.horizontal(|ui| {
                ui.label(c.hotkey.map(|k| k.label()).unwrap_or("Unassigned".into()));
                if ui
                    .button(if c.hotkey.is_some() {
                        "Change shortcut"
                    } else {
                        "Add shortcut"
                    })
                    .clicked()
                {
                    edit = true;
                }
            });
            ui.separator();
            if ui
                .button(RichText::new("Remove from board").color(AMBER))
                .clicked()
            {
                remove = true;
            }
            muted(ui, "Removal preserves the original media on disk.");
        };
        if wide {
            egui::SidePanel::right("inspector")
                .resizable(true)
                .default_width(280.)
                .min_width(260.)
                .max_width(340.)
                .frame(frame())
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| content(ui));
                });
        } else {
            egui::Window::new("Soundbite details")
                .id(egui::Id::new("clip_details"))
                .default_width(300.)
                .resizable(true)
                .show(ctx, |ui| content(ui));
        }
        self.show_details = open;
        let newkey = self.session.clips[i].key();
        if before != newkey {
            if self
                .session
                .clips
                .iter()
                .enumerate()
                .any(|(j, c)| j != i && c.key() == newkey)
            {
                self.session.clips[i].board = old_board;
                self.notice = "That board already contains this sound".into();
            } else {
                self.send(Command::StopPad(before));
                self.selected = Some(newkey);
            }
        }
        if old_gain != self.session.clips[i].gain_db {
            self.send(Command::PadGain(
                self.session.clips[i].key(),
                db_gain(self.session.clips[i].gain_db),
            ));
        }
        if changed {
            self.keys_changed();
        }

        if edit {
            let c = &self.session.clips[i];
            self.edit_shortcut(Target::Pad(c.key()), c.hotkey);
        }
        if remove {
            let c = self.session.clips.remove(i);
            self.send(Command::StopPad(c.key()));
            self.selected = None;
            self.show_details = false;
            self.keys_changed();
        }
    }
    fn record_chord(&mut self, ctx: &egui::Context) {
        let Some(e) = self.shortcut_edit.as_mut().filter(|e| e.recording) else {
            return;
        };
        let event = ctx.input_mut(|i| {
            let found = i.events.iter().enumerate().find_map(|(idx, ev)| match ev {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => key_from_event(*key).map(|vk| (idx, vk, *modifiers)),
                _ => None,
            });
            if let Some((idx, _, _)) = found {
                i.events.remove(idx);
            }
            found.map(|(_, vk, m)| (vk, m))
        });
        if let Some((vk, m)) = event {
            e.draft = Shortcut {
                vk,
                ctrl: m.ctrl,
                alt: m.alt,
                shift: m.shift,
                win: e.draft.win,
            };
            e.recording = false;
            e.accept_bare = false;
            e.error.clear();
        }
    }
    fn shortcut_window(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.shortcut_edit.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let mut clear = false;
        let mut cancel = false;
        let label = match &e.target {
            Target::Stop => "Stop all".into(),
            Target::Pad(k) => self
                .clip_index(k)
                .map(|i| self.session.clips[i].name.clone())
                .unwrap_or("Soundbite".into()),
        };
        egui::Window::new("Configure shortcut").id(egui::Id::new("shortcut_editor")).open(&mut open).default_width(390.).collapsible(false).show(ctx,|ui|{
            ui.label(RichText::new(label).strong().size(18.));ui.label(RichText::new(e.draft.label()).color(ACCENT).size(23.).strong());
            if ui.button(if e.recording{"Press a key combination…"}else{"Record shortcut"}).clicked(){e.recording=!e.recording;}
            if e.recording{muted(ui,"Press a key with optional Ctrl, Alt or Shift. Set Win or numpad manually.");}
            ui.horizontal(|ui|{ui.checkbox(&mut e.draft.ctrl,"Ctrl");ui.checkbox(&mut e.draft.alt,"Alt");ui.checkbox(&mut e.draft.shift,"Shift");ui.checkbox(&mut e.draft.win,"Win");});
            egui::ComboBox::from_id_salt("shortcut_key").width(220.).selected_text(key_label(e.draft.vk)).show_ui(ui,|ui|{
                egui::ScrollArea::vertical().max_height(250.).show(ui,|ui|{for k in common_keys(){ui.selectable_value(&mut e.draft.vk,k,key_label(k));}});
            });
            ui.checkbox(&mut e.advanced,"Advanced virtual-key code");
            if e.advanced{ui.add(egui::DragValue::new(&mut e.draft.vk).range(8..=254).hexadecimal(2,true,true).prefix("0x"));muted(ui,"Use a documented Win32 virtual-key code for additional keyboard keys.");}
            if !(e.draft.ctrl||e.draft.alt||e.draft.shift||e.draft.win){ui.label(RichText::new("Single-key global shortcuts can intercept normal typing or game controls.").color(AMBER));ui.checkbox(&mut e.accept_bare,"Allow this unmodified key");}
            muted(ui,"One keyboard chord per soundbite. Windows may reserve a combination or another app may already own it.");
            if !e.error.is_empty(){ui.label(RichText::new(&e.error).color(AMBER));}
            ui.horizontal(|ui|{save=primary(ui,"Save shortcut").clicked();clear=ui.button("Clear").clicked();cancel=ui.button("Cancel").clicked();});
        });
        if save {
            if !e.draft.valid() {
                e.error = if e.draft.vk == 0x7B {
                    "F12 is reserved for the Windows debugger".into()
                } else {
                    "Choose a valid non-modifier virtual key".into()
                };
            } else if !(e.draft.ctrl
                || e.draft.alt
                || e.draft.shift
                || e.draft.win
                || e.accept_bare)
            {
                e.error = "Confirm use of a global single-key shortcut".into();
            } else if let Some(c) = self.shortcut_conflict(&e.target, e.draft) {
                e.error = c;
            } else {
                self.set_shortcut(&e.target, Some(e.draft));
                return;
            }
        }
        if clear {
            self.set_shortcut(&e.target, None);
            return;
        }
        if cancel || !open {
            self.hotkeys_dirty = true;
            self.last_keys = Instant::now();
            return;
        }
        self.shortcut_edit = Some(e);
    }
    fn settings(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = self.show_settings;
        let mut configure_stop = false;
        egui::Window::new("Audio & settings").id(egui::Id::new("audio_settings")).open(&mut open).default_width(480.).resizable(true).scroll(true).show(ctx,|ui|{
            ui.label(RichText::new("Playback output").size(19.).strong());
            muted(ui,"Choose the Voicemeeter AUX Input (recommended) or Voicemeeter Input playback device. Banana controls monitoring, microphone EQ, noise processing and B1/B2 routing.");
            ui.label("Playback backend");
            let old_backend=self.session.output_backend;
            egui::ComboBox::from_id_salt("backend").selected_text(self.session.output_backend.label()).show_ui(ui,|ui|{for backend in OutputBackend::ALL{ui.selectable_value(&mut self.session.output_backend,backend,backend.label());}});
            if old_backend!=self.session.output_backend {self.outputs.clear();self.refresh();self.connect();}
            let backend=self.session.output_backend;
            let old=self.session.active_output().clone();
            endpoint_combo(ui,"playback",self.session.active_output_mut(),&self.outputs,ui.available_width().min(430.));
            if old!=*self.session.active_output(){self.connect();}
            ui.horizontal(|ui|{if ui.button("Refresh devices").clicked(){self.refresh();}if ui.button("Reconnect").clicked(){self.connect();}
                if ui.button("Select AUX").clicked(){let candidates:Vec<_>=self.outputs.iter().filter(|e|voice_rank(&e.label)==0).collect();if candidates.len()==1{*self.session.active_output_mut()=Some(candidates[0].key.clone());self.connect();}else{self.notice="Choose the intended AUX device from the list (missing or multiple matches).".into();}}
            });
            if backend==OutputBackend::VoicemeeterDirect {
                ui.label("Output sample rate · Follow Banana's engine");
                ui.label("Output buffering · Engine callback (automatic)");
                muted(ui,"Experimental: Direct uses the installed Voicemeeter Remote API input callback. Select VAIO or AUX; enable A1 and B1/B2 on that strip as desired. Existing input audio is passed through. Close other input-insert clients. Reconnect after restarting Banana's audio engine.");
            } else {
                ui.label("Output sample rate"); let old_rate=self.session.active_rate();let mut rate=old_rate;
                egui::ComboBox::from_id_salt("output_rate").selected_text(rate.label_for(backend)).show_ui(ui,|ui|{for v in OutputRate::ALL{ui.selectable_value(&mut rate,v,v.label_for(backend));}});
                ui.label("Output buffering"); let old_buffer=self.session.active_buffer();let mut buffer=old_buffer;
                egui::ComboBox::from_id_salt("output_buffer").selected_text(buffer.label_for(backend)).show_ui(ui,|ui|{for v in OutputBuffer::ALL{ui.selectable_value(&mut buffer,v,v.label_for(backend));}});
                if old_rate!=rate || old_buffer!=buffer{self.session.set_active_rate(rate);self.session.set_active_buffer(buffer);self.connect();}
                if backend==OutputBackend::Mme {muted(ui,"MME uses queued stereo PCM through WinMM. Start with automatic rate and buffering. Windows may convert to the device mix format.");}
                else {muted(ui,"WASAPI uses the selected endpoint mix rate by default. Do not force the A1 hardware rate if the virtual endpoint rejects it.");}
            }
            ui.label(RichText::new(&self.system_status).color(MUTED).size(12.));
            ui.separator();ui.label(RichText::new("Global shortcuts").size(18.).strong());
            ui.horizontal(|ui| {
                if toggle(ui, &mut self.hotkeys_enabled).changed() {
                    if !self.hotkeys_enabled { self.hotkeys.take(); self.hotkey_status = "Global shortcuts disabled".into(); }
                    self.hotkeys_dirty=true; self.last_keys=Instant::now();
                }
                ui.label(if self.hotkeys_enabled { "Enabled" } else { "Disabled" });
            });
            muted(ui,&self.hotkey_status);
            ui.horizontal(|ui|{ui.label(format!("Stop all: {}",self.session.stop_hotkey.map(|s|s.label()).unwrap_or("Unassigned".into())));if ui.button("Configure").clicked(){configure_stop=true;}});
            ui.separator();ui.label(RichText::new("Window").size(18.).strong());
            if ui.checkbox(&mut self.session.compact,"Always on top").changed(){ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.session.compact{egui::WindowLevel::AlwaysOnTop}else{egui::WindowLevel::Normal}));self.dirty=true;}
            if ui.button("Minimize to taskbar").clicked(){ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));}
            ui.separator();ui.label(RichText::new("Diagnostics").size(18.).strong());
            let m=&self.engine.meters;let rate=m.output_rate.load(REL);let requested=m.requested_buffer_frames.load(REL);let callback=m.callback_frames.load(REL);let channels=m.output_channels.load(REL);let format=m.output_format.lock().map(|s|s.clone()).unwrap_or_default();
            let transport=m.transport.lock().map(|s|s.clone()).unwrap_or_default();
            let detail=format!("{} · {} Hz · {} ch · {} · {} {} · block {} frames",transport,rate,channels,format,if backend==OutputBackend::Mme{"queued buffer"}else{"requested buffer"},if requested==0{"device default".into()}else{format!("{requested} frames")},callback);
            let counters=format!("Decoder/capture underruns {} · capture overruns {} · MME queue empty {} · faults {}",m.underruns.load(REL),m.overruns.load(REL),m.driver_queue_empty.load(REL),m.faults.load(REL));
            let clock_ms=m.clock_ms.load(REL);let clock_frames=m.clock_frames.load(REL);
            let clock=format!("Rendered {} frames · callback clock {} · Direct sync flag {} · Direct busy {}",m.rendered_frames.load(REL),if clock_ms>=2000{format!("{:.0} frames/s (average over {:.1}s)",clock_frames as f64*1000./clock_ms as f64,clock_ms as f64/1000.)}else{"measuring…".into()},m.direct_sync.load(REL),m.direct_busy.load(REL));
            let fault=m.last_fault.lock().map(|s|s.clone()).unwrap_or_default();
            muted(ui,&detail); muted(ui,&counters);muted(ui,&clock);
            if !fault.is_empty(){ui.label(RichText::new(&fault).color(AMBER));}
            if ui.small_button("Copy audio diagnostics").clicked(){ui.ctx().copy_text(format!("{}\n{}\n{}\n{}\n{}",self.system_status,detail,counters,clock,fault));}
            ui.separator(); ui.label(RichText::new("Soundbite storage").size(18.).strong());
            ui.label(media::media_directory(&self.root,&self.session).display().to_string());
            muted(ui,"Choose a folder on a local drive. Existing clips are copied and verified; originals remain in their previous folder.");
            if ui.add_enabled(!self.import_busy&&!self.capture_pending&&self.storage_move.is_none()&&!self.save_blocked,egui::Button::new("Change storage folder…")).clicked(){self.change_storage();}
            if self.storage_move.is_some() { ui.spinner(); muted(ui,"Copying library…"); }
            if ui.button("Save library settings now").clicked()&&!self.save_blocked{match media::save(&self.root,&self.session){Ok(())=>{self.dirty=false;self.notice="Settings saved".into();},Err(e)=>self.notice=e}}
        });
        self.show_settings = open;
        if configure_stop {
            self.edit_shortcut(Target::Stop, self.session.stop_hotkey);
        }
    }
    fn import_window(&mut self, ctx: &egui::Context) {
        if !self.show_import {
            return;
        }
        let mut open = self.show_import;
        egui::Window::new("Import sounds").id(egui::Id::new("import_dialog")).open(&mut open).default_width(480.).resizable(true).scroll(true).show(ctx,|ui|{
            ui.label(RichText::new("Local files").size(18.).strong());
            ui.horizontal(|ui|{ui.label("Target board");egui::ComboBox::from_id_salt("target_board").selected_text(&self.board).show_ui(ui,|ui|{for b in &self.session.boards{ui.selectable_value(&mut self.board,b.clone(),b);}});});
            ui.add_enabled_ui(self.import_available(),|ui|ui.horizontal(|ui|{if primary(ui,"Choose files").clicked(){self.files();}if ui.button("Scan folder").clicked(){self.folder();}}));
            muted(ui,"Drop audio files, folders or ZIP audio archives anywhere in the window. Supported formats include WAV, MP3, FLAC, OGG, AAC, M4A and AIFF.");
            ui.separator();ui.label(RichText::new("Capture audio").size(18.).strong());
            muted(ui,"Record a selected microphone, line input or playback loopback. Capture runs until you finish it, and uses disk storage instead of growing memory. It does not route live audio.");
            ui.add_enabled_ui(self.import_available(),|ui|{
                endpoint_combo(ui,"capture",&mut self.capture_source,&self.inputs,ui.available_width().min(420.));
                if ui.button("Refresh capture devices").clicked() { self.refresh(); }
                ui.checkbox(&mut self.split,"Automatically split on silence");
                if self.split{ui.add(egui::Slider::new(&mut self.threshold,-70.0..=-15.0).suffix(" dB").text("Silence threshold"));}
                if ui.add_enabled(self.capture_source.is_some(),egui::Button::new("Start capture").fill(Color32::from_rgb(34,104,93))).clicked(){let k=self.capture_source.clone().unwrap();self.capture_board=self.board.clone();if self.send(Command::StartCapture(k, media::media_directory(&self.root, &self.session))){self.capture_pending=true;self.capture_finishing=false;}}
            });
            if self.capture_pending { self.capture_controls(ui); }
            else if self.import_busy{ui.spinner();}
        });
        self.show_import = open;
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        self.record_chord(ctx);
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        ctx.request_repaint_after(Duration::from_millis(if minimized {
            250
        } else if self.active.is_empty() && !self.capture_pending {
            200
        } else {
            100
        }));
        // Consume the OS drop event exactly once even if egui performs another pass.
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if !dropped.is_empty() {
            let paths: Vec<_> = dropped.into_iter().filter_map(|f| f.path).collect();
            if paths.is_empty() {
                self.notice = "Drop local audio files or folders from File Explorer".into();
            } else if self.import(Job::Import(paths, self.board.clone())) {
                self.scope = Scope::Board(self.board.clone());
                self.search.clear();
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && (self.capture_pending || self.import_busy)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.notice = "Finish the capture or audio import before closing".into();
        }
        self.header(ctx);
        self.footer(ctx);
        self.sidebar(ctx);
        self.details(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(16))
            .show(ctx, |ui| self.grid(ui));
        self.settings(ctx);
        self.import_window(ctx);
        self.shortcut_window(ctx);
        if !ctx.input(|i| i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("external_audio_drop"),
            ));
            let rect = ctx.screen_rect().shrink(5.);
            painter.rect_filled(rect, 10., Color32::from_black_alpha(180));
            painter.rect_stroke(
                rect,
                10.,
                Stroke::new(2_f32, ACCENT),
                egui::StrokeKind::Inside,
            );
            let label = if self.import_available() {
                format!("Drop to import into {}", self.board)
            } else {
                "Finish the current operation before importing".into()
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(19.),
                INK,
            );
        } else if let Some(key) = egui::DragAndDrop::payload::<PadKey>(ctx) {
            if let (Some(i), Some(pos)) = (self.clip_index(&key), ctx.pointer_hover_pos()) {
                let name: String = self.session.clips[i].name.chars().take(32).collect();
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::new("move_soundbite"),
                ));
                let galley = painter.layout_no_wrap(
                    format!("Move {name}"),
                    egui::FontId::proportional(13.),
                    INK,
                );
                let rect = Rect::from_min_size(
                    pos + Vec2::new(12., 16.),
                    galley.size() + Vec2::new(18., 12.),
                );
                painter.rect_filled(rect, 6., TILE);
                painter.rect_stroke(
                    rect,
                    6.,
                    Stroke::new(1_f32, ACCENT),
                    egui::StrokeKind::Inside,
                );
                painter.galley(rect.min + Vec2::new(9., 6.), galley, INK);
                ctx.request_repaint();
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if !self.save_blocked {
            let _ = media::save(&self.root, &self.session);
        }
    }
}

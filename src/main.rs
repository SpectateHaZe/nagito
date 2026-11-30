#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod capture;
mod input;
mod psn;
mod remote;
mod theme;
mod video;
mod widgets;

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Stroke, StrokeKind};
use eframe::egui_wgpu::{self, wgpu};
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::*;
use video::{FrameSlot, Look, Scaler};

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Source {
    RemotePlay,
    Capture,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Mode {
    Responsive,
    Smooth,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Res {
    P1080,
    P720,
}

/// How finished frames reach the screen: the trade between delay, tearing and smoothness.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Present {
    LowDelay,
    Tearing,
    Vsync,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum SettingsTab {
    Stream,
    Display,
    Controller,
    Kbm,
    Consoles,
}

impl SettingsTab {
    const ALL: [Self; 5] = [Self::Stream, Self::Display, Self::Controller, Self::Kbm, Self::Consoles];

    fn label(self) -> &'static str {
        match self {
            Self::Stream => "Stream",
            Self::Display => "Display & Audio",
            Self::Controller => "Controller",
            Self::Kbm => "Keyboard & Mouse",
            Self::Consoles => "Consoles & PSN",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Stream => "Video resolution, frame rate, codec and network bandwidth for Remote Play.",
            Self::Display => "How frames reach your monitor, fullscreen behavior and master audio level.",
            Self::Controller => "DualSense haptics, adaptive triggers, sensors and button remapping.",
            Self::Kbm => "Raw mouse aiming and full keyboard, mouse button and scroll bindings.",
            Self::Consoles => "Your PSN account ID, saved PS5 links and friend invites.",
        }
    }

    fn step(self, delta: isize) -> Self {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0) as isize;
        let next = (i + delta).clamp(0, Self::ALL.len() as isize - 1) as usize;
        Self::ALL[next]
    }
}

/// Everything nagito remembers between launches.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    source: Source,
    mode: Mode,
    scaler: Scaler,
    sharpness: f32,
    video: Option<String>,
    capture_mode: Option<capture::CamMode>,
    audio: Option<String>,
    res: Res,
    bitrate_mbps: u32,
    fps: u32,
    hevc: bool,
    present: Present,
    start_fullscreen: bool,
    show_stats: bool,
    volume: f32,
    rumble: bool,
    triggers: bool,
    motion: bool,
    touchpad: bool,
    haptics: bool,
    mic: bool,
    button_map: [u8; 16],
    kbm: bool,
    mouse_sens: f32,
    aim_dead_zone: f32,
    invert_y: bool,
    keys: Vec<String>,
    /// Bumped when the default key layout changes, so old saved layouts get the new defaults once.
    keys_version: u32,
    account_id: String,
    consoles: Vec<remote::Linked>,
    console: Option<String>,
}

impl Settings {
    fn quality(&self) -> remote::Quality {
        let (width, height) = match self.res {
            Res::P1080 => (1920, 1080),
            Res::P720 => (1280, 720),
        };
        remote::Quality {
            width,
            height,
            fps: self.fps as i32,
            bitrate_kbps: self.bitrate_mbps as i32 * 1000,
            hevc: self.hevc,
            rumble: self.rumble,
            triggers: self.triggers,
            motion: self.motion,
            touchpad: self.touchpad,
            haptics: self.haptics,
            mic: self.mic,
            button_map: self.button_map,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: Source::Capture,
            mode: Mode::Responsive,
            scaler: Scaler::Fsr,
            sharpness: 0.5,
            video: None,
            capture_mode: None,
            audio: None,
            res: Res::P1080,
            bitrate_mbps: 50, // wired LAN handles this easily; 15 is chiaki's Wi-Fi-safe default
            fps: 60,
            hevc: true,
            present: Present::LowDelay,
            start_fullscreen: false,
            show_stats: true,
            volume: 1.0,
            rumble: true,
            triggers: true,
            motion: true,
            touchpad: true,
            haptics: true,
            mic: true,
            button_map: std::array::from_fn(|i| i as u8),
            kbm: false,
            mouse_sens: 1.0,
            aim_dead_zone: 0.2,
            invert_y: false,
            keys: input::defaults(),
            keys_version: KEYS_VERSION,
            account_id: String::new(),
            consoles: vec![],
            console: None,
        }
    }
}

const KEYS_VERSION: u32 = 3;

type LiveKey = (capture::VideoDevice, Option<capture::CamMode>, Option<String>);

enum Session {
    Capture(capture::Session),
    Remote(remote::Stream),
}

/// What is producing frames right now. Capture runs on the launcher too, so preview and play share it.
struct Live {
    key: Option<LiveKey>,
    session: Session,
    slot: Arc<FrameSlot>,
}

/// One console as the launcher shows it: found on the network, linked, or both.
#[derive(Clone)]
struct Console {
    id: String,
    name: String,
    addr: String,
    ps5: bool,
    app: String,
    power: Option<remote::Power>,
    linked: Option<remote::Linked>,
}

struct LinkForm {
    console: Console,
    pin: String,
    running: Option<remote::Link>,
    error: Option<String>,
}

/// Hosting side of an invite: router setup runs in the background, then the link is shown.
struct Share {
    console: remote::Linked,
    job: Arc<std::sync::Mutex<Option<(i32, String)>>>,
    ports: Option<i32>,
    addr: String,
}

enum Action {
    Play,
    Wake,
    Link,
    Nothing,
}

struct App {
    s: Settings,
    videos: Vec<capture::VideoDevice>,
    audios: Vec<String>,
    video: Option<capture::VideoDevice>,
    live: Option<Live>,
    playing: bool,
    settings_open: bool,
    settings_tab: SettingsTab,
    editing_psn: bool,
    discovery: Option<remote::Discovery>,
    discovery_failed: bool,
    link: Option<LinkForm>,
    notice: Option<(String, bool, Instant)>,
    psn_redirect: String,
    psn_job: Option<Arc<std::sync::Mutex<Option<Result<String, String>>>>>,
    pin_entry: String,
    invite_entry: String,
    share: Option<Share>,
    discovery_extra: Vec<String>,
    /// The action being rebound, and whether the click that started it has been released.
    rebinding: Option<(usize, bool)>,
    kbm: input::Kbm,
    grabbed: bool,
    #[cfg(target_os = "macos")]
    pacer: MacPacer,
}

#[cfg(target_os = "macos")]
struct MacPacer {
    state: Arc<(std::sync::Mutex<Option<Instant>>, std::sync::Condvar)>,
    started: bool,
}

#[cfg(target_os = "macos")]
impl MacPacer {
    fn new() -> Self {
        Self { state: Arc::new((std::sync::Mutex::new(None), std::sync::Condvar::new())), started: false }
    }

    /// Wakes egui right at `target`: sleeps until ~1.5 ms before, then spins to avoid macOS CFRunLoopTimer coalescing slop.
    fn arm(&mut self, target: Instant, ctx: &egui::Context) {
        if !self.started {
            self.started = true;
            let state = self.state.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let (lock, cv) = &*state;
                let mut g = lock.lock().unwrap();
                loop {
                    let Some(deadline) = *g else {
                        g = cv.wait(g).unwrap();
                        continue;
                    };
                    let now = Instant::now();
                    if let Some(sleep_for) = deadline.checked_duration_since(now).and_then(|d| d.checked_sub(Duration::from_micros(1500))) {
                        g = cv.wait_timeout(g, sleep_for).unwrap().0;
                        continue;
                    }
                    *g = None;
                    drop(g);
                    while Instant::now() < deadline {
                        std::hint::spin_loop();
                    }
                    c.request_repaint();
                    g = lock.lock().unwrap();
                }
            });
        }
        let (lock, cv) = &*self.state;
        let mut g = lock.lock().unwrap();
        if g.is_none_or(|cur| target < cur) {
            *g = Some(target);
            cv.notify_one();
        }
    }
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        theme::install(&cc.egui_ctx);
        let rs = cc.wgpu_render_state.as_ref().expect("nagito needs the wgpu renderer");
        video::install(rs);
        let mut s: Settings = cc.storage.and_then(|st| eframe::get_value(st, "nagito")).unwrap_or_default();
        #[cfg(not(target_os = "windows"))]
        if s.scaler == Scaler::RtxVideo {
            s.scaler = Scaler::Fsr;
        }
        if std::env::var_os("NAGITO_SCREENSHOT_REMOTE").is_some() {
            s.source = Source::RemotePlay;
        }
        if std::env::var_os("NAGITO_SCREENSHOT_CAPTURE").is_some() {
            s.source = Source::Capture;
        }
        let settings_tab = match std::env::var("NAGITO_SCREENSHOT_TAB").ok().as_deref() {
            Some("display") => SettingsTab::Display,
            Some("controller") => SettingsTab::Controller,
            Some("kbm") => SettingsTab::Kbm,
            Some("consoles") => SettingsTab::Consoles,
            _ => SettingsTab::Stream,
        };
        let mut app = Self {
            s,
            videos: vec![],
            audios: vec![],
            video: None,
            live: None,
            playing: false,
            settings_open: std::env::var_os("NAGITO_SCREENSHOT_SETTINGS").is_some(),
            settings_tab,
            editing_psn: false,
            discovery: None,
            discovery_failed: false,
            link: None,
            notice: None,
            psn_redirect: String::new(),
            psn_job: None,
            pin_entry: String::new(),
            invite_entry: String::new(),
            share: None,
            discovery_extra: vec![],
            rebinding: None,
            kbm: input::Kbm::default(),
            grabbed: false,
            #[cfg(target_os = "macos")]
            pacer: MacPacer::new(),
        };
        if app.s.keys.len() != input::DEFAULT.len() || app.s.keys_version < KEYS_VERSION {
            app.s.keys = input::defaults();
            app.s.keys_version = KEYS_VERSION;
        }
        app.rescan();
        if std::env::var_os("NAGITO_TEST_PATTERN").is_some() {
            // Dev aid: play a synthetic 30 fps source with frame generation, no console or camera needed.
            let slot = Arc::new(FrameSlot::default());
            let c = cc.egui_ctx.clone();
            let session = capture::test_pattern(slot.clone(), move || c.request_repaint());
            app.live = Some(Live { key: None, session: Session::Capture(session), slot });
            app.playing = true;
            app.s.mode = Mode::Smooth;
            app.s.show_stats = true;
        }
        app
    }

    fn look(&self) -> Look {
        Look { scaler: self.s.scaler, sharpness: self.s.sharpness, frame_gen: self.s.mode == Mode::Smooth }
    }

    fn rescan(&mut self) {
        self.videos = capture::video_devices();
        self.audios = capture::audio_inputs();
        let saved = self.s.video.clone();
        self.video = self.videos.iter().find(|v| Some(&v.name) == saved.as_ref()).or(self.videos.first()).cloned();
        if self.s.audio.as_ref().is_none_or(|a| !self.audios.contains(a)) {
            self.s.audio = self.video.as_ref().and_then(|v| capture::guess_audio(&v.name, &self.audios));
        }
        self.live = None; // reopen the device after a rescan
    }

    /// Keep the capture session matching the chosen devices; a Remote Play stream only lives while playing.
    fn sync_live(&mut self, ctx: &egui::Context) {
        if self.s.source == Source::RemotePlay {
            if !self.playing || self.live.as_ref().is_some_and(|l| l.key.is_some()) {
                self.live = None;
            }
            let extra: Vec<String> = self.s.consoles.iter().filter(|l| l.shared).map(|l| l.addr.clone()).collect();
            if extra != self.discovery_extra {
                self.discovery = None; // restart so shared consoles get pinged too
                self.discovery_failed = false;
                self.discovery_extra = extra;
            }
            if self.discovery.is_none() && !self.discovery_failed {
                let c = ctx.clone();
                self.discovery = remote::Discovery::start(&self.discovery_extra, move || c.request_repaint());
                self.discovery_failed = self.discovery.is_none();
            }
            return;
        }
        let want: Option<LiveKey> = self.video.clone().map(|v| (v, self.s.capture_mode, self.s.audio.clone()));
        if self.live.as_ref().and_then(|l| l.key.as_ref()) == want.as_ref() && self.live.is_some() == want.is_some() {
            return;
        }
        self.live = None; // stop the old device before opening the new one
        self.live = want.map(|key| {
            let slot = Arc::new(FrameSlot::default());
            let c = ctx.clone();
            let session = capture::start(key.0.clone(), key.1, key.2.clone(), slot.clone(), move || c.request_repaint());
            Live { key: Some(key), session: Session::Capture(session), slot }
        });
    }

    fn stats(&self) -> Option<video::Stats> {
        self.live.as_ref().map(|l| l.slot.stats.lock().unwrap().clone())
    }

    fn signal_ok(&self) -> bool {
        self.stats().is_some_and(|s| s.width > 0 && s.error.is_none())
    }

    fn consoles(&self) -> Vec<Console> {
        let found = self.discovery.as_ref().map(|d| d.hosts()).unwrap_or_default();
        let mut list: Vec<Console> = found
            .into_iter()
            .map(|h| Console {
                linked: self.s.consoles.iter().find(|l| l.host_id == h.id).cloned(),
                id: h.id,
                name: h.name,
                addr: h.addr,
                ps5: h.ps5,
                app: h.app,
                power: Some(h.power),
            })
            .collect();
        for l in &self.s.consoles {
            if !list.iter().any(|c| c.id == l.host_id) {
                list.push(Console { id: l.host_id.clone(), name: l.name.clone(), addr: l.addr.clone(), ps5: l.ps5, app: String::new(), power: None, linked: Some(l.clone()) });
            }
        }
        list
    }

    fn selected_console(&self) -> Option<Console> {
        let list = self.consoles();
        list.iter().find(|c| Some(&c.id) == self.s.console.as_ref()).or(list.first()).cloned()
    }

    fn action(&self) -> (Action, &'static str) {
        match self.s.source {
            Source::Capture if self.signal_ok() => (Action::Play, "Start playing"),
            Source::Capture => (Action::Nothing, "Start playing"),
            Source::RemotePlay => match self.selected_console() {
                None => (Action::Nothing, "Start playing"),
                Some(c) if c.linked.is_none() => (Action::Link, "Link this console"),
                Some(c) if c.power == Some(remote::Power::Resting) => (Action::Wake, "Wake up console"),
                Some(c) if c.power == Some(remote::Power::Ready) => (Action::Play, "Start playing"),
                // a friend's console may not answer pings through their router, so let the user try anyway
                Some(c) if c.linked.as_ref().is_some_and(|l| l.shared) => (Action::Play, "Connect over the internet"),
                Some(_) => (Action::Nothing, "Start playing"),
            },
        }
    }

    fn notify(&mut self, text: impl Into<String>, ok: bool) {
        self.notice = Some((text.into(), ok, Instant::now()));
    }

    fn run_action(&mut self, ctx: &egui::Context) {
        match self.action().0 {
            Action::Nothing => {}
            Action::Link => {
                if let Some(c) = self.selected_console() {
                    self.link = Some(LinkForm { console: c, pin: String::new(), running: None, error: None });
                }
            }
            Action::Wake => {
                let Some(l) = self.selected_console().and_then(|c| c.linked) else { return };
                if remote::wake(&l) {
                    self.notify("Wake-up sent. The PS5 takes about 20 seconds to be ready.", true);
                } else {
                    self.notify("Could not reach the console to wake it.", false);
                }
            }
            Action::Play => {
                if self.s.source == Source::Capture {
                    self.play(ctx, true);
                    return;
                }
                let owner = self.selected_console().and_then(|c| c.linked).and_then(|l| l.account_id);
                let Some(account) = remote::parse_account_id(owner.as_deref().unwrap_or(&self.s.account_id)) else {
                    self.notify("Add your PSN account ID in the sidebar or Settings first.", false);
                    return;
                };
                let Some(mut linked) = self.selected_console().and_then(|c| c.linked.map(|l| (l, c.addr))).map(|(mut l, a)| {
                    l.addr = a; // the console may have a new IP since linking
                    l
                }) else {
                    return;
                };
                linked.addr = linked.addr.trim().to_owned();
                let slot = Arc::new(FrameSlot::default());
                let c = ctx.clone();
                match remote::Stream::start(&linked, account, &self.s.quality(), slot.clone(), move || c.request_repaint()) {
                    Ok(stream) => {
                        self.live = Some(Live { key: None, session: Session::Remote(stream), slot });
                        self.play(ctx, true);
                    }
                    Err(e) => self.notify(e, false),
                }
            }
        }
    }

    fn play(&mut self, ctx: &egui::Context, on: bool) {
        self.playing = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on && (self.s.mode == Mode::Smooth || self.s.start_fullscreen)));
    }

    fn mode_note(&self) -> &'static str {
        match self.s.mode {
            Mode::Responsive => "Shows each frame immediately for lowest delay.",
            Mode::Smooth => "Generates an in-between frame so 30 fps plays at 60 (+17 ms delay).",
        }
    }

    fn scaler_name(&self) -> &'static str {
        match self.s.scaler {
            Scaler::RtxVideo => "RTX VSR",
            Scaler::Fsr => "FSR 1",
            Scaler::Bicubic => "Bicubic",
            Scaler::Bilinear => "Basic",
        }
    }

    fn launcher(&mut self, ui: &mut egui::Ui, full: Rect) {
        let ctx = ui.ctx().clone();
        let m = (full.width() * 0.025).clamp(18.0, 34.0);
        let inner = full.shrink(m);

        // Top bar: brand wordmark + Play / Settings switcher + live status chip.
        let word = ui.painter().text(pos2(inner.left(), inner.top() + 18.0), Align2::LEFT_CENTER, "nagito", display(32.0), PAPER);
        let tabs_rect = Rect::from_min_size(pos2(word.right() + 24.0, inner.top() + 1.0), vec2(180.0, 34.0));
        let was_settings = self.settings_open;
        widgets::top_tabs(ui, tabs_rect, &mut self.settings_open, &[(false, "Play"), (true, "Settings")]);
        if self.settings_open != was_settings {
            self.rebinding = None;
        }
        let (status, ok) = self.status_line();
        widgets::status_chip(ui, pos2(inner.right(), inner.top() + 18.0), &status, ok);

        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 56.0), inner.max);
        let notice_area;
        if self.settings_open {
            self.settings_view(ui, body);
            notice_area = body;
        } else {
            let gap = (full.width() * 0.018).clamp(16.0, 24.0);
            let side_w = (body.width() * 0.31).clamp(312.0, 380.0);
            let side = Rect::from_min_max(pos2(body.right() - side_w, body.top()), body.max);
            let stage = Rect::from_min_max(body.min, pos2(side.left() - gap, body.bottom()));
            if self.link.is_some() {
                self.link_stage(ui, stage);
            } else {
                self.stage(ui, stage);
            }
            self.sidebar(ui, side, &ctx);
            notice_area = stage;
        }

        if let Some((text, good, at)) = &self.notice {
            if at.elapsed() < Duration::from_secs(6) {
                let r = Rect::from_center_size(pos2(notice_area.center().x, notice_area.bottom() - 56.0), vec2((notice_area.width() - 48.0).min(560.0), 42.0));
                let p = ui.painter();
                p.rect_filled(r, 12.0, PANEL_HI);
                p.rect_stroke(r, 12.0, Stroke::new(1.0, if *good { SIGNAL.gamma_multiply(0.5) } else { FLARE.gamma_multiply(0.6) }), StrokeKind::Inside);
                p.circle_filled(pos2(r.left() + 18.0, r.center().y), 4.5, if *good { SIGNAL } else { FLARE });
                p.text(pos2(r.left() + 32.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(14.5), PAPER);
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing && self.rebinding.is_none() {
            let (comma, esc, enter, up, down) = ctx.input(|i| {
                (
                    i.modifiers.command && i.key_pressed(egui::Key::Comma),
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                )
            });
            if comma {
                self.settings_open = !self.settings_open;
            } else if esc {
                if self.link.is_some() {
                    self.link = None;
                } else if self.settings_open {
                    self.settings_open = false;
                }
            } else if self.settings_open {
                if up {
                    self.settings_tab = self.settings_tab.step(-1);
                } else if down {
                    self.settings_tab = self.settings_tab.step(1);
                }
            } else if self.link.is_none() && enter {
                self.run_action(&ctx);
            }
        }
    }

    fn status_line(&self) -> (String, bool) {
        if self.s.source == Source::RemotePlay {
            if self.discovery_failed {
                return ("Remote Play network error".into(), false);
            }
            return match self.selected_console() {
                None => ("Looking for consoles…".into(), false),
                Some(c) => match (&c.linked, &c.power) {
                    (None, _) => (format!("{} · not linked", c.name), false),
                    (_, Some(remote::Power::Ready)) => (format!("{} is ready", c.name), true),
                    (_, Some(remote::Power::Resting)) => (format!("{} is resting", c.name), false),
                    (Some(l), None) if l.shared => (format!("{} · shared over internet", c.name), true),
                    _ => (format!("{} is offline", c.name), false),
                },
            };
        }
        match self.stats() {
            None => ("No capture card connected".into(), false),
            Some(s) if s.error.is_some() => ("Capture card stopped".into(), false),
            Some(s) if s.width == 0 => ("Waiting for signal…".into(), false),
            Some(s) => (format!("{}×{} at {:.0} fps", s.width, s.height, s.source_fps), true),
        }
    }

    fn screen_rect(area: Rect) -> Rect {
        Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - 34.0))
    }

    /// The big preview / console hero stage on the left of the launcher.
    fn stage(&mut self, ui: &mut egui::Ui, area: Rect) {
        let screen = Self::screen_rect(area);
        let mut size = screen.shrink(6.0).size();
        if size.x / size.y > 16.0 / 9.0 {
            size.x = size.y * 16.0 / 9.0;
        } else {
            size.y = size.x * 9.0 / 16.0;
        }
        let p = ui.painter();
        p.rect_filled(screen, 16.0, DEEP);
        p.rect_stroke(screen, 16.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let cap_y = screen.bottom() + 19.0;

        if self.s.source == Source::RemotePlay {
            self.remote_stage(ui, screen, cap_y);
            return;
        }

        let stats = self.stats();
        match (&self.live, &stats) {
            (Some(live), Some(s)) if s.width > 0 && s.error.is_none() => {
                let ppp = ui.ctx().pixels_per_point();
                let video_rect = Rect::from_center_size(screen.center(), size);
                p.add(egui_wgpu::Callback::new_paint_callback(
                    video_rect,
                    video::VideoPaint { slot: live.slot.clone(), size_px: [(video_rect.width() * ppp) as u32, (video_rect.height() * ppp) as u32], look: self.look() },
                ));
            }
            _ => {
                let (pill, pill_fill, pill_fg, title, hint, show_scan) = match &stats {
                    None => ("Capture card", LAMP_DIM, LAMP, "No capture card detected", "Plug in your HDMI capture card, then scan for devices.", true),
                    Some(s) if s.error.is_some() => ("Stopped", FLARE_DIM, FLARE, "Capture card stopped", s.error.as_deref().unwrap_or(""), true),
                    _ => ("Waiting", LAMP_DIM, LAMP, "Waiting for picture", "Turn on your PS5 and check the HDMI cable going into the capture card.", false),
                };
                let box_w = (screen.width() - 64.0).min(480.0);
                let hero = Rect::from_center_size(screen.center(), vec2(box_w, 210.0));
                let mut do_scan = false;
                ui.scope_builder(egui::UiBuilder::new().max_rect(hero), |ui| {
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        widgets::badge(ui, pill, pill_fill, pill_fg);
                        ui.label(egui::RichText::new(title).font(display(38.0)).color(PAPER));
                        ui.label(egui::RichText::new(hint).size(15.0).color(HAZE));
                        if show_scan {
                            ui.add_space(6.0);
                            if ui.add(egui::Button::new("Scan for devices").min_size(vec2(160.0, 34.0))).clicked() {
                                do_scan = true;
                            }
                        }
                    });
                });
                if do_scan {
                    self.rescan();
                }
            }
        }
        if let Some(v) = &self.video {
            ui.painter().text(pos2(screen.left() + 4.0, cap_y), Align2::LEFT_CENTER, &v.name, FontId::proportional(14.5), PAPER);
        }
        if let Some(s) = stats.filter(|s| s.width > 0) {
            let sound = match (&self.s.audio, &s.audio) {
                (_, Some(err)) => err.clone(),
                (Some(_), None) => "Sound on".into(),
                (None, None) => "Sound off".into(),
            };
            ui.painter().text(pos2(screen.right() - 4.0, cap_y), Align2::RIGHT_CENTER, sound, FontId::proportional(14.0), HAZE);
        } else {
            ui.painter().text(pos2(screen.right() - 4.0, cap_y), Align2::RIGHT_CENTER, "Esc leave  ·  F1 stats  ·  F11 fullscreen", FontId::proportional(13.0), HAZE);
        }
    }

    fn remote_stage(&mut self, ui: &mut egui::Ui, screen: Rect, cap_y: f32) {
        let selected = self.selected_console();
        let (pill, pill_fill, pill_fg, title, hint) = match &selected {
            _ if self.discovery_failed => (
                "Network error",
                FLARE_DIM,
                FLARE,
                "Network unavailable".to_owned(),
                "nagito could not open a network socket for Remote Play. Check your firewall.".to_owned(),
            ),
            None => (
                "Scanning LAN",
                LAMP_DIM,
                LAMP,
                "Looking for your PS5".to_owned(),
                "Turn on the console on the same network with Remote Play enabled (Settings → System → Remote Play).".to_owned(),
            ),
            Some(c) => match (&c.linked, &c.power) {
                (None, _) => (
                    "Not linked",
                    LAMP_DIM,
                    LAMP,
                    c.name.clone(),
                    "Link it once with the 8-digit code from your PS5, then jump in any time.".to_owned(),
                ),
                (_, Some(remote::Power::Resting)) => (
                    "Rest mode",
                    LAMP_DIM,
                    LAMP,
                    c.name.clone(),
                    "Your console is resting. Wake it up from the button on the right.".to_owned(),
                ),
                (_, Some(remote::Power::Ready)) if !c.app.is_empty() => (
                    "Ready to play",
                    SIGNAL_DIM,
                    SIGNAL,
                    c.name.clone(),
                    format!("Currently playing {}. Press Enter to jump straight in.", c.app),
                ),
                (_, Some(remote::Power::Ready)) => (
                    "Ready to play",
                    SIGNAL_DIM,
                    SIGNAL,
                    c.name.clone(),
                    "Connected on your local network. Press Enter to start streaming.".to_owned(),
                ),
                (Some(l), None) if l.shared => (
                    "Shared over internet",
                    SIGNAL_DIM,
                    SIGNAL,
                    c.name.clone(),
                    "Shared by a friend. Press Enter to connect over the internet.".to_owned(),
                ),
                _ => (
                    "Offline",
                    FLARE_DIM,
                    FLARE,
                    c.name.clone(),
                    "Not found on your network right now. Turn it on or check your connection.".to_owned(),
                ),
            },
        };

        let box_w = (screen.width() - 64.0).min(540.0);
        let hero = Rect::from_center_size(screen.center(), vec2(box_w, 240.0));
        let mut open_stream_settings = false;
        let q = self.s.quality();
        let codec = if q.hevc { "HEVC" } else { "H.264" };
        let mode_tag = if self.s.mode == Mode::Smooth { "Frame gen" } else { "Responsive" };
        let scaler_tag = self.scaler_name();
        let res_tag = format!("{}p", q.height);
        let fps_tag = format!("{} fps", q.fps);
        let rate_tag = format!("{} Mbps", self.s.bitrate_mbps);

        ui.scope_builder(egui::UiBuilder::new().max_rect(hero), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                widgets::badge(ui, pill, pill_fill, pill_fg);
                ui.label(egui::RichText::new(&title).font(display(44.0)).color(PAPER));
                ui.label(egui::RichText::new(&hint).size(15.0).color(HAZE));
                if selected.is_some() {
                    ui.add_space(6.0);
                    widgets::badge_row(
                        ui,
                        &[
                            (&res_tag, PANEL, PAPER),
                            (&fps_tag, PANEL, PAPER),
                            (codec, PANEL, PAPER),
                            (&rate_tag, PANEL, PAPER),
                            (mode_tag, PANEL, LAMP),
                            (scaler_tag, PANEL, HAZE),
                        ],
                    );
                    ui.add_space(2.0);
                    if ui.link(egui::RichText::new("Adjust stream quality →").size(13.5).color(LAMP)).clicked() {
                        open_stream_settings = true;
                    }
                }
            });
        });
        if open_stream_settings {
            self.settings_open = true;
            self.settings_tab = SettingsTab::Stream;
        }

        let p = ui.painter();
        if let Some(c) = selected {
            p.text(pos2(screen.left() + 4.0, cap_y), Align2::LEFT_CENTER, &c.addr, FontId::proportional(14.5), PAPER);
        }
        p.text(pos2(screen.right() - 4.0, cap_y), Align2::RIGHT_CENTER, "Esc leave  ·  F1 stats  ·  F11 fullscreen", FontId::proportional(13.0), HAZE);
    }

    /// Linking walks through the PS5's Link Device screen, so the steps are numbered.
    fn link_stage(&mut self, ui: &mut egui::Ui, area: Rect) {
        let screen = Self::screen_rect(area);
        let p = ui.painter();
        p.rect_filled(screen, 16.0, DEEP);
        p.rect_stroke(screen, 16.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let col = Rect::from_center_size(screen.center(), vec2((screen.width() - 48.0).min(480.0), (screen.height() - 40.0).min(440.0)));
        let account_ok = remote::parse_account_id(&self.s.account_id).is_some();
        let mut close = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(col), |ui| {
            let Some(form) = self.link.as_mut() else { return };
            ui.spacing_mut().item_spacing.y = 10.0;
            widgets::badge(ui, "Pair console", LAMP_DIM, LAMP);
            ui.label(egui::RichText::new(format!("Link {}", form.console.name)).font(display(36.0)).color(PAPER));
            widgets::card(ui, |ui| {
                for (n, step) in [
                    "On the PS5, open Settings → System → Remote Play → Link Device.",
                    "Enter the 8-digit code shown on your TV below.",
                    "Make sure your PSN account ID is set in the sidebar or Settings.",
                ]
                .iter()
                .enumerate()
                {
                    ui.horizontal_wrapped(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 10.0, LAMP_DIM);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{}", n + 1), FontId::proportional(13.0), LAMP);
                        ui.label(egui::RichText::new(*step).size(14.0).color(PAPER));
                    });
                }
            });
            let busy = form.running.is_some();
            ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut form.pin).hint_text("8-digit code").char_limit(8).font(display(26.0)).desired_width(ui.available_width()),
            );
            form.pin.retain(|c| c.is_ascii_digit());

            if let Some(link) = &form.running {
                match link.result() {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Linking with the console…");
                        });
                        ui.ctx().request_repaint_after(Duration::from_millis(100));
                    }
                    Some(Ok((regist_key, rp_key, nickname))) => {
                        let linked = remote::Linked {
                            name: if nickname.is_empty() { form.console.name.clone() } else { nickname },
                            host_id: form.console.id.clone(),
                            addr: form.console.addr.clone(),
                            ps5: form.console.ps5,
                            regist_key,
                            rp_key,
                            account_id: None,
                            shared: false,
                        };
                        self.s.consoles.retain(|l| l.host_id != linked.host_id);
                        self.s.console = Some(linked.host_id.clone());
                        self.s.consoles.push(linked);
                        close = true;
                    }
                    Some(Err(e)) => {
                        form.error = Some(e);
                        form.running = None;
                    }
                }
            } else {
                if let Some(e) = &form.error {
                    ui.label(egui::RichText::new(e).size(13.5).color(FLARE));
                }
                let ready = form.pin.len() == 8 && account_ok;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 96.0).max(160.0);
                    ui.allocate_ui(vec2(w, 52.0), |ui| {
                        if widgets::start_button(ui, ready, "Link console").clicked() {
                            let account = remote::parse_account_id(&self.s.account_id).unwrap_or_default();
                            match remote::Link::start(&form.console.addr, form.console.ps5, account, form.pin.parse().unwrap_or(0)) {
                                Some(l) => {
                                    form.running = Some(l);
                                    form.error = None;
                                }
                                None => form.error = Some("Could not reach the console.".into()),
                            }
                        }
                    });
                    if ui.add(egui::Button::new("Cancel").min_size(vec2(84.0, 52.0))).clicked() {
                        close = true;
                    }
                });
                if !account_ok {
                    ui.label(egui::RichText::new("Your PSN account ID is missing or not valid.").size(13.5).color(FLARE));
                }
            }
        });
        if close {
            if self.link.as_ref().is_some_and(|f| f.running.is_some() && self.s.console.as_ref() == Some(&f.console.id)) {
                self.notify("Console linked. You can play now.", true);
            }
            self.link = None;
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, side: Rect, ctx: &egui::Context) {
        let p = ui.painter();
        p.rect_filled(side, 18.0, CARD.gamma_multiply(0.92));
        p.rect_stroke(side, 18.0, Stroke::new(1.0, LINE), StrokeKind::Inside);

        let pad = 18.0;
        let content = side.shrink(pad);
        let start_rect = Rect::from_min_max(pos2(content.left(), content.bottom() - 52.0), content.max);
        let sep_y = start_rect.top() - 12.0;
        p.line_segment([pos2(side.left() + 14.0, sep_y), pos2(side.right() - 14.0, sep_y)], Stroke::new(1.0, LINE.gamma_multiply(0.8)));
        let top = Rect::from_min_max(content.min, pos2(content.right(), sep_y - 10.0));

        ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| {
            egui::ScrollArea::vertical().id_salt("sidebar").auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;

                label_caps(ui, "SOURCE");
                let prev_source = self.s.source;
                widgets::segmented(ui, &mut self.s.source, &[(Source::Capture, "Capture card"), (Source::RemotePlay, "PlayStation 5")]);
                if self.s.source != prev_source && self.s.source == Source::Capture {
                    self.link = None;
                }

                ui.add_space(2.0);
                match self.s.source {
                    Source::Capture => self.capture_settings(ui),
                    Source::RemotePlay => self.remote_settings(ui),
                }

                widgets::divider(ui);

                label_caps(ui, "PICTURE");
                widgets::segmented(ui, &mut self.s.mode, &[(Mode::Responsive, "Responsive"), (Mode::Smooth, "Frame gen")]);
                ui.label(egui::RichText::new(self.mode_note()).size(13.0).color(HAZE));

                ui.add_space(4.0);
                label_caps(ui, "SCALING");
                #[cfg(target_os = "windows")]
                widgets::segmented(ui, &mut self.s.scaler, &[(Scaler::RtxVideo, "RTX VSR"), (Scaler::Fsr, "FSR 1"), (Scaler::Bicubic, "Bicubic"), (Scaler::Bilinear, "Basic")]);
                #[cfg(not(target_os = "windows"))]
                widgets::segmented(ui, &mut self.s.scaler, &[(Scaler::Fsr, "FSR 1"), (Scaler::Bicubic, "Bicubic"), (Scaler::Bilinear, "Basic")]);
                #[cfg(target_os = "windows")]
                if self.s.scaler == Scaler::RtxVideo {
                    let why = self.stats().and_then(|s| s.vsr).and_then(|r| r.err());
                    let text = why.map_or("NVIDIA AI upscaler for RTX cards. Falls back to FSR 1 when unavailable.".to_owned(), |e| format!("Using FSR 1 instead: {e}."));
                    ui.label(egui::RichText::new(text).size(13.0).color(HAZE));
                }
                slider_inline(ui, "Sharpen", &mut self.s.sharpness, 0.0..=1.0, |v| format!("{:.0}%", v * 100.0));
            });
        });

        let (action, label) = self.action();
        let enabled = !matches!(action, Action::Nothing) && self.link.is_none();
        ui.scope_builder(egui::UiBuilder::new().max_rect(start_rect), |ui| {
            if widgets::start_button(ui, enabled, label).clicked() {
                self.run_action(ctx);
            }
        });
    }

    fn capture_settings(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let before = self.video.clone();
        egui::ComboBox::from_id_salt("video")
            .width(w)
            .selected_text(self.video.as_ref().map_or("No video device", |v| v.name.as_str()).to_owned())
            .show_ui(ui, |ui| {
                for v in &self.videos {
                    ui.selectable_value(&mut self.video, Some(v.clone()), &v.name);
                }
            });
        if self.video != before {
            self.s.video = self.video.as_ref().map(|v| v.name.clone());
        }
        let modes = match self.live.as_ref().map(|l| &l.session) {
            Some(Session::Capture(c)) => c.modes.lock().unwrap().clone(),
            _ => vec![],
        };
        if !modes.is_empty() {
            let name = |m: Option<capture::CamMode>| m.map_or("Best picture the card offers".to_owned(), |(w, h, f)| format!("{w}×{h} at {f} fps"));
            egui::ComboBox::from_id_salt("capmode").width(w).selected_text(name(self.s.capture_mode)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.s.capture_mode, None, name(None));
                for m in modes {
                    ui.selectable_value(&mut self.s.capture_mode, Some(m), name(Some(m)));
                }
            });
        }
        egui::ComboBox::from_id_salt("audio")
            .width(w)
            .selected_text(self.s.audio.clone().map_or("Sound off".to_owned(), |a| format!("Sound: {a}")))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.s.audio, None, "Sound off");
                for a in &self.audios {
                    ui.selectable_value(&mut self.s.audio, Some(a.clone()), a);
                }
            });
        if ui.link(egui::RichText::new("Scan for devices").size(13.5).color(LAMP)).clicked() {
            self.rescan();
        }
    }

    fn remote_settings(&mut self, ui: &mut egui::Ui) {
        label_caps(ui, "CONSOLES");
        let consoles = self.consoles();
        if consoles.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new("Searching your network…").size(13.5).color(HAZE));
            });
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        let selected = self.selected_console().map(|c| c.id);
        for c in consoles {
            let (state, dot) = match (&c.linked, &c.power) {
                (None, _) => ("Not linked yet", Some(LAMP)),
                (_, Some(remote::Power::Ready)) => ("Ready to play", Some(SIGNAL)),
                (_, Some(remote::Power::Resting)) => ("Resting", Some(LAMP)),
                (Some(l), None) if l.shared => ("Shared by a friend", Some(SIGNAL)),
                _ => ("Not on your network", Some(HAZE)),
            };
            if widgets::source_row(ui, selected.as_ref() == Some(&c.id), &c.name, state, c.power.is_some(), dot).clicked() {
                self.s.console = Some(c.id.clone());
                self.link = None;
            }
        }

        ui.add_space(2.0);
        self.invite_input(ui);

        let valid = remote::parse_account_id(&self.s.account_id).is_some();
        if valid && !self.editing_psn && self.psn_job.is_none() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 3.5, SIGNAL);
                ui.label(egui::RichText::new("PSN account linked").size(13.5).color(HAZE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(egui::RichText::new("Edit").size(13.0).color(LAMP)).clicked() {
                        self.editing_psn = true;
                    }
                });
            });
        } else {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                label_caps(ui, "PSN ACCOUNT ID");
                if valid {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.link(egui::RichText::new("Hide").size(13.0).color(HAZE)).clicked() {
                            self.editing_psn = false;
                        }
                    });
                }
            });
            self.psn_account_controls(ui, true);
        }
    }

    fn invite_input(&mut self, ui: &mut egui::Ui) {
        ui.add(egui::TextEdit::singleline(&mut self.invite_entry).hint_text("Paste a friend's invite link…").desired_width(ui.available_width()));
        if !self.invite_entry.trim().is_empty() {
            match remote::parse_invite(&self.invite_entry) {
                Some(l) => {
                    let name = l.name.clone();
                    self.s.consoles.retain(|c| c.host_id != l.host_id);
                    self.s.console = Some(l.host_id.clone());
                    self.s.consoles.push(l);
                    self.invite_entry.clear();
                    self.notify(format!("Added {name}. Over the internet, 10 to 20 Mbps works best."), true);
                }
                None => {
                    ui.label(egui::RichText::new("That is not a nagito invite link.").size(13.0).color(FLARE));
                }
            }
        }
    }

    fn psn_account_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        let valid = remote::parse_account_id(&self.s.account_id).is_some();
        ui.add(egui::TextEdit::singleline(&mut self.s.account_id).hint_text("e.g. AbCdEfGh123=").desired_width(ui.available_width()));
        if let Some(job) = &self.psn_job {
            let done = job.lock().unwrap().take();
            match done {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new("Getting your account ID from PSN…").size(13.5).color(HAZE));
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(150));
                }
                Some(Ok(id)) => {
                    self.s.account_id = id;
                    self.psn_job = None;
                    self.psn_redirect.clear();
                    self.editing_psn = false;
                    self.notify("PSN account ID saved.", true);
                }
                Some(Err(e)) => {
                    self.psn_job = None;
                    self.psn_redirect.clear();
                    self.notify(e, false);
                }
            }
        } else if !valid || !compact {
            ui.label(egui::RichText::new("Sign in to PSN in your browser, then paste the address the page ends on.").size(13.0).color(HAZE));
            ui.horizontal(|ui| {
                if ui.button("Sign in to PSN").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(psn::login_url()));
                }
                ui.add(egui::TextEdit::singleline(&mut self.psn_redirect).hint_text("Paste redirect URL").desired_width(ui.available_width()));
            });
            if let Some(code) = psn::code_from_redirect(&self.psn_redirect) {
                let job = Arc::new(std::sync::Mutex::new(None));
                let (j, c) = (job.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    *j.lock().unwrap() = Some(psn::fetch_account_id(&code));
                    c.request_repaint();
                });
                self.psn_job = Some(job);
            }
        }
    }

    /// Full-width modern Settings layout: left category rail + grouped cards on the right.
    fn settings_view(&mut self, ui: &mut egui::Ui, body: Rect) {
        let gap = 18.0;
        let nav_w = (body.width() * 0.22).clamp(192.0, 232.0);
        let nav_rect = Rect::from_min_max(body.min, pos2(body.left() + nav_w, body.bottom()));
        let content_rect = Rect::from_min_max(pos2(nav_rect.right() + gap, body.top()), body.max);

        // Left navigation rail
        let p = ui.painter();
        p.rect_filled(nav_rect, 16.0, CARD.gamma_multiply(0.92));
        p.rect_stroke(nav_rect, 16.0, Stroke::new(1.0, LINE), StrokeKind::Inside);

        let stream_badge = format!("{}p", if self.s.res == Res::P1080 { 1080 } else { 720 });
        let vol_badge = format!("{:.0}%", self.s.volume * 100.0);
        let kbm_badge = if self.s.kbm { "On" } else { "Off" };
        let cons_badge = self.s.consoles.len().to_string();

        ui.scope_builder(egui::UiBuilder::new().max_rect(nav_rect.shrink(12.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                label_caps(ui, "SETTINGS");
            });
            ui.add_space(4.0);
            for tab in SettingsTab::ALL {
                let b = match tab {
                    SettingsTab::Stream => Some(stream_badge.as_str()),
                    SettingsTab::Display => Some(vol_badge.as_str()),
                    SettingsTab::Controller => None,
                    SettingsTab::Kbm => Some(kbm_badge),
                    SettingsTab::Consoles => Some(cons_badge.as_str()),
                };
                if widgets::nav_item(ui, self.settings_tab == tab, tab.label(), b).clicked() {
                    self.settings_tab = tab;
                    self.rebinding = None;
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("↑↓ Switch  ·  Esc Done").size(12.5).color(HAZE));
                });
            });
        });

        // Right content surface
        let p = ui.painter();
        p.rect_filled(content_rect, 16.0, PANEL.gamma_multiply(0.55));
        p.rect_stroke(content_rect, 16.0, Stroke::new(1.0, LINE), StrokeKind::Inside);

        let inner = content_rect.shrink2(vec2(26.0, 20.0));
        let col_w = inner.width().min(780.0);
        let pad_x = ((inner.width() - col_w) * 0.5).max(0.0);
        let col_rect = Rect::from_min_max(pos2(inner.left() + pad_x, inner.top()), pos2(inner.right() - pad_x, inner.bottom()));
        let mut forget = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(col_rect), |ui| {
            egui::ScrollArea::vertical().id_salt(("settings_scroll", self.settings_tab)).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(col_w);
                ui.spacing_mut().item_spacing.y = 12.0;

                ui.label(egui::RichText::new(self.settings_tab.label()).font(display(32.0)).color(PAPER));
                ui.label(egui::RichText::new(self.settings_tab.subtitle()).size(14.0).color(HAZE));
                ui.add_space(2.0);

                match self.settings_tab {
                    SettingsTab::Stream => self.tab_stream(ui),
                    SettingsTab::Display => self.tab_display(ui),
                    SettingsTab::Controller => self.tab_controller(ui),
                    SettingsTab::Kbm => self.tab_kbm(ui),
                    SettingsTab::Consoles => self.tab_consoles(ui, &mut forget),
                }
                ui.add_space(8.0);
            });
        });
        if let Some(id) = forget {
            self.s.consoles.retain(|c| c.host_id != id);
        }
    }

    fn tab_stream(&mut self, ui: &mut egui::Ui) {
        widgets::card(ui, |ui| {
            card_title(ui, "Video stream");
            field_label(ui, "Resolution");
            widgets::segmented(ui, &mut self.s.res, &[(Res::P1080, "1080p"), (Res::P720, "720p")]);

            widgets::divider(ui);
            field_label(ui, "Frame rate");
            widgets::segmented(ui, &mut self.s.fps, &[(60, "60 fps"), (30, "30 fps")]);
            note(ui, "For 30 fps PS5 games (like GTA VI), streaming at 30 spends the full bitrate on half as many frames for a sharper picture. Pair with Frame gen.");

            widgets::divider(ui);
            field_label(ui, "Video codec");
            widgets::segmented(ui, &mut self.s.hevc, &[(true, "HEVC"), (false, "H.264")]);
            note(ui, "HEVC looks sharper at the same bitrate. Switch to H.264 only if the stream fails to start.");
        });

        widgets::card(ui, |ui| {
            card_title(ui, "Network bitrate");
            ui.horizontal(|ui| {
                ui.label("Target bitrate");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{} Mbps", self.s.bitrate_mbps)).color(LAMP));
                });
            });
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add(egui::Slider::new(&mut self.s.bitrate_mbps, 10..=100).show_value(false));
            note(ui, "Higher is sharper. 50–100 Mbps works great on wired Ethernet; drop to 10–25 Mbps on Wi-Fi or over the internet if it stutters.");
        });
    }

    fn tab_display(&mut self, ui: &mut egui::Ui) {
        widgets::card(ui, |ui| {
            card_title(ui, "Frame delivery");
            widgets::segmented(ui, &mut self.s.present, &[(Present::LowDelay, "Low delay"), (Present::Tearing, "No sync"), (Present::Vsync, "VSync")]);
            note(
                ui,
                match self.s.present {
                    Present::LowDelay => "Shows the newest frame at each refresh without tearing.",
                    Present::Tearing => "Shows frames the instant they are ready. Best with G-Sync or FreeSync so 60 fps is perfectly even; may tear on fixed-refresh displays.",
                    Present::Vsync => "Waits for vertical sync. Adds about one display refresh of latency.",
                },
            );
        });

        widgets::card(ui, |ui| {
            card_title(ui, "Window & HUD");
            widgets::toggle_row(ui, &mut self.s.start_fullscreen, "Play in fullscreen", Some("Automatically enter fullscreen when you start playing (F11 toggles anytime)."));
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.show_stats, "Show performance stats", Some("Displays resolution, frame age, FPS, decode and network delay (F1 toggles)."));
        });

        widgets::card(ui, |ui| {
            card_title(ui, "Audio");
            slider_inline(ui, "Master volume", &mut self.s.volume, 0.0..=1.0, |v| format!("{:.0}%", v * 100.0));
        });
    }

    fn tab_controller(&mut self, ui: &mut egui::Ui) {
        widgets::card(ui, |ui| {
            card_title(ui, "DualSense & gamepad");
            widgets::toggle_row(ui, &mut self.s.rumble, "Rumble", Some("Standard vibration motors over USB or Bluetooth."));
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.triggers, "Adaptive triggers", Some("Dynamic trigger resistance on DualSense controllers."));
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.haptics, "DualSense haptics", Some("High-definition audio haptics (requires USB cable)."));
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.motion, "Motion controls", Some("Forward gyroscope and accelerometer to the console."));
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.touchpad, "Touchpad", Some("Multi-touch input from the DualSense touchpad."));
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.mic, "Controller microphone", Some("Press the DualSense mic button while playing to talk or mute."));
            ui.add_space(2.0);
            note(ui, "Controller settings apply the next time you start playing.");
        });

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                card_title(ui, "Button layout");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Reset layout").clicked() {
                        self.s.button_map = std::array::from_fn(|i| i as u8);
                    }
                });
            });
            egui::CollapsingHeader::new("Customize PS5 button mapping").id_salt("remap").show(ui, |ui| {
                ui.add_space(4.0);
                let cell_w = ((ui.available_width() - 24.0) * 0.5).max(200.0);
                egui::Grid::new("remap_grid").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                    for row in 0..8 {
                        for col in 0..2 {
                            let i = row + col * 8;
                            ui.horizontal(|ui| {
                                ui.set_min_width(cell_w);
                                ui.label(remote::BUTTONS[i]);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let cur = &mut self.s.button_map[i];
                                    egui::ComboBox::from_id_salt(("map", i)).width(136.0).selected_text(remote::BUTTONS[*cur as usize & 15]).show_ui(ui, |ui| {
                                        for (j, ps) in remote::BUTTONS.iter().enumerate() {
                                            ui.selectable_value(cur, j as u8, *ps);
                                        }
                                    });
                                });
                            });
                        }
                        ui.end_row();
                    }
                });
            });
        });
    }

    fn tab_kbm(&mut self, ui: &mut egui::Ui) {
        widgets::card(ui, |ui| {
            card_title(ui, "Keyboard and mouse");
            widgets::toggle_row(
                ui,
                &mut self.s.kbm,
                "Play with keyboard and mouse",
                Some("For Remote Play. Esc leaves the game and releases the cursor."),
            );
            note(ui, "Mouse aims with the right stick using raw input (OS pointer speed and acceleration are ignored). WASD moves, and every key, mouse button and scroll direction can be rebound.");
            widgets::divider(ui);
            slider_inline(ui, "Mouse speed", &mut self.s.mouse_sens, 0.2..=10.0, |v| format!("{v:.1}×"));
            slider_inline(ui, "Aim dead zone", &mut self.s.aim_dead_zone, 0.0..=0.4, |v| format!("{:.0}%", v * 100.0));
            note(ui, "Raise dead zone if small mouse moves do nothing in game; lower it if aim feels jumpy.");
            widgets::divider(ui);
            widgets::toggle_row(ui, &mut self.s.invert_y, "Invert mouse up and down", None);
        });

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                card_title(ui, "Key bindings");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Reset bindings").clicked() {
                        self.s.keys = input::defaults();
                        self.rebinding = None;
                    }
                });
            });
            note(ui, "Click a binding, then press any key, mouse button or scroll wheel. Press Esc to clear.");
            ui.add_space(4.0);
            let half = input::DEFAULT.len().div_ceil(2);
            let cell_w = ((ui.available_width() - 24.0) * 0.5).max(200.0);
            egui::Grid::new("kbm_grid").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                for row in 0..half {
                    for col in 0..2 {
                        let i = row + col * half;
                        if i < input::DEFAULT.len() {
                            ui.horizontal(|ui| {
                                ui.set_min_width(cell_w);
                                ui.label(input::action_name(i));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let active = self.rebinding.is_some_and(|r| r.0 == i);
                                    let text = if active {
                                        "Press something…".to_owned()
                                    } else if self.s.keys[i].is_empty() {
                                        "None".to_owned()
                                    } else {
                                        self.s.keys[i].clone()
                                    };
                                    let mut btn = egui::Button::new(egui::RichText::new(text).color(if active { DUSK } else if self.s.keys[i].is_empty() { HAZE } else { PAPER })).min_size(vec2(132.0, 28.0));
                                    if active {
                                        btn = btn.fill(LAMP);
                                    }
                                    if ui.add(btn).clicked() {
                                        self.rebinding = Some((i, false));
                                    }
                                });
                            });
                        } else {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                }
            });
        });

        if let Some((i, armed)) = self.rebinding {
            let (got, idle) = ui.ctx().input(|inp| (input::capture(inp, armed), !inp.pointer.any_down() && inp.modifiers.is_none()));
            if let Some(name) = got.filter(|_| armed || idle) {
                for k in self.s.keys.iter_mut().filter(|k| !name.is_empty() && **k == name) {
                    k.clear();
                }
                self.s.keys[i] = name;
                self.rebinding = None;
            } else if !armed && idle {
                self.rebinding = Some((i, true));
            }
        }
    }

    fn tab_consoles(&mut self, ui: &mut egui::Ui, forget: &mut Option<String>) {
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                card_title(ui, "PSN account");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let valid = remote::parse_account_id(&self.s.account_id).is_some();
                    widgets::badge(ui, if valid { "Linked" } else { "Not set" }, if valid { SIGNAL_DIM } else { FLARE_DIM }, if valid { SIGNAL } else { FLARE });
                });
            });
            self.psn_account_controls(ui, false);
        });

        widgets::card(ui, |ui| {
            card_title(ui, "Linked consoles");
            if self.s.consoles.is_empty() {
                note(ui, "No consoles linked yet. Choose PlayStation 5 on the Play screen to discover and link your PS5.");
            }
            let mut invite = None;
            for (idx, c) in self.s.consoles.iter().enumerate() {
                if idx > 0 {
                    widgets::divider(ui);
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(egui::RichText::new(&c.name).size(15.5).color(PAPER));
                        ui.label(egui::RichText::new(if c.shared { "Shared by a friend" } else { &c.addr }).size(13.0).color(HAZE));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Forget").clicked() {
                            *forget = Some(c.host_id.clone());
                        }
                        if !c.shared && ui.button("Invite a friend").clicked() {
                            invite = Some(c.clone());
                        }
                    });
                });
            }
            if let Some(console) = invite {
                let job = Arc::new(std::sync::Mutex::new(None));
                let (j, ctx, ip) = (job.clone(), ui.ctx().clone(), console.addr.clone());
                std::thread::spawn(move || {
                    let (n, mut ext) = remote::upnp_forward(&ip);
                    if ext.is_empty() {
                        ext = ureq::get("https://api.ipify.org").call().ok().and_then(|mut r| r.body_mut().read_to_string().ok()).unwrap_or_default();
                    }
                    *j.lock().unwrap() = Some((n, ext.trim().to_owned()));
                    ctx.request_repaint();
                });
                self.share = Some(Share { console, job, ports: None, addr: String::new() });
            }
            self.share_panel(ui);
            ui.add_space(2.0);
            note(ui, "Links are saved locally, so you only enter the PS5 pairing code once per console.");
        });

        widgets::card(ui, |ui| {
            card_title(ui, "Add a friend's PS5");
            note(ui, "Paste an invite link from a friend to stream their console over the internet.");
            self.invite_input(ui);
        });
    }

    fn player(&mut self, ui: &mut egui::Ui, avail: Rect) {
        let Some(live) = &self.live else { return };
        let stats = live.slot.stats.lock().unwrap().clone();
        let aspect = if stats.height > 0 { stats.width as f32 / stats.height as f32 } else { 16.0 / 9.0 };
        let mut size = avail.size();
        if size.x / size.y > aspect {
            size.x = size.y * aspect;
        } else {
            size.y = size.x / aspect;
        }
        let rect = Rect::from_center_size(avail.center(), size);
        let ppp = ui.ctx().pixels_per_point();
        let p = ui.painter();
        p.rect_filled(avail, 0.0, Color32::BLACK);
        let size_px = [(size.x * ppp).round() as u32, (size.y * ppp).round() as u32];
        #[cfg(target_os = "windows")]
        if let Session::Remote(stream) = &live.session {
            stream.set_vsr(self.s.scaler == Scaler::RtxVideo, size_px);
        }
        if stats.width > 0 {
            p.add(egui_wgpu::Callback::new_paint_callback(rect, video::VideoPaint { slot: live.slot.clone(), size_px, look: self.look() }));
        } else if stats.error.is_none() {
            p.text(avail.center(), Align2::CENTER_CENTER, "Connecting…", display(36.0), PAPER);
        }
        if let Some(e) = &stats.error {
            p.text(avail.center(), Align2::CENTER_CENTER, e, FontId::proportional(18.0), FLARE);
        }
        if live.key.is_none() && stats.controller.as_deref().is_none_or(str::is_empty) {
            let r = Rect::from_center_size(pos2(avail.center().x, avail.bottom() - 48.0), vec2(520.0, 44.0));
            p.rect_filled(r, 12.0, PANEL_HI);
            p.text(r.center(), Align2::CENTER_CENTER, "No controller found. Connect a DualSense by USB cable or Bluetooth.", FontId::proportional(15.0), PAPER);
        }
        if self.look().frame_gen {
            // Wake up again when the real frame should replace the generated one.
            let half = Duration::from_secs_f32(0.5 / stats.source_fps.clamp(20.0, 240.0));
            let real_at = *live.slot.real_at.lock().unwrap();
            let target = if live.slot.has_pending() { Some(Instant::now() + half) } else { real_at };
            if let Some(t) = target {
                ui.ctx().request_repaint_after(t.saturating_duration_since(Instant::now()));
                #[cfg(target_os = "macos")]
                self.pacer.arm(t, ui.ctx());
            }
        }
        if self.s.show_stats {
            hud(ui, avail.left_top() + vec2(16.0, 16.0), &stats);
        }
        if let Some(wrong) = stats.pin {
            self.pin_prompt(ui, avail, wrong);
        }
    }

    fn share_panel(&mut self, ui: &mut egui::Ui) {
        let Some(share) = self.share.as_mut() else { return };
        let colored = |ui: &mut egui::Ui, t: &str, c: Color32| {
            ui.label(egui::RichText::new(t).size(13.5).color(c));
        };
        widgets::divider(ui);
        ui.label(egui::RichText::new(format!("Invite a friend to {}", share.console.name)).font(display(22.0)).color(PAPER));
        if share.ports.is_none() {
            if let Some((n, ext)) = share.job.lock().unwrap().take() {
                share.ports = Some(n);
                share.addr = ext;
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Opening your router for the PS5…");
                });
                ui.ctx().request_repaint_after(Duration::from_millis(150));
                return;
            }
        }
        let manual = format!("In your router settings, forward TCP 9295 and UDP 9295, 9296, 9297 and 9302 to {}.", share.console.addr);
        match share.ports {
            Some(5) => colored(ui, "Router ports are open for your PS5.", SIGNAL),
            Some(n) if n > 0 => colored(ui, &format!("Your router opened only {n} of 5 ports. {manual}"), FLARE),
            _ => colored(ui, &format!("Your router did not let nagito open ports. {manual}"), FLARE),
        }
        ui.horizontal(|ui| {
            ui.label("Your address");
            ui.add(egui::TextEdit::singleline(&mut share.addr).hint_text("Public IP or hostname").desired_width(ui.available_width()));
        });
        let ready = !share.addr.trim().is_empty() && remote::parse_account_id(&self.s.account_id).is_some();
        let mut close = false;
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new("Copy invite link")).clicked() {
                ui.ctx().copy_text(remote::invite(&share.console, &share.addr, &self.s.account_id));
                self.notice = Some(("Invite copied. Send it to your friend; they paste it into nagito.".into(), true, Instant::now()));
            }
            if ui.button("Close").clicked() {
                close = true;
            }
        });
        if !ready {
            colored(ui, "Needs your public address and your PSN account ID.", FLARE);
        }
        colored(
            ui,
            "The link holds your PS5's Remote Play keys and your PSN account ID, so only send it to someone you trust. They can play whenever the PS5 is on, even when nagito is closed. To cut them off, remove this PC under Settings, System, Remote Play, Linked devices on the PS5, then link again.",
            HAZE,
        );
        if close {
            self.share = None;
        }
    }

    /// The PS5 asks for its login passcode when the user profile has one.
    fn pin_prompt(&mut self, ui: &mut egui::Ui, avail: Rect, wrong: bool) {
        let r = Rect::from_center_size(avail.center(), vec2(420.0, 220.0));
        ui.painter().rect_filled(r, 16.0, PANEL);
        ui.painter().rect_stroke(r, 16.0, Stroke::new(1.0, LINE_HI), StrokeKind::Inside);
        let mut send = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(24.0)), |ui| {
            ui.label(egui::RichText::new("PS5 passcode").font(display(30.0)).color(PAPER));
            let hint = if wrong { "That passcode was wrong. Try again." } else { "Your PS5 profile is locked. Type its 4-digit passcode." };
            ui.label(egui::RichText::new(hint).color(if wrong { FLARE } else { HAZE }));
            let edit = ui.add(egui::TextEdit::singleline(&mut self.pin_entry).password(true).char_limit(4).font(display(28.0)).desired_width(ui.available_width()));
            edit.request_focus();
            self.pin_entry.retain(|c| c.is_ascii_digit());
            send = self.pin_entry.len() == 4 && (ui.button("Unlock").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)));
        });
        if send {
            if let Some(Session::Remote(stream)) = self.live.as_ref().map(|l| &l.session) {
                stream.set_pin(&self.pin_entry);
            }
            self.pin_entry.clear();
        }
    }

    /// Keyboard and mouse as a controller, polled at 250 Hz while playing so aim stays responsive.
    fn kbm_input(&mut self, ctx: &egui::Context) -> remote::Input {
        let aim = input::Aim { sensitivity: self.s.mouse_sens, dead_zone: self.s.aim_dead_zone, invert_y: self.s.invert_y };
        let (keys, kbm) = (&self.s.keys, &mut self.kbm);
        let inp = ctx.input(|i| kbm.read(i, keys, &aim));
        ctx.request_repaint_after(Duration::from_millis(4));
        inp
    }
}

fn label_caps(ui: &mut egui::Ui, title: &str) {
    ui.label(egui::RichText::new(title).size(11.5).strong().color(HAZE));
}

fn card_title(ui: &mut egui::Ui, title: &str) {
    ui.label(egui::RichText::new(title).font(display(20.0)).color(LAMP));
}

fn field_label(ui: &mut egui::Ui, title: &str) {
    ui.label(egui::RichText::new(title).size(14.5).color(PAPER));
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(13.0).color(HAZE));
}

fn slider_inline(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, fmt: impl FnOnce(f32) -> String) {
    let readout = fmt(*v);
    ui.horizontal(|ui| {
        ui.label(label);
        ui.spacing_mut().slider_width = (ui.available_width() - 56.0).max(80.0);
        ui.add(egui::Slider::new(v, range).show_value(false));
        ui.label(egui::RichText::new(readout).size(13.5).color(HAZE));
    });
}

fn hud(ui: &egui::Ui, at: egui::Pos2, s: &video::Stats) {
    let age_color = if s.frame_age_ms <= 20.0 { SIGNAL } else { FLARE };
    let mut rows: Vec<(&str, String, Color32)> = vec![
        ("Source", format!("{}×{} at {:.0} fps", s.width, s.height, s.source_fps), PAPER),
        ("Frame age", format!("{:.1} ms", s.frame_age_ms), age_color),
        ("Shown", format!("{:.0} fps", s.shown_fps), PAPER),
        ("Upscaler", match &s.vsr { Some(Ok(())) => "RTX Video".into(), Some(Err(_)) => "FSR 1 (no RTX Video)".into(), None => "nagito".into() }, PAPER),
        ("Dropped", s.dropped.to_string(), PAPER),
    ];
    if s.decode_ms > 0.0 {
        rows.insert(1, ("Decode", format!("{:.1} ms", s.decode_ms), PAPER));
    }
    if s.rtt_ms > 0.0 {
        rows.push(("Network delay", format!("{:.1} ms", s.rtt_ms), if s.rtt_ms <= 10.0 { SIGNAL } else { PAPER }));
        rows.push(("Packet loss", format!("{:.2}%", s.loss * 100.0), if s.loss < 0.005 { PAPER } else { FLARE }));
        rows.push(("Bitrate", format!("{:.1} Mbps", s.bitrate_mbps), PAPER));
    }
    if let Some(muted) = s.mic {
        rows.push(("Microphone", if muted { "Muted".into() } else { "On".into() }, if muted { HAZE } else { SIGNAL }));
    }
    if let Some(c) = &s.controller {
        rows.push(("Controller", if c.is_empty() { "None".into() } else { c.clone() }, if c.is_empty() { FLARE } else { PAPER }));
    }
    let p = ui.painter();
    let bg = Rect::from_min_size(at, vec2(280.0, 24.0 * rows.len() as f32 + 16.0));
    p.rect_filled(bg, 12.0, Color32::from_rgba_unmultiplied(23, 22, 42, 215));
    for (i, (k, v, c)) in rows.iter().enumerate() {
        let y = at.y + 8.0 + 24.0 * i as f32;
        p.text(pos2(at.x + 14.0, y), Align2::LEFT_TOP, *k, FontId::proportional(14.0), HAZE);
        p.text(pos2(bg.right() - 14.0, y), Align2::RIGHT_TOP, v, FontId::proportional(15.0), *c);
    }
    if let Some(a) = &s.audio {
        p.text(pos2(at.x, bg.bottom() + 8.0), Align2::LEFT_TOP, a, FontId::proportional(14.0), FLARE);
    }
}

impl eframe::App for App {
    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(5) // a fresh console link must survive a crash or a killed process
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if std::env::var_os("NAGITO_SCREENSHOT").is_some() {
            return;
        }
        eframe::set_value(storage, "nagito", &self.s);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        // Smooth 60 no longer forces VSync: on a high-refresh screen that made 60 fps judder (2-3 refresh cadence).
        // Metal only advertises Fifo and Immediate (no Mailbox), so AutoNoVsync maps LowDelay to Immediate safely there.
        #[cfg(target_os = "windows")]
        let present_mode = match self.s.present {
            Present::LowDelay => wgpu::PresentMode::Mailbox,
            Present::Tearing => wgpu::PresentMode::Immediate, // lets G-Sync/FreeSync refresh exactly on each frame
            Present::Vsync => wgpu::PresentMode::Fifo,
        };
        #[cfg(not(target_os = "windows"))]
        let present_mode = match self.s.present {
            Present::LowDelay | Present::Tearing => wgpu::PresentMode::AutoNoVsync,
            Present::Vsync => wgpu::PresentMode::Fifo,
        };
        frame.set_wgpu_surface_config(egui_wgpu::SurfaceConfig { present_mode, desired_maximum_frame_latency: Some(1) });
        capture::set_volume(self.s.volume);
        // Dev screenshots never open a camera; Remote Play discovery is just a network broadcast.
        if std::env::var_os("NAGITO_SCREENSHOT").is_none() || self.s.source == Source::RemotePlay {
            self.sync_live(ctx);
        }
        if self.playing && self.live.is_none() {
            self.play(ctx, false);
        }
        // A Remote Play session that ended returns to the launcher with the reason.
        if self.playing && self.s.source == Source::RemotePlay {
            if let Some(e) = self.stats().and_then(|s| s.error) {
                self.play(ctx, false);
                self.live = None;
                self.notify(e, false);
            }
        }

        let (esc, f1, f11) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::F1), i.key_pressed(egui::Key::F11)));
        if f11 {
            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
        }
        if self.playing {
            if esc {
                self.play(ctx, false);
            }
            if f1 {
                self.s.show_stats = !self.s.show_stats;
            }
        }
        let pin_open = self.stats().is_some_and(|s| s.pin.is_some());
        // Alt-Tab or a click elsewhere releases every key instead of leaving them stuck down.
        let focused = ctx.input(|i| i.focused);
        let kbm = self.playing && self.s.kbm && !pin_open && focused && self.s.source == Source::RemotePlay;
        let input = if kbm { self.kbm_input(ctx) } else { remote::Input::default() };
        if let Some(Session::Remote(stream)) = self.live.as_ref().map(|l| &l.session) {
            stream.poll_stats();
            stream.set_input(input);
        }
        let grab = kbm;
        if grab != self.grabbed {
            self.grabbed = grab;
            #[cfg(target_os = "macos")]
            let grab_mode = egui::CursorGrab::Locked;
            #[cfg(not(target_os = "macos"))]
            let grab_mode = egui::CursorGrab::Confined;
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(if grab { grab_mode } else { egui::CursorGrab::None }));
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!grab));
        }

        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let full = ui.max_rect();
            if self.playing {
                self.player(ui, full);
            } else {
                widgets::backdrop(ui.painter(), full);
                self.launcher(ui, full);
            }
        });
        if let Ok(path) = std::env::var("NAGITO_SCREENSHOT") {
            dev_screenshot(ctx, &path);
        }
    }
}

/// Dev aid: render for a few seconds, save the window as a BMP, then exit. Never steals focus.
fn dev_screenshot(ctx: &egui::Context, path: &str) {
    ctx.request_repaint();
    static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ctx.input(|i| i.time) < 4.0 || TAKEN.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (c, path) = (ctx.clone(), path.to_owned());
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
        let [w, h] = img.size;
        let mut bmp = Vec::with_capacity(54 + w * h * 4);
        bmp.extend_from_slice(b"BM");
        for v in [(54 + w * h * 4) as u32, 0, 54, 40, w as u32, (h as i32).wrapping_neg() as u32] {
            bmp.extend_from_slice(&v.to_le_bytes());
        }
        bmp.extend_from_slice(&[1, 0, 32, 0]);
        bmp.extend_from_slice(&[0; 24]);
        for p in &img.pixels {
            bmp.extend_from_slice(&[p.b(), p.g(), p.r(), 255]);
        }
        let _ = std::fs::write(path, bmp);
        c.send_viewport_cmd(egui::ViewportCommand::Close);
        c.request_repaint();
    })));
}

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}

fn crash_log_dir() -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    return std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("nagito");
    #[cfg(target_os = "macos")]
    return std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Logs/nagito");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    return std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/nagito");
}

fn screenshot_size() -> [f32; 2] {
    std::env::var("NAGITO_SCREENSHOT_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])))
        .unwrap_or([1280.0, 800.0])
}

fn main() -> eframe::Result {
    // 1 ms timer resolution on Windows so generated and real frames are presented on time, not on 15.6 ms ticks.
    #[cfg(target_os = "windows")]
    unsafe {
        timeBeginPeriod(1);
    }
    capture::init();
    // There is no console window, so panics go to a platform log file.
    std::panic::set_hook(Box::new(|info| {
        let dir = crash_log_dir();
        let _ = std::fs::create_dir_all(&dir);
        let msg = format!("{info}\n{}\n", std::backtrace::Backtrace::force_capture());
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")).and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));
    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        #[cfg(target_os = "windows")]
        {
            // DX12 so AMD Fluid Motion Frames and NVIDIA Smooth Motion can hook our swapchain.
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
        }
        #[cfg(target_os = "macos")]
        {
            setup.instance_descriptor.backends = wgpu::Backends::METAL;
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            setup.instance_descriptor.backends = wgpu::Backends::PRIMARY;
        }
        setup.power_preference = wgpu::PowerPreference::HighPerformance;
    }
    let screenshot = std::env::var_os("NAGITO_SCREENSHOT").is_some();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        viewport: egui::ViewportBuilder::default()
            .with_title("nagito")
            .with_inner_size(screenshot_size())
            .with_min_inner_size([1000.0, 640.0])
            .with_active(!screenshot),
        persist_window: !screenshot,
        ..Default::default()
    };
    eframe::run_native("nagito", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

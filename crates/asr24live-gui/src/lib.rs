//! asr24live GUI — the whole app: Home + Settings screens, the system
//! tray, the push-to-talk service and the overlay HUD pill, all in one
//! process (Phase 10). Bare `asr24live` lands here.
//!
//! Design source: `~/Tools/asr/asr24live-desktop.figcraft`, page
//! **"🖥 UI with logo"** — Home and Settings. Behaviour follows the
//! Python `gui.py` it replaces (save semantics, mic test, validation
//! messages, tray, autostart), with the redesign's new Home screen
//! (daemon card, recent transcripts, mic test / open transcripts).
//!
//! Architecture notes:
//!
//! - **One process** (Phase 10): the hotkey service runs on a worker
//!   thread ([`asr24live_daemon::Service`]) and the HUD is this
//!   process's second iced window — there are no `asr24live
//!   start/stop/status/daemon` subcommands anymore. The pid file and
//!   `state.json` stay as byte-identical status/diagnostic artifacts:
//!   the status pill reads the former, the HUD pill the latter.
//! - **Closing** — the window hides to the tray; the tray's Quit stops
//!   the service (its `finally` cleans the pid file and writes idle
//!   state) and exits, so nothing outlives the app.
//! - Blocking work (service start/stop, mic test, source list, file
//!   dialogs) runs through `Task::perform` + `smol::unblock`, never in
//!   `update`.
//! - The tray (ksni) lives on its own D-Bus thread; messages reach this
//!   loop through a `stream::channel` Task, updates go back through
//!   `Handle::update`.

pub mod autostart;
pub mod form;
pub mod home;
pub mod hotkeyfmt;
pub mod hud;
pub mod languages;
pub mod mic_test;
pub mod micdev;
pub mod models;
pub mod ops;
pub mod pill;
pub mod settings;
pub mod statusvm;
pub mod theme;
pub mod timefmt;
pub mod transcripts;
pub mod tray;
pub mod widgets;

use iced::futures::SinkExt;
use iced::keyboard::{Key, Modifiers};
use iced::widget::stack;
use iced::{event, time, window, Color, Element, Size, Subscription, Task};

use std::path::PathBuf;

use asr24live_daemon::Service;
use asr24live_platform::{
    probe_system, BackendPlan, EnvOverrides, HotkeyKind, OverlayKind as PlanOverlay,
};
use asr24live_wayland::overlay::{spawn_overlay, OverlayHandle, OverlayKind};
use form::Form;
use pill::Pill;
use tray::TrayMsg;
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

/// Window sizes per fig frame (`Home — asr24live` 640×683,
/// `Settings — asr24live` 640×909).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Settings,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Home => "asr24live",
            Screen::Settings => "asr24live settings",
        }
    }

    /// Window sizes per fig frame (`Home — asr24live` 640×683,
    /// `Settings — asr24live` 640×909).
    ///
    /// Home carries +17 px over the fig: the fig's sample transcripts
    /// are all single-line, while a real log entry wraps — the
    /// scrollable below covers anything longer still.
    fn size(self) -> Size {
        match self {
            Screen::Home => Size::new(640.0, 700.0),
            Screen::Settings => Size::new(640.0, 909.0),
        }
    }
}

/// Every event the screens can raise.
#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    /// 150 ms: re-read `state.json`, re-check the pill + hints.
    HudTick,
    /// 550 ms: flip the recording dot's blink phase.
    Blink,
    Opened(window::Id),
    CloseRequested(window::Id),
    Nav(Screen),
    /// The HUD window's raw X id (for the X-side overlay hints).
    RawId(u64),

    // service control (in-process thread, Phase 10)
    StartDaemon,
    StopDaemon,
    /// `("start" | "stop", result)` — start errors are dialog text
    /// (`failed to start: ERROR …`, Python's wording), stop is silent.
    DaemonDone(&'static str, Result<String, String>),

    // settings form
    HotkeyChanged(String),
    SourcePicked(String),
    /// The dropdown picked an installed model by **name** — the path
    /// (app-managed, models dir) is resolved on the update side.
    ModelPicked(String),
    LanguagePicked(String),
    ToggleHud(bool),
    ToggleNotifications(bool),
    ToggleTray(bool),
    ToggleAutostart(bool),
    /// Opt-in typing (§8 Q2): prefer libei over the clipboard floor.
    ToggleTyped(bool),
    Save {
        restart: bool,
    },
    SaveDone(Box<SaveOutcome>),
    ChangeHotkey,
    CaptureKey(Key, Modifiers),
    /// Settings ▸ Rebind (Wayland tiers, §8 Q3): re-open the portal
    /// binding dialog (via the daemon) or rewrite the gsettings
    /// binding.
    RebindHotkey,
    RebindDone(Result<(), String>),

    // model library (Phase 8 — Settings ▸ Manage… opens the modal)
    BrowseModel,
    LibraryClose,
    ModalDismiss,
    LibrarySearch(String),
    LibraryChip(asr24live_models::Chip),
    LibraryTab(models::Tab),
    /// Model-library language filter: a base code (`en`), empty = any.
    LibraryLanguage(String),
    DownloadStart(String),
    DownloadEvent(String, asr24live_models::Event),
    DownloadCancel,
    UseModel(String),
    UseDone(Result<(), String>),
    DeleteAsk(String),
    DeleteConfirm,
    DeleteCancel,
    DeleteDone(Result<PathBuf, String>),

    RefreshMics,
    MicsLoaded(Vec<String>),

    // mic test
    MicTest,
    MicDone(mic_test::MicOutcome),

    // misc
    OpenTranscripts,
    OpenTranscriptsDone(Result<(), String>),
    DialogOk,
    DialogDismiss,
    Tray(TrayMsg),
    /// Cleanup finished — terminate the event loop.
    Quit,
}

/// Attempts to send the HUD's overlay hints before giving up (≈ 7.5 s
/// of 150 ms ticks — plenty for any window manager to manage the
/// window). Ported from the standalone HUD (Phase 5).
const MAX_HINT_ATTEMPTS: u32 = 50;

/// HUD pill poll interval (Python's `QTimer` at 150 ms).
const HUD_POLL_MS: u64 = 150;
/// HUD blink interval (Python's `QTimer` at 550 ms).
const HUD_BLINK_MS: u64 = 550;

/// Result of the save worker — the update side picks the dialog, like
/// Python's `on_save` branches.
#[derive(Debug, Clone)]
pub struct SaveOutcome {
    /// `Err` = validation or write failure → nothing was saved.
    pub saved: Result<(), String>,
    /// Save succeeded but the autostart file write failed → Python
    /// warned `Start on login: …` and re-synced the checkbox.
    pub autostart_err: Option<String>,
    pub running_before: bool,
    pub restart: bool,
    /// Present when `restart && running_before`: the service restart's
    /// result (start errors are dialog text).
    pub start_result: Option<Result<String, String>>,
}

/// What the GUI needs from the backend plan (§4) — resolved once at
/// boot; the daemon re-probes at its start and `doctor` prints the
/// full picture.
#[derive(Clone, Copy, Debug)]
pub struct HudPlan {
    /// The hotkey tier — drives the Settings hotkey UX (§8 Q3).
    pub hotkey: HotkeyKind,
    /// The HUD backend — the iced window on X11, the overlay pill on
    /// Wayland (§5.4).
    pub hud: HudBackend,
}

/// The HUD implementation for this session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudBackend {
    /// The iced toplevel + EWMH hints (X11 sessions — Phase 5's path,
    /// unchanged).
    IcedWindow,
    /// wlr-layer-shell pill (Wayland tier 1).
    LayerShell,
    /// XWayland override-redirect pill (Wayland tier 2 — GNOME).
    XWayland,
    /// No pill (headless / neither protocol reachable).
    Noop,
}

impl HudPlan {
    /// Settings' hotkey row is rebind-driven on the Wayland tiers
    /// (§8 Q3: the desktop's shortcut dialog owns the key).
    pub fn rebind_hotkey(&self) -> bool {
        matches!(self.hotkey, HotkeyKind::Portal | HotkeyKind::Gsettings)
    }
}

pub struct Gui {
    window: Option<window::Id>,
    /// The overlay HUD window (Phase 10: second iced window of this
    /// process instead of a spawned `asr24live hud` child) — X11
    /// sessions only: on Wayland the HUD is the overlay thread below
    /// (plan §5.4), so this stays `None`.
    hud_window: Option<window::Id>,
    /// The Wayland overlay pill (layer-shell or XWayland), when the
    /// plan routed the HUD off the iced window.
    overlay: Option<OverlayHandle>,
    /// The backend plan, resolved once at boot (§4). Drives the HUD
    /// shape and the Settings hotkey UX (§8 Q3).
    plan: HudPlan,
    screen: Screen,
    /// `--hidden`: boot with the window unmapped (autostart).
    hidden: bool,

    /// The in-process push-to-talk service (Phase 10) — start/stop/
    /// restart from the Home card, the tray menu and Save & restart.
    service: Service,

    // HUD overlay state (ported from the standalone hud crate)
    pill: Option<Pill>,
    blink_on: bool,
    /// Mirrors the HUD window's visibility mode (starts mapped — see
    /// `hud::window_settings`).
    hud_visible: bool,
    /// Our own X connection (winit keeps its own; X clients are allowed
    /// to have several) — used for placement and the overlay hints.
    hud_conn: Option<(RustConnection, usize)>,
    /// The HUD window's raw X id, once known.
    hud_xid: Option<u32>,
    /// Overlay-hint attempts so far; capped by [`MAX_HINT_ATTEMPTS`].
    hints_attempts: u32,
    /// Top-right placement, computed before the first frame.
    hud_pos: (i32, i32),

    form: Form,

    // daemon status (pid file + pid_alive, polled every second like
    // Python's QTimer)
    running: bool,
    pid: Option<i64>,
    /// The hotkey the running daemon actually grabbed (from the pid
    /// file) — what the hint chip shows.
    daemon_hotkey: String,

    // Home: recent transcripts
    entries: Vec<transcripts::Entry>,
    entries_sig: Option<(u64, u128)>,
    now: f64,

    // mic test (shared by both screens)
    mic_status: Option<String>,
    mic_output: Option<String>,
    mic_busy: bool,

    // hotkey capture (Settings ▸ Change)
    capture: Option<String>,
    capture_error: Option<String>,

    dialog: Option<String>,

    // model library (Phase 8)
    /// `Some` while the Model library modal is open.
    modal: Option<models::Modal>,
    /// The confirm-delete prompt riding above the modal.
    confirm: Option<models::Confirm>,
    /// The in-flight download (kept outside `modal` so progress and
    /// Cancel survive closing the modal).
    dl: Option<models::Active>,

    mic_sources: Vec<micdev::Mic>,

    tray: Option<tray::TrayCtl>,
    /// Last daemon state pushed to the tray menu label.
    tray_running: bool,
    close_hint_shown: bool,
}

impl Gui {
    fn boot(hidden: bool) -> (Gui, Task<Message>) {
        let form = Form::load();

        // Daemon status up front (the header pill must be right on the
        // first frame). A pid file left behind by a killed run already
        // reports Stopped via `pid_alive` — tidy it up so the next
        // reader doesn't have to.
        let info = asr24live_core::read_pidfile();
        let running = info
            .as_ref()
            .is_some_and(|i| asr24live_core::pid_alive(i.pid, true));
        if info
            .as_ref()
            .is_some_and(|i| !asr24live_core::pid_alive(i.pid, true))
        {
            asr24live_core::cleanup_pidfile();
        }
        let pid = if running {
            info.as_ref().map(|i| i.pid)
        } else {
            None
        };
        let daemon_hotkey = if running {
            info.map(|i| i.hotkey).unwrap_or_default()
        } else {
            String::new()
        };

        let mut tasks = Vec::new();

        // ---- Backend plan (§4): one probe at boot shapes the HUD and
        // the Settings hotkey UX. The daemon re-probes at its start;
        // both agree because both probe the same session.
        let plan = BackendPlan::select(&probe_system(), &EnvOverrides::from_env());
        let hud_plan = HudPlan {
            hotkey: plan.hotkey.backend,
            hud: match plan.overlay.backend {
                PlanOverlay::Ewmh => HudBackend::IcedWindow,
                PlanOverlay::LayerShell => HudBackend::LayerShell,
                PlanOverlay::XWayland => HudBackend::XWayland,
                PlanOverlay::Noop => HudBackend::Noop,
            },
        };

        // Tray: always created (the `tray` toggle only drives its
        // visibility); in `--hidden` mode it is forced visible. Decided
        // before the window opens: `--hidden` with no tray would be an
        // unreachable app, so show the window instead (this is what
        // `show_when_opened` used to do once the window existed).
        let tray_visible = form.tray || hidden;
        let tray = tray::spawn(running, tray_visible);
        let show_main = !hidden || tray.is_none();

        // ---- The HUD. X11: the iced toplevel window (Phase 5's EWMH
        // path — placement, hints, passthrough all need the X ids).
        // Wayland: no iced HUD window at all (`raw_id`/passthrough/
        // AlwaysOnTop are X11 semantics, §5.1) — the overlay thread
        // owns the pill instead (§5.4), sharing `pill::compute` via
        // `asr24live-core`.
        let (hud_conn, hud_pos, hud_window, overlay) = match hud_plan.hud {
            HudBackend::IcedWindow => {
                let hud_conn = x11rb::connect(None).ok();
                let hud_pos = hud_conn
                    .as_ref()
                    .map(|(conn, screen)| {
                        let area = asr24live_x11::hud::work_area(conn, *screen);
                        asr24live_x11::hud::window_position(&area, hud::WINDOW_WIDTH)
                    })
                    .unwrap_or((0, 0));
                let (hud_id, hud_task) = window::open(hud::window_settings(hud_pos));
                tasks.push(hud_task.map(Message::Opened));
                (hud_conn, hud_pos, Some(hud_id), None)
            }
            hud_backend => {
                let overlay = match hud_backend {
                    HudBackend::LayerShell => {
                        Some(spawn_overlay(OverlayKind::LayerShell, form.hud))
                    }
                    HudBackend::XWayland => Some(spawn_overlay(OverlayKind::XWayland, form.hud)),
                    HudBackend::Noop => None,
                    HudBackend::IcedWindow => unreachable!("handled above"),
                };
                if let Some(overlay) = &overlay {
                    let _ = overlay; // spawned; joined on quit
                }
                (None, (0, 0), None, overlay)
            }
        };

        // The main window — every session opens it (`--hidden` may
        // leave it unmapped when a tray exists).
        let (main_id, main_task) = window::open(main_window_settings(Screen::Home, show_main));

        let mut gui = Gui {
            window: Some(main_id),
            hud_window,
            screen: Screen::Home,
            overlay,
            plan: hud_plan,
            hidden,
            service: Service::new(),
            pill: None,
            blink_on: true,
            // Created mapped (see `hud::window_settings`); the first
            // `HudTick` hides it outright when there is no pill. No
            // window on Wayland — nothing to track.
            hud_visible: hud_window.is_some(),
            hud_conn,
            hud_xid: None,
            hints_attempts: 0,
            hud_pos,
            running,
            pid,
            daemon_hotkey,
            entries: Vec::new(),
            entries_sig: None,
            now: now_epoch(),
            mic_status: None,
            mic_output: None,
            mic_busy: false,
            capture: None,
            capture_error: None,
            dialog: None,
            modal: None,
            confirm: None,
            dl: None,
            mic_sources: Vec::new(),
            tray: None,
            tray_running: false,
            close_hint_shown: false,
            form,
        };
        gui.entries_sig = transcripts::signature();
        gui.entries = transcripts::recent(3);

        // Materialize the windows; `open_events` also reports them, but
        // the Task must run for them to exist at all. (The HUD task was
        // pushed inside the boot branch — Wayland opens none.)
        tasks.push(main_task.map(Message::Opened));

        if let Some((ctl, rx)) = tray {
            gui.tray_running = running;
            gui.tray = Some(ctl);
            tasks.push(Task::stream(iced::stream::channel(
                8,
                move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
                    while let Ok(msg) = rx.recv().await {
                        if sender.send(Message::Tray(msg)).await.is_err() {
                            break;
                        }
                    }
                },
            )));
        }

        // Mic source list for the Microphone pick-list (inputs only).
        tasks.push(Task::perform(
            async { smol::unblock(asr24live_audio::input_source_names).await },
            Message::MicsLoaded,
        ));

        (gui, Task::batch(tasks))
    }

    /// Python's 1 s `refresh_status`: pid file + `pid_alive`.
    fn refresh_status(&mut self) {
        let info = asr24live_core::read_pidfile();
        self.running = info
            .as_ref()
            .is_some_and(|i| asr24live_core::pid_alive(i.pid, true));
        self.pid = if self.running {
            info.as_ref().map(|i| i.pid)
        } else {
            None
        };
        self.daemon_hotkey = if self.running {
            info.map(|i| i.hotkey).unwrap_or_default()
        } else {
            String::new()
        };
    }

    fn dialog(&mut self, message: impl Into<String>) -> Task<Message> {
        self.dialog = Some(message.into());
        Task::none()
    }

    /// Keep the language honest across a model change: when the new
    /// model does not advertise the selected language, fall back to
    /// auto-detect rather than keep a combination the model cannot
    /// transcribe (transcribe.cpp would reject it at runtime).
    fn sync_language(&mut self) {
        if !languages::supported(&self.form.model, &self.form.language) {
            self.form.language = languages::AUTO.to_string();
        }
    }

    /// The effective tray visibility (spawn failures count as off).
    fn tray_effective(&self) -> bool {
        self.tray.is_some() && (self.form.tray || self.hidden)
    }

    /// Show/hide the HUD window whenever the pill's presence changes —
    /// via `window::set_mode`, the sanctioned winit path (mapping
    /// behind winit's back never sticks; Phase 5 verified this).
    fn visibility_task(&mut self) -> Task<Message> {
        let want = self.pill.is_some();
        if want == self.hud_visible {
            return Task::none();
        }
        let Some(id) = self.hud_window else {
            return Task::none(); // not open yet; `Opened` re-applies
        };
        self.hud_visible = want;
        window::set_mode(
            id,
            if want {
                window::Mode::Windowed
            } else {
                window::Mode::Hidden
            },
        )
    }

    /// Send the HUD's overlay hints until the window manager
    /// acknowledges them (its `_NET_WM_STATE` echo proves both
    /// ClientMessages landed). Ported from the standalone HUD.
    fn pump_hints(&mut self) {
        if self.hints_attempts >= MAX_HINT_ATTEMPTS {
            return;
        }
        let (Some((conn, screen)), Some(xid)) = (&self.hud_conn, self.hud_xid) else {
            return;
        };
        if let Err(e) = asr24live_x11::hud::make_untouchable(conn, xid, *screen) {
            eprintln!("asr24live hud: cannot set overlay hints: {e}");
            return;
        }
        self.hints_attempts += 1;
        let Ok(cookie) = conn.intern_atom(false, b"_NET_WM_STATE_SKIP_TASKBAR") else {
            return;
        };
        let Ok(reply) = cookie.reply() else {
            return;
        };
        match asr24live_x11::hud::net_wm_state_has(conn, xid, reply.atom) {
            // Done: the WM processed the messages (each carries two
            // atoms, so one acknowledgement covers all three states).
            Ok(true) => self.hints_attempts = MAX_HINT_ATTEMPTS,
            Ok(false) => {} // not managed yet — try again next tick
            Err(e) => eprintln!("asr24live hud: cannot read _NET_WM_STATE: {e}"),
        }
    }

    /// Re-assert the position while shown — the window manager may
    /// place the window itself when it maps it (Python re-`_place()`d
    /// on every show for the same reason).
    fn reaffirm_position(&self) {
        if let (Some((conn, _)), Some(xid)) = (&self.hud_conn, self.hud_xid) {
            if let Err(e) =
                asr24live_x11::hud::configure_position(conn, xid, self.hud_pos.0, self.hud_pos.1)
            {
                eprintln!("asr24live hud: cannot position window: {e}");
            }
        }
    }

    /// Full shutdown: stop the service (its `finally` cleans the pid
    /// file and writes idle `state.json`) and exit only once that is
    /// done — nothing outlives the app (Phase 10).
    fn quit(&mut self) -> Task<Message> {
        let service = self.service.clone();
        Task::perform(
            async move { smol::unblock(move || service.stop()).await },
            |_| Message::Quit,
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.now = now_epoch();
                self.refresh_status();

                // Reload the transcript list only when the log changed.
                let sig = transcripts::signature();
                if sig != self.entries_sig {
                    self.entries_sig = sig;
                    self.entries = transcripts::recent(3);
                }

                // Keep the tray menu label in step (like Python's flip
                // on every timer tick, but only on change).
                if let (Some(tray), true) = (&self.tray, self.running != self.tray_running) {
                    self.tray_running = self.running;
                    tray::set_running(&tray.handle, self.running);
                }
                Task::none()
            }

            Message::HudTick => {
                // The pill follows `state.json` (written by the service
                // thread) but only while a service is genuinely alive —
                // a stale file from a killed run must not show a
                // phantom REC. The HUD toggle is the form's mirror of
                // the `hud` config key.
                self.pill = if self.form.hud && self.running {
                    pill::compute(&asr24live_core::read_state(), now_epoch(), self.blink_on)
                } else {
                    None
                };
                self.pump_hints();
                let was_shown = self.hud_visible;
                let visibility = self.visibility_task();
                // Re-assert the position once per show, like Python's
                // `_place()` on every `_show()`.
                if self.hud_visible && !was_shown {
                    self.reaffirm_position();
                }
                visibility
            }

            Message::Blink => {
                self.blink_on = !self.blink_on;
                Task::none()
            }

            Message::Opened(id) => {
                if Some(id) == self.hud_window {
                    // Click-through: empty input shape (winit → XFixes),
                    // the raw X id for the overlay hints, and the first
                    // visibility pass (hide until there is a pill).
                    let passthrough = window::enable_mouse_passthrough(id);
                    let raw =
                        window::raw_id::<Message>(id).then(|xid| Task::done(Message::RawId(xid)));
                    let visibility = self.visibility_task();
                    return Task::batch([passthrough, raw, visibility]);
                }
                self.window = Some(id);
                Task::none()
            }

            Message::RawId(xid) => {
                self.hud_xid = Some(xid as u32);
                self.pump_hints();
                Task::none()
            }

            Message::CloseRequested(id) => {
                if Some(id) == self.hud_window {
                    // The overlay is click-through and never user-
                    // closable; ignore (hiding is `visibility_task`'s
                    // job, and closing would invalidate the id).
                    return Task::none();
                }
                if self.tray_effective() {
                    // Minimize to tray, once hinting how to get back.
                    if !self.close_hint_shown {
                        self.close_hint_shown = true;
                        asr24live_core::notify_always(
                            "asr24live",
                            "Still running in the tray — click the icon to reopen",
                        );
                    }
                    // Wayland has no "hide a toplevel" (winit's
                    // set_visible is a no-op there — the close button
                    // did nothing at all), so hiding to the tray
                    // *destroys* the window and the tray's Open
                    // re-opens it: the standard pattern for Wayland
                    // tray apps. iced runs in daemon mode, so an empty
                    // window set does not exit the app; the daemon
                    // thread and the overlay pill keep running. X11
                    // gets the same path — close + re-open works
                    // everywhere.
                    self.window = None;
                    window::close(id)
                } else {
                    // No tray: closing the window *is* quitting.
                    self.quit()
                }
            }

            Message::Nav(screen) => {
                if screen == self.screen {
                    return Task::none();
                }
                self.screen = screen;
                self.capture = None;
                self.capture_error = None;
                match self.window {
                    Some(id) => window::resize(id, screen.size()),
                    None => Task::none(),
                }
            }

            // ------------------------------------------- service control
            Message::StartDaemon => {
                let service = self.service.clone();
                Task::perform(
                    async move { smol::unblock(move || service.start()).await },
                    |res| Message::DaemonDone("start", res),
                )
            }

            Message::StopDaemon => {
                let service = self.service.clone();
                Task::perform(
                    async move { smol::unblock(move || service.stop()).await },
                    |_| Message::DaemonDone("stop", Ok(String::new())),
                )
            }

            Message::DaemonDone(kind, res) => {
                self.refresh_status();
                // Python: start failures warn (`failed to start: ERROR
                // …`), stop failures are ignored silently.
                if kind == "start" {
                    if let Err(text) = res {
                        return self.dialog(text);
                    }
                }
                Task::none()
            }

            // --------------------------------------------------- form
            Message::HotkeyChanged(v) => {
                self.form.hotkey = v;
                Task::none()
            }
            Message::SourcePicked(v) => {
                self.form.source = v;
                Task::none()
            }
            Message::ModelPicked(name) => {
                // The field shows names; the path is resolved against
                // the app-managed models dir (plus any older path still
                // listed by `models::installed`).
                if let Some(opt) = models::installed().into_iter().find(|o| o.name == name) {
                    self.form.model = opt.path.to_string_lossy().into_owned();
                    self.sync_language();
                }
                Task::none()
            }
            Message::LanguagePicked(v) => {
                self.form.language = v;
                Task::none()
            }
            Message::ToggleHud(v) => {
                self.form.hud = v;
                // The Wayland overlay pill follows the toggle live (the
                // iced HUD reads it each `HudTick`).
                if let Some(overlay) = &self.overlay {
                    overlay.set_enabled(v);
                }
                Task::none()
            }
            Message::ToggleNotifications(v) => {
                self.form.notifications = v;
                Task::none()
            }
            Message::ToggleTray(v) => {
                self.form.tray = v;
                Task::none()
            }
            Message::ToggleAutostart(v) => {
                self.form.autostart = v;
                Task::none()
            }

            Message::ToggleTyped(v) => {
                self.form.typed = v;
                Task::none()
            }

            // ---------------------------------------------------- save
            Message::Save { restart } => {
                let form = self.form.clone();
                let existing = asr24live_core::load_config();
                let running_before = self.running;
                let service = self.service.clone();
                Task::perform(
                    async move {
                        smol::unblock(move || -> SaveOutcome {
                            let ok = SaveOutcome {
                                saved: Ok(()),
                                autostart_err: None,
                                running_before,
                                restart,
                                start_result: None,
                            };
                            // Python `_validate` first — nothing is
                            // written when it fails.
                            if let Err(e) = form.validate() {
                                return SaveOutcome {
                                    saved: Err(e),
                                    ..ok
                                };
                            }
                            let cfg = form.build_config(&existing);
                            if let Err(e) = asr24live_core::save_config(&cfg) {
                                return SaveOutcome {
                                    saved: Err(e.to_string()),
                                    ..ok
                                };
                            }
                            // Autostart side effect (Python ran it on
                            // every save, success or restart).
                            let autostart_err = autostart::launch_command()
                                .map_err(|e| e.to_string())
                                .and_then(|cmd| autostart::set_enabled(form.autostart, &cmd))
                                .err();
                            // Save & restart on a *running* service:
                            // `start` stops the old loop first and
                            // resolves the freshly saved config itself.
                            let start_result = if restart && running_before {
                                Some(service.start())
                            } else {
                                None
                            };
                            SaveOutcome {
                                autostart_err,
                                start_result,
                                ..ok
                            }
                        })
                        .await
                    },
                    |out| Message::SaveDone(Box::new(out)),
                )
            }

            Message::SaveDone(out) => {
                if let Err(e) = out.saved {
                    return self.dialog(e);
                }
                // Tray visibility applies immediately on save (Python
                // `_apply_tray`).
                if let Some(tray) = &self.tray {
                    tray::set_visible(&tray.handle, self.form.tray || self.hidden);
                }
                if let Some(err) = out.autostart_err {
                    // Re-sync the checkbox from disk, like Python.
                    self.form.autostart = autostart::enabled();
                    return self.dialog(format!("Start on login: {err}"));
                }
                self.refresh_status();
                if out.restart && out.running_before {
                    // Successful restart shows no dialog (Python); a
                    // failed one reports the start error verbatim.
                    match out.start_result {
                        Some(Err(text)) => self.dialog(text),
                        _ => Task::none(),
                    }
                } else if out.running_before {
                    self.dialog(
                        "Settings saved.\n\
                         The running daemon uses the old values — \
                         press “Save & restart daemon” to apply them.",
                    )
                } else {
                    self.dialog("Settings saved.")
                }
            }

            // ------------------------------------- hotkey capture
            Message::ChangeHotkey => {
                // (X11 path; the Wayland tiers never offer capture.)
                self.capture = Some(String::new());
                self.capture_error = None;
                Task::none()
            }

            Message::RebindHotkey => {
                let kind = self.plan.hotkey;
                let spec = self.form.hotkey.clone();
                Task::perform(
                    async move { smol::unblock(move || rebind_hotkey(kind, &spec)).await },
                    Message::RebindDone,
                )
            }

            Message::RebindDone(result) => match result {
                Ok(()) => self.dialog(match self.plan.hotkey {
                    // Tier 1: the portal dialog re-opens — but closing
                    // it still leaves a working key (the GNOME
                    // keybinding fallback binds the configured spec).
                    HotkeyKind::Portal => format!(
                        "Pick a key in your desktop's shortcut dialog — or \
                         simply close it: {} is bound automatically.",
                        self.form.hotkey
                    ),
                    _ => format!("{} is bound as the global hotkey.", self.form.hotkey),
                }),
                Err(e) => self.dialog(e),
            },

            Message::CaptureKey(key, modifiers) => {
                if self.capture.is_none() {
                    return Task::none();
                }
                if hotkeyfmt::is_escape(&key) {
                    self.capture = None;
                    self.capture_error = None;
                    return Task::none();
                }
                if hotkeyfmt::is_modifier(&key) {
                    // Show the held modifiers while waiting for a key.
                    let mut parts: Vec<&str> = Vec::new();
                    if modifiers.contains(Modifiers::CTRL) {
                        parts.push("ctrl");
                    }
                    if modifiers.contains(Modifiers::SHIFT) {
                        parts.push("shift");
                    }
                    if modifiers.contains(Modifiers::ALT) {
                        parts.push("alt");
                    }
                    if modifiers.contains(Modifiers::LOGO) {
                        parts.push("super");
                    }
                    self.capture = Some(if parts.is_empty() {
                        String::new()
                    } else {
                        format!("{}+…", parts.join("+"))
                    });
                    return Task::none();
                }
                let Some(spec) = hotkeyfmt::capture_spec(&key, modifiers) else {
                    return Task::none(); // unnamed key — keep waiting
                };
                match asr24live_x11::parse_spec(&spec) {
                    Ok(_) => {
                        self.form.hotkey = spec;
                        self.capture = None;
                        self.capture_error = None;
                    }
                    Err(e) => {
                        // e.g. a modifier-less press — teach and retry.
                        self.capture_error = Some(format!("Invalid hotkey: {e}"));
                    }
                }
                Task::none()
            }

            // --------------------------------------------- model library
            // Settings ▸ Manage… opens the modal (fig: `Modal — Model
            // library (opens from Browse…)`).
            Message::BrowseModel => {
                self.modal = Some(models::Modal::open());
                self.confirm = None;
                Task::none()
            }

            Message::LibraryClose => {
                self.modal = None;
                self.confirm = None;
                Task::none()
            }

            // Backdrop clicks are swallowed (QMessageBox parity — only
            // the ✕ closes the modal).
            Message::ModalDismiss => Task::none(),

            Message::LibrarySearch(query) => {
                if let Some(m) = &mut self.modal {
                    m.search = query;
                }
                Task::none()
            }

            Message::LibraryChip(chip) => {
                if let Some(m) = &mut self.modal {
                    m.chip = chip;
                }
                Task::none()
            }

            Message::LibraryTab(tab) => {
                if let Some(m) = &mut self.modal {
                    m.tab = tab;
                }
                Task::none()
            }

            Message::LibraryLanguage(code) => {
                if let Some(m) = &mut self.modal {
                    m.language = code;
                }
                Task::none()
            }

            Message::DownloadStart(id) => {
                // One download at a time (the fig shows a single
                // in-flight row); a second click is ignored.
                if self.dl.is_some() {
                    return Task::none();
                }
                let Some(v) = models::find(&id) else {
                    return Task::none();
                };
                if let Err(e) = asr24live_models::ensure_models_dir() {
                    return self
                        .dialog(format!("{}: {e}", asr24live_models::models_dir().display()));
                }
                let (tx, rx) = async_channel::unbounded();
                let cancel =
                    asr24live_models::download::start(&v.url(), v.path(), v.pick.size_bytes, tx);
                self.dl = Some(models::Active {
                    variant: id.clone(),
                    done: 0,
                    total: v.pick.size_bytes,
                    cancel,
                });
                // Bridge the worker thread's channel into the update
                // loop (same shape as the tray's stream Task).
                Task::stream(iced::stream::channel(
                    16,
                    move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
                        while let Ok(ev) = rx.recv().await {
                            let terminal = matches!(
                                ev,
                                asr24live_models::Event::Done(_)
                                    | asr24live_models::Event::Failed(_)
                                    | asr24live_models::Event::Cancelled
                            );
                            if sender
                                .send(Message::DownloadEvent(id.clone(), ev))
                                .await
                                .is_err()
                            {
                                break;
                            }
                            if terminal {
                                break;
                            }
                        }
                    },
                ))
            }

            Message::DownloadEvent(id, ev) => match ev {
                asr24live_models::Event::Progress { done, total } => {
                    if let Some(dl) = &mut self.dl {
                        if dl.variant == id {
                            dl.done = done;
                            dl.total = total;
                        }
                    }
                    Task::none()
                }
                asr24live_models::Event::Done(_) => {
                    self.dl = None;
                    if let Some(m) = &mut self.modal {
                        m.rescan();
                    }
                    Task::none()
                }
                asr24live_models::Event::Failed(e) => {
                    self.dl = None;
                    self.dialog(e)
                }
                asr24live_models::Event::Cancelled => {
                    // The `.part` stays for a later resume.
                    self.dl = None;
                    Task::none()
                }
            },

            Message::DownloadCancel => {
                if let Some(dl) = &self.dl {
                    dl.cancel.cancel();
                }
                Task::none()
            }

            // **Use** activates immediately: writes `model` to config
            // and syncs the Settings field.
            Message::UseModel(id) => {
                let Some(v) = models::find(&id) else {
                    return Task::none();
                };
                let path = v.path();
                Task::perform(
                    async move { smol::unblock(move || asr24live_models::activate_path(&path)).await },
                    Message::UseDone,
                )
            }

            Message::UseDone(Ok(())) => {
                let current = asr24live_models::current_model();
                self.form.model = current.to_string_lossy().into_owned();
                self.sync_language();
                if let Some(m) = &mut self.modal {
                    m.model_path = current;
                }
                Task::none()
            }
            Message::UseDone(Err(e)) => self.dialog(e),

            Message::DeleteAsk(id) => {
                let in_use = models::find(&id)
                    .zip(self.modal.as_ref())
                    .is_some_and(|(v, m)| asr24live_models::in_use(v, &m.model_path));
                self.confirm = Some(models::Confirm {
                    variant: id,
                    in_use,
                });
                Task::none()
            }

            Message::DeleteCancel => {
                self.confirm = None;
                Task::none()
            }

            Message::DeleteConfirm => {
                let Some(c) = self.confirm.take() else {
                    return Task::none();
                };
                // The button is disabled while in use; this is the
                // belt-and-braces guard for the same rule.
                if c.in_use {
                    return self.dialog("It's currently in use — set another model first.");
                }
                let Some(v) = models::find(&c.variant) else {
                    return Task::none();
                };
                let current = self
                    .modal
                    .as_ref()
                    .map(|m| m.model_path.clone())
                    .unwrap_or_else(asr24live_models::current_model);
                let target = v.clone();
                Task::perform(
                    async move {
                        smol::unblock(move || asr24live_models::delete(&target, &current)).await
                    },
                    Message::DeleteDone,
                )
            }

            Message::DeleteDone(res) => {
                self.confirm = None;
                match res {
                    Ok(_) => {
                        if let Some(m) = &mut self.modal {
                            m.rescan();
                        }
                        Task::none()
                    }
                    Err(e) => self.dialog(e),
                }
            }

            Message::RefreshMics => Task::perform(
                async { smol::unblock(asr24live_audio::input_source_names).await },
                Message::MicsLoaded,
            ),

            Message::MicsLoaded(names) => {
                self.mic_sources = micdev::options(names);
                Task::none()
            }

            // ------------------------------------------------ mic test
            Message::MicTest => {
                if self.mic_busy {
                    return Task::none();
                }
                // Python validated the (unsaved) form first.
                if let Err(e) = self.form.validate() {
                    return self.dialog(e);
                }
                self.mic_busy = true;
                self.mic_status = Some("recording 3 s…".to_string());
                self.mic_output = None;

                let source = self.form.source.clone();
                let model = std::path::PathBuf::from(self.form.model.trim());
                let language = self.form.language_opt();
                Task::perform(
                    async move {
                        smol::unblock(move || mic_test::run(&source, &model, language.as_deref()))
                            .await
                    },
                    Message::MicDone,
                )
            }

            Message::MicDone(outcome) => {
                self.mic_busy = false;
                match outcome {
                    mic_test::MicOutcome::Ok { text, took } => {
                        self.mic_status = Some(format!("ok — {took:.1}s"));
                        self.mic_output = Some(text);
                    }
                    mic_test::MicOutcome::NoSpeech => {
                        self.mic_status = Some("no speech".to_string());
                        self.mic_output = Some("(no speech detected)".to_string());
                    }
                    mic_test::MicOutcome::Failed(err) => {
                        self.mic_status = Some("failed".to_string());
                        self.mic_output = Some(format!("✗ {err}"));
                    }
                }
                Task::none()
            }

            // --------------------------------------------------- misc
            Message::OpenTranscripts => {
                let path = asr24live_core::paths::transcript_log();
                Task::perform(
                    async move {
                        smol::unblock(move || ops::open_transcripts(&path))
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::OpenTranscriptsDone,
                )
            }

            Message::OpenTranscriptsDone(Err(e)) => self.dialog(e),
            Message::OpenTranscriptsDone(Ok(())) => Task::none(),

            Message::DialogOk => {
                self.dialog = None;
                Task::none()
            }
            // Clicking the scrim keeps the dialog (QMessageBox was
            // modal — the backdrop does nothing).
            Message::DialogDismiss => Task::none(),

            Message::Tray(msg) => match msg {
                TrayMsg::Open => match self.window {
                    Some(id) => Task::batch([
                        window::set_mode(id, window::Mode::Windowed),
                        window::gain_focus(id),
                    ]),
                    // The window was closed to the tray (Wayland) or
                    // never opened (`--hidden` autostart): open it
                    // fresh on the current screen.
                    None => {
                        let (_, task) = window::open(main_window_settings(self.screen, true));
                        task.map(Message::Opened)
                    }
                },
                TrayMsg::ToggleDaemon => {
                    if self.running {
                        self.update(Message::StopDaemon)
                    } else {
                        self.update(Message::StartDaemon)
                    }
                }
                TrayMsg::Quit => self.quit(),
            },

            // Cleanup (service stop) finished — terminate.
            Message::Quit => {
                // Join the overlay pill first (≤ one poll tick), then exit.
                if let Some(overlay) = &mut self.overlay {
                    overlay.stop();
                }
                iced::exit()
            }
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            // Python's 1 s status timer.
            time::every(std::time::Duration::from_millis(1000)).map(|_| Message::Tick),
            // The HUD pill's timers (Phase 5's standalone HUD): state
            // poll at 150 ms, dot blink at 550 ms.
            time::every(std::time::Duration::from_millis(HUD_POLL_MS)).map(|_| Message::HudTick),
            time::every(std::time::Duration::from_millis(HUD_BLINK_MS)).map(|_| Message::Blink),
            window::open_events().map(Message::Opened),
            window::close_requests().map(Message::CloseRequested),
            // Global key capture for Settings ▸ Change (listens even
            // when a widget would have consumed the event; `update`
            // ignores it outside a capture).
            event::listen_with(|event, _status, _id| match event {
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key, modifiers, ..
                }) => Some(Message::CaptureKey(key, modifiers)),
                _ => None,
            }),
        ])
    }

    /// The daemon calls this once per window, with that window's id:
    /// the HUD id renders the pill, everything else the app screens.
    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if Some(id) == self.hud_window {
            return hud::view(self.pill.as_ref());
        }
        let screen = match self.screen {
            Screen::Home => home::view(self),
            Screen::Settings => settings::view(self),
        };
        let base = widgets::canvas(screen);
        // Layer order: screen → model library → confirm-delete prompt →
        // message dialog (the last one wins on top).
        let layered: Element<'_, Message> = match &self.modal {
            Some(m) => stack![base, models::library(self, m)].into(),
            None => base,
        };
        let layered: Element<'_, Message> = match &self.confirm {
            Some(c) => stack![layered, models::confirm(c)].into(),
            None => layered,
        };
        match &self.dialog {
            Some(message) => stack![layered, widgets::dialog(message)].into(),
            None => layered,
        }
    }
}

/// The Rebind action per tier (§8 Q3): the portal binding dialog via
/// the daemon's control IPC (the daemon owns the portal session), or a
/// fresh gsettings write on GNOME ≤46.
fn rebind_hotkey(kind: HotkeyKind, spec: &str) -> Result<(), String> {
    match kind {
        HotkeyKind::Portal => asr24live_core::control::send(asr24live_core::Command::Rebind),
        HotkeyKind::Gsettings => {
            asr24live_wayland::hotkey::ensure_gsettings_binding(spec).map(|_| ())
        }
        HotkeyKind::X11 | HotkeyKind::Cli | HotkeyKind::Disabled => Err(
            "This desktop binds global keys in its own settings — add a \
             keybinding that runs `asr24live toggle`."
                .into(),
        ),
    }
}

/// The main window's settings — shared by boot and the tray's Open
/// (Wayland has no "hide a toplevel", so close-to-tray *destroys* the
/// window and Open re-opens it; see `CloseRequested`).
fn main_window_settings(screen: Screen, visible: bool) -> window::Settings {
    window::Settings {
        size: screen.size(),
        min_size: Some(Size::new(640.0, 400.0)),
        icon: theme::window_icon(),
        // The close button must not kill the app directly —
        // `CloseRequested` decides tray-vs-exit.
        exit_on_close_request: false,
        visible,
        ..Default::default()
    }
}

fn now_epoch() -> f64 {
    chrono::Local::now().timestamp() as f64
}

/// Entry point for the CLI: opens the app and returns the process exit
/// code. `hidden` starts with only the tray icon (login autostart).
pub fn run(hidden: bool) -> i32 {
    let fonts: Vec<std::borrow::Cow<'static, [u8]>> = theme::font_bytes()
        .into_iter()
        .map(|b| std::borrow::Cow::Owned(b.to_vec()))
        .collect();

    // A daemon (multi-window): the main screen window plus the HUD
    // overlay window, both opened in `Gui::boot`.
    let result = iced::daemon(move || Gui::boot(hidden), Gui::update, Gui::view)
        .title(|gui: &Gui, id: window::Id| {
            if Some(id) == gui.hud_window {
                hud::TITLE.to_string()
            } else {
                gui.screen.title().to_string()
            }
        })
        .settings(iced::Settings {
            fonts,
            default_font: theme::REG,
            ..Default::default()
        })
        // The application-wide clear colour must be transparent (the
        // HUD window needs it — iced's default white would paint a box
        // around the pill), so the main window paints its own canvas:
        // `widgets::canvas` covers every pixel with `#FFFFFF`.
        .style(|_, _| iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: Color::BLACK,
        })
        .subscription(Gui::subscription)
        .run();

    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("asr24live: {e}");
            1
        }
    }
}

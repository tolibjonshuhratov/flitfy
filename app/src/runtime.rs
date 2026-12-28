//! Connects the engine to the system and to the two windows.
use crate::platform;
use flitfy_core::config::{Action, Config, ACTIONS};
use flitfy_core::engine::{Contact, Engine, Event};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition};

/// Cmd+C is quicker than this, so ordinary shortcuts never flash the hint.
const HINT_DELAY: Duration = Duration::from_millis(180);
const HINT_LINGER: Duration = Duration::from_millis(120);
const HUD_LINGER: Duration = Duration::from_millis(1100);
const FRAME: Duration = Duration::from_millis(8);
/// Time in which the level covers most of the way to the finger. Hides the steps of the trackpad.
const EASE: f32 = 0.022;
/// The system needs this long to act on a key press.
const NUDGE_LAG: Duration = Duration::from_millis(80);

enum Msg {
    Engine(Event),
    /// Look again at what this computer supports.
    Probe,
}

static ENGINE: OnceLock<Mutex<Engine>> = OnceLock::new();
static SEND: OnceLock<Mutex<Sender<Msg>>> = OnceLock::new();
static SUPPORT: Mutex<Option<HashMap<Action, bool>>> = Mutex::new(None);

fn engine() -> MutexGuard<'static, Engine> {
    ENGINE.get().expect("started").lock().unwrap_or_else(|e| e.into_inner())
}

/// Every input event goes through here. Must stay quick: the system waits for the answer.
pub fn feed<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    let mut e = engine();
    let before = e.holding();
    let r = f(&mut e);
    let after = e.holding();
    let events = e.drain();
    if !events.is_empty() {
        // Sent while locked, so events of different threads keep their order.
        let tx = SEND.get().expect("started").lock().unwrap();
        for ev in events {
            let _ = tx.send(Msg::Engine(ev));
        }
    }
    drop(e);
    if before != after {
        platform::freeze(after);
    }
    r
}

/// True while nobody is in the middle of a slide.
pub fn idle() -> bool {
    !engine().armed()
}

pub fn config() -> Config {
    engine().config().clone()
}

pub fn probe() {
    let _ = SEND.get().expect("started").lock().unwrap().send(Msg::Probe);
}

#[derive(Serialize)]
pub struct Status {
    permission: bool,
    trackpad: bool,
    supported: Option<HashMap<Action, bool>>,
}

pub fn status() -> Status {
    Status {
        permission: platform::permission(),
        trackpad: platform::trackpad(),
        supported: SUPPORT.lock().unwrap().clone(),
    }
}

pub fn start(app: AppHandle, cfg: Config) {
    let (tx, rx) = channel();
    let _ = ENGINE.set(Mutex::new(Engine::new(cfg)));
    let _ = SEND.set(Mutex::new(tx));
    std::thread::spawn(move || Worker::new(app).run(rx));
    probe();
    platform::start();
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Ui {
    Armed { actions: Vec<Action> },
    Disarmed,
    Begin { action: Action, level: Option<f32> },
    Level { action: Action, level: f32 },
    Tab { next: bool },
    /// What the small window has to be: Flitfy's own indicator or the hint.
    Mode { hud: bool },
    End,
    Touch { contacts: Vec<Contact> },
    Recording { shortcut: flitfy_core::config::Shortcut },
    Recorded { shortcut: Option<flitfy_core::config::Shortcut> },
    Refused,
}

/// A level on its way to where the finger wants it.
struct Motion {
    action: Action,
    level: f32,
    target: f32,
    at: Instant,
    up: bool,
    nudged: Instant,
    /// Moved since the system last showed its indicator.
    fresh: bool,
    /// Set the exact level again after a nudge, which moves it by one step.
    settle: Option<Instant>,
    ended: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Window {
    Hidden,
    Hint,
    Hud,
}

/// Changing brightness can take tens of milliseconds, so it happens away from the input threads.
struct Worker {
    app: AppHandle,
    controls: platform::Controls,
    motion: Option<Motion>,
    /// The key press (route, step) that makes the system show its indicator, if any.
    /// Found out at the first slide.
    native: HashMap<Action, Option<(usize, f32)>>,
    /// What the small window has to change to, and when.
    due: Option<(Instant, Window)>,
    window: Window,
}

impl Worker {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            controls: platform::Controls::new(),
            motion: None,
            native: HashMap::new(),
            due: None,
            window: Window::Hidden,
        }
    }

    fn ui(&self, m: Ui) {
        let _ = self.app.emit("flitfy", m);
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            let now = Instant::now();
            let frame = self.motion.as_ref().filter(|m| m.busy()).map(|_| now + FRAME);
            let wake = [frame, self.due.map(|d| d.0)].into_iter().flatten().min();
            let first = match wake {
                Some(at) => rx.recv_timeout(at.saturating_duration_since(now)),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut batch = match first {
                Ok(m) => vec![m],
                Err(RecvTimeoutError::Timeout) => vec![],
                Err(RecvTimeoutError::Disconnected) => return,
            };
            batch.extend(rx.try_iter());
            self.handle(batch);
            self.advance();
            if let Some((at, w)) = self.due {
                if Instant::now() >= at {
                    self.due = None;
                    self.show(w);
                }
            }
        }
    }

    fn handle(&mut self, batch: Vec<Msg>) {
        let mut touch = None;
        for m in batch {
            let ev = match m {
                Msg::Engine(e) => e,
                Msg::Probe => {
                    let s = ACTIONS.iter().map(|a| (*a, *a == Action::Tabs || self.controls.get(*a).is_some())).collect();
                    *SUPPORT.lock().unwrap() = Some(s);
                    continue;
                }
            };
            match ev {
                Event::Armed(actions) => {
                    self.ui(Ui::Armed { actions });
                    if config().overlay.show {
                        self.due = Some((Instant::now() + HINT_DELAY, Window::Hint));
                    }
                }
                Event::Disarmed => {
                    self.ui(Ui::Disarmed);
                    match self.window {
                        Window::Hint => self.due = Some((Instant::now() + HINT_LINGER, Window::Hidden)),
                        // Not shown yet, so do not show it any more.
                        Window::Hidden => self.due = None,
                        Window::Hud => {}
                    }
                }
                Event::Begin(action) => {
                    self.finish();
                    let level = self.controls.get(action);
                    self.motion = level.map(|level| Motion::new(action, level));
                    self.ui(Ui::Begin { action, level });
                }
                Event::Slide(_) => {
                    platform::mask_modifier();
                    if let Some((at, Window::Hint)) = &mut self.due {
                        *at = Instant::now();
                    }
                }
                Event::Adjust(a, d) => {
                    if let Some(m) = self.motion.as_mut().filter(|m| m.action == a) {
                        if !m.busy() {
                            m.at = Instant::now();
                        }
                        m.target = (m.target + d).clamp(0.0, 1.0);
                        m.up = d > 0.0;
                        m.fresh = true;
                    }
                }
                Event::Tab { next } => {
                    self.controls.tab(next);
                    self.ui(Ui::Tab { next });
                }
                Event::End(_) => {
                    if let Some(m) = &mut self.motion {
                        m.ended = true;
                    }
                    self.ui(Ui::End);
                }
                Event::Recording(shortcut) => self.ui(Ui::Recording { shortcut }),
                Event::Recorded(shortcut) => self.ui(Ui::Recorded { shortcut }),
                Event::Refused => self.ui(Ui::Refused),
                Event::Touch(c) => touch = Some(c),
            }
        }
        if let Some(contacts) = touch {
            self.ui(Ui::Touch { contacts });
        }
    }

    /// One frame of the motion.
    fn advance(&mut self) {
        let Some(mut m) = self.motion.take() else { return };
        let now = Instant::now();
        if m.level != m.target {
            let part = 1.0 - (-(now - m.at).as_secs_f32() / EASE).exp();
            m.level += (m.target - m.level) * part;
            if (m.target - m.level).abs() < 0.002 {
                m.level = m.target;
            }
            m.at = now;
            m.settle = None;
            self.controls.set(m.action, m.level);
            self.ui(Ui::Level { action: m.action, level: m.level });
        } else if m.settle.is_some_and(|t| now >= t) {
            m.settle = None;
            self.controls.set(m.action, m.level);
        }
        let arrived = m.level == m.target;
        if m.fresh && (arrived || now - m.nudged >= platform::NUDGE_EVERY) {
            m.fresh = !arrived;
            self.indicate(&mut m, arrived);
        }
        if m.busy() || !m.ended {
            self.motion = Some(m);
        }
    }

    /// Shows how much it is now, with the system's own indicator wherever there is one.
    fn indicate(&mut self, m: &mut Motion, arrived: bool) {
        match self.native.get(&m.action).copied() {
            Some(Some((route, step))) => {
                if arrived {
                    // One step back first, so that the system's step ends at the right number.
                    let back = if m.up { m.level - step } else { m.level + step };
                    self.controls.set(m.action, back.clamp(0.0, 1.0));
                }
                self.controls.nudge(m.action, m.up, route);
                m.nudged = Instant::now();
                m.settle = Some(m.nudged + NUDGE_LAG);
                return;
            }
            Some(None) => {}
            None => {
                let found = self.find_route(m);
                m.nudged = Instant::now();
                m.settle = Some(m.nudged + NUDGE_LAG);
                if found {
                    return;
                }
            }
        }
        m.nudged = Instant::now();
        if !platform::OWN_HUD {
            self.controls.picture(m.action, m.level);
        // The hint shows the number too.
        } else if self.window != Window::Hint && !matches!(self.due, Some((_, Window::Hint))) {
            if self.window != Window::Hud {
                self.show(Window::Hud);
                self.ui(Ui::Level { action: m.action, level: m.level });
            }
            self.due = Some((m.nudged + HUD_LINGER, Window::Hidden));
        }
    }

    /// First slide of a function: which key press does this system react to?
    fn find_route(&mut self, m: &Motion) -> bool {
        // At the end of the range nothing would change, so the answer has to wait.
        if if m.up { m.level > 0.97 } else { m.level < 0.03 } {
            return self.controls.nudge(m.action, m.up, 0).is_some();
        }
        for route in 0.. {
            let before = self.controls.get(m.action);
            let Some(step) = self.controls.nudge(m.action, m.up, route) else { break };
            let works = (0..24).any(|_| {
                std::thread::sleep(Duration::from_millis(5));
                let now = self.controls.get(m.action);
                now.zip(before).is_some_and(|(a, b)| (a - b).abs() > 0.002)
            });
            if works {
                self.native.insert(m.action, Some((route, step)));
                return true;
            }
        }
        self.native.insert(m.action, None);
        false
    }

    /// Jumps to the end of a motion that another one replaces.
    fn finish(&mut self) {
        if let Some(m) = self.motion.take().filter(|m| m.busy()) {
            self.controls.set(m.action, m.target);
        }
    }

    fn show(&mut self, to: Window) {
        let Some(w) = self.app.get_webview_window("overlay") else { return };
        if to != Window::Hidden {
            self.ui(Ui::Mode { hud: to == Window::Hud });
            place(&self.app, &w, to);
        }
        self.window = to;
        platform::show_overlay(&w, to != Window::Hidden);
    }
}

impl Motion {
    fn new(action: Action, level: f32) -> Self {
        let now = Instant::now();
        Self {
            action,
            level,
            target: level,
            at: now,
            up: true,
            // The first movement shows the indicator at once.
            nudged: now.checked_sub(platform::NUDGE_EVERY).unwrap_or(now),
            fresh: false,
            settle: None,
            ended: false,
        }
    }
    fn busy(&self) -> bool {
        self.level != self.target || self.fresh || self.settle.is_some()
    }
}

/// Puts the small window in its place on the screen that has the pointer.
fn place(app: &AppHandle, w: &tauri::WebviewWindow, what: Window) {
    let o = config().overlay;
    let (width, height, position) = match what {
        Window::Hud => (250, 74, "bc"),
        _ => (o.size, o.size, o.position.as_str()),
    };
    let at = app.cursor_position().unwrap_or_default();
    let screen = app.monitor_from_point(at.x, at.y).ok().flatten().or_else(|| app.primary_monitor().ok().flatten());
    let Some(m) = screen else { return };
    let area = m.work_area();
    let k = m.scale_factor();
    let margin = if what == Window::Hud { 6.0 } else { 20.0 } * k;
    let part = |c: u8| match c {
        b't' | b'l' => 0.0,
        b'c' => 0.5,
        _ => 1.0,
    };
    let p = position.as_bytes();
    let x = area.position.x as f64 + margin + (area.size.width as f64 - width as f64 * k - 2.0 * margin) * part(p[1]);
    let y = area.position.y as f64 + margin + (area.size.height as f64 - height as f64 * k - 2.0 * margin) * part(p[0]);
    // Position first: on Windows the size depends on the screen the window is on.
    let _ = w.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    let _ = w.set_size(LogicalSize::new(width, height));
}

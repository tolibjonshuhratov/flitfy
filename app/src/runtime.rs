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
const EASE: f32 = 0.04;
/// The system acts on a key press within this time, or not at all.
const NUDGE_LAG: Duration = Duration::from_millis(200);
/// Pause between two key presses while the finger moves slowly.
const NUDGE_GAP: Duration = Duration::from_millis(16);
/// A level that stays the same for so long has arrived.
const STILL: Duration = Duration::from_millis(24);
/// Key presses without an effect, after which that way is given up.
const MISSES: u8 = 4;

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
    /// When the indicator was last asked for.
    nudged: Option<Instant>,
    /// A key press whose effect has not been seen yet. Nothing else may touch the level then:
    /// two hands on it at once would make it tremble.
    press: Option<Press>,
    /// There is something left to do.
    busy: bool,
    ended: bool,
}

struct Press {
    at: Instant,
    from: f32,
    /// How far the press moves the level; negative is down.
    by: f32,
    /// The latest level and since when. Some systems take several frames to get there.
    seen: (f32, Instant),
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
    misses: u8,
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
            misses: 0,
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
            let frame = self.motion.as_ref().filter(|m| m.busy).map(|_| now + FRAME);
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
                        if !m.busy {
                            m.at = Instant::now();
                        }
                        m.target = (m.target + d).clamp(0.0, 1.0);
                        m.busy = true;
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
        if m.busy {
            let now = Instant::now();
            if self.landed(&mut m, now) {
                let gap = m.target - m.level;
                if !self.native.contains_key(&m.action) && gap.abs() > 0.004 {
                    self.find_route(&mut m);
                }
                match self.native.get(&m.action).copied().flatten() {
                    Some((route, step)) => self.with_system(&mut m, now, route, step),
                    None => self.alone(&mut m, now),
                }
            }
        }
        if m.busy || !m.ended {
            self.motion = Some(m);
        }
    }

    /// Has the system acted on the last key press? Then its level is where we go on from.
    fn landed(&mut self, m: &mut Motion, now: Instant) -> bool {
        let Some(p) = &mut m.press else { return true };
        let level = self.controls.get(m.action).unwrap_or(p.from);
        let part = (level - p.from) / p.by;
        if level != p.seen.0 {
            p.seen = (level, now);
        }
        let done = part > 0.97 || part > 0.1 && now - p.seen.1 >= STILL;
        if !done && now - p.at < NUDGE_LAG {
            return false;
        }
        if part < 0.1 {
            self.misses += 1;
            if self.misses >= MISSES {
                self.native.insert(m.action, None);
            }
        } else {
            self.misses = 0;
        }
        m.press = None;
        m.at = now;
        if level != m.level {
            m.level = level;
            self.ui(Ui::Level { action: m.action, level });
        }
        true
    }

    /// The system's own keys do the last step of every movement, and so show its indicator with
    /// the right number. In between the level glides. It only ever moves towards the finger.
    fn with_system(&mut self, m: &mut Motion, now: Instant, route: usize, step: f32) {
        let gap = m.target - m.level;
        let way = gap.signum();
        let at_end = m.target <= 0.0 || m.target >= 1.0;
        // Also when it is at the end already: the person sees that it goes no further.
        let press = gap.abs() >= step - 0.0005 || at_end && (gap.abs() > 0.001 || m.nudged.is_none());
        if !press {
            // Less than a step is left. With large steps that is worth setting by hand.
            if step > 0.03 && gap != 0.0 {
                self.glide(m, now, m.target);
            } else {
                m.busy = false;
            }
            return;
        }
        let goal = m.target - way * step;
        let far = (goal - m.level) * way > 0.002;
        let since = m.nudged.map(|t| now - t);
        if far && since.is_some_and(|t| t < platform::NUDGE_EVERY) {
            self.glide(m, now, goal);
        } else if since.is_none_or(|t| t >= NUDGE_GAP) {
            let up = if gap == 0.0 { m.target >= 1.0 } else { gap > 0.0 };
            self.controls.nudge(m.action, up, route);
            m.nudged = Some(now);
            let by = gap.abs().min(step) * way;
            // At the very end nothing will change, so there is nothing to wait for.
            m.press = (gap.abs() > 0.001).then_some(Press { at: now, from: m.level, by, seen: (m.level, now) });
        }
    }

    /// No key of the system helps: set the level, and show an indicator ourselves.
    fn alone(&mut self, m: &mut Motion, now: Instant) {
        if m.level != m.target {
            self.glide(m, now, m.target);
        }
        let arrived = m.level == m.target;
        if arrived || m.nudged.is_none_or(|t| now - t >= platform::NUDGE_EVERY) {
            m.nudged = Some(now);
            self.indicate(m);
        }
        m.busy = !arrived;
    }

    fn glide(&mut self, m: &mut Motion, now: Instant, goal: f32) {
        let part = 1.0 - (-(now - m.at).as_secs_f32() / EASE).exp();
        m.level += (goal - m.level) * part;
        if (goal - m.level).abs() < 0.002 {
            m.level = goal;
        }
        m.at = now;
        self.controls.set(m.action, m.level);
        self.ui(Ui::Level { action: m.action, level: m.level });
    }

    /// Shows how much it is now where the system does not do it by itself.
    fn indicate(&mut self, m: &Motion) {
        if !platform::OWN_HUD {
            self.controls.picture(m.action, m.level);
        // The hint shows the number too.
        } else if self.window != Window::Hint && !matches!(self.due, Some((_, Window::Hint))) {
            if self.window != Window::Hud {
                self.show(Window::Hud);
                self.ui(Ui::Level { action: m.action, level: m.level });
            }
            self.due = Some((Instant::now() + HUD_LINGER, Window::Hidden));
        }
    }

    /// First slide of a function: which key press does this system react to?
    fn find_route(&mut self, m: &mut Motion) {
        let up = m.target > m.level;
        // Close to the end a press might change nothing, so the answer has to wait.
        if if up { m.level > 0.93 } else { m.level < 0.07 } {
            return;
        }
        let mut found = None;
        for route in 0.. {
            let Some(step) = self.controls.nudge(m.action, up, route) else { break };
            let works = (0..24).any(|_| {
                std::thread::sleep(Duration::from_millis(5));
                self.controls.get(m.action).is_some_and(|v| (v - m.level).abs() > step * 0.7)
            });
            if works {
                found = Some((route, step));
                break;
            }
        }
        self.misses = 0;
        self.native.insert(m.action, found);
        m.level = self.controls.get(m.action).unwrap_or(m.level);
        m.at = Instant::now();
        if found.is_some() {
            m.nudged = Some(m.at);
        }
    }

    /// Jumps to the end of a motion that another one replaces.
    fn finish(&mut self) {
        if let Some(m) = self.motion.take().filter(|m| m.busy) {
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
        Self { action, level, target: level, at: Instant::now(), nudged: None, press: None, busy: false, ended: false }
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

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
    Track { next: bool },
    End,
    Touch { contacts: Vec<Contact> },
    Recording { shortcut: flitfy_core::config::Shortcut },
    Recorded { shortcut: Option<flitfy_core::config::Shortcut> },
    Refused,
}

/// Changing brightness can take tens of milliseconds, so it happens away from the input threads.
struct Worker {
    app: AppHandle,
    controls: platform::Controls,
    level: Option<(Action, f32)>,
    /// When the hint has to appear or disappear.
    due: Option<(Instant, bool)>,
    shown: bool,
}

impl Worker {
    fn new(app: AppHandle) -> Self {
        Self { app, controls: platform::Controls::new(), level: None, due: None, shown: false }
    }

    fn ui(&self, m: Ui) {
        let _ = self.app.emit("flitfy", m);
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            let first = match self.due {
                Some((at, _)) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut batch = match first {
                Ok(m) => vec![m],
                Err(RecvTimeoutError::Timeout) => vec![],
                Err(RecvTimeoutError::Disconnected) => return,
            };
            batch.extend(rx.try_iter());
            self.handle(batch);
            if let Some((at, on)) = self.due {
                if Instant::now() >= at {
                    self.due = None;
                    self.show(on);
                }
            }
        }
    }

    fn handle(&mut self, batch: Vec<Msg>) {
        let mut change: Option<(Action, f32)> = None;
        let mut touch = None;
        for m in batch {
            let ev = match m {
                Msg::Engine(e) => e,
                Msg::Probe => {
                    let s = ACTIONS.iter().map(|a| (*a, *a == Action::Track || self.controls.get(*a).is_some())).collect();
                    *SUPPORT.lock().unwrap() = Some(s);
                    continue;
                }
            };
            // Small steps that piled up are applied as one.
            if let Event::Adjust(a, d) = ev {
                match &mut change {
                    Some((b, sum)) if *b == a => *sum += d,
                    _ => {
                        self.apply(change.take());
                        change = Some((a, d));
                    }
                }
                continue;
            }
            if let Event::Touch(c) = ev {
                touch = Some(c);
                continue;
            }
            self.apply(change.take());
            match ev {
                Event::Armed(actions) => {
                    self.ui(Ui::Armed { actions });
                    self.due = config().overlay.show.then(|| (Instant::now() + HINT_DELAY, true));
                }
                Event::Disarmed => {
                    self.ui(Ui::Disarmed);
                    self.due = self.shown.then(|| (Instant::now() + HINT_LINGER, false));
                }
                Event::Begin(action) => {
                    let level = self.controls.get(action);
                    self.level = level.map(|l| (action, l));
                    self.ui(Ui::Begin { action, level });
                }
                Event::Slide(_) => {
                    platform::mask_modifier();
                    if let Some((at, true)) = &mut self.due {
                        *at = Instant::now();
                    }
                }
                Event::Track { next } => {
                    self.controls.track(next);
                    self.ui(Ui::Track { next });
                }
                Event::End(_) => {
                    self.level = None;
                    self.ui(Ui::End);
                }
                Event::Recording(shortcut) => self.ui(Ui::Recording { shortcut }),
                Event::Recorded(shortcut) => self.ui(Ui::Recorded { shortcut }),
                Event::Refused => self.ui(Ui::Refused),
                Event::Adjust(..) | Event::Touch(_) => {}
            }
        }
        self.apply(change);
        if let Some(contacts) = touch {
            self.ui(Ui::Touch { contacts });
        }
    }

    fn apply(&mut self, change: Option<(Action, f32)>) {
        let (Some((a, d)), Some((b, level))) = (change, &mut self.level) else { return };
        if a != *b {
            return;
        }
        let now = (*level + d).clamp(0.0, 1.0);
        if now != *level {
            *level = now;
            self.controls.set(a, now);
        }
        self.ui(Ui::Level { action: a, level: now });
    }

    fn show(&mut self, on: bool) {
        let Some(w) = self.app.get_webview_window("overlay") else { return };
        if on {
            place(&self.app, &w);
        }
        self.shown = on;
        platform::show_overlay(&w, on);
    }
}

/// Puts the hint in its corner of the screen that has the pointer.
fn place(app: &AppHandle, w: &tauri::WebviewWindow) {
    let o = config().overlay;
    let at = app.cursor_position().unwrap_or_default();
    let screen = app.monitor_from_point(at.x, at.y).ok().flatten().or_else(|| app.primary_monitor().ok().flatten());
    let Some(m) = screen else { return };
    let area = m.work_area();
    let k = m.scale_factor();
    let (size, margin) = (o.size as f64 * k, 20.0 * k);
    let part = |c: u8| match c {
        b't' | b'l' => 0.0,
        b'c' => 0.5,
        _ => 1.0,
    };
    let p = o.position.as_bytes();
    let x = area.position.x as f64 + margin + (area.size.width as f64 - size - 2.0 * margin) * part(p[1]);
    let y = area.position.y as f64 + margin + (area.size.height as f64 - size - 2.0 * margin) * part(p[0]);
    // Position first: on Windows the size depends on the screen the window is on.
    let _ = w.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    let _ = w.set_size(LogicalSize::new(o.size, o.size));
}

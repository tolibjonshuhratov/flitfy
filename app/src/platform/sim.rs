//! Stand-in for development on Linux. Reads events from standard input:
//!   mods 2 | key KeyA 1 | touch 0.9 0.5 | lift | click 1
use crate::runtime::feed;
use flitfy_core::config::Action;
use flitfy_core::engine::{Contact, Mouse};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const OWN_HUD: bool = true;
const STEP: f32 = 1.0 / 64.0;
pub const NUDGE_EVERY: Duration = Duration::from_millis(160);

pub fn start() {
    std::thread::spawn(|| {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            let w: Vec<&str> = line.split_whitespace().collect();
            let n = |i: usize| w.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
            match w.first().copied() {
                Some("mods") => feed(|e| e.mods(n(1) as u8)),
                Some("key") => drop(feed(|e| e.key(w[1], n(2) > 0.0))),
                Some("touch") => feed(|e| e.touch(vec![Contact { id: 1, x: n(1), y: n(2) }])),
                Some("lift") => feed(|e| e.touch(vec![])),
                Some("click") => drop(feed(|e| e.mouse(if n(1) > 0.0 { Mouse::Down(0) } else { Mouse::Up(0) }))),
                _ => {}
            }
        }
    });
}

pub fn permission() -> bool {
    std::env::var_os("FLITFY_NO_PERMISSION").is_none()
}
pub fn ask_permission() {}
pub fn trackpad() -> bool {
    std::env::var_os("FLITFY_NO_TRACKPAD").is_none()
}
pub fn freeze(_: bool) {}
pub fn mask_modifier() {}
pub fn show_overlay(w: &tauri::WebviewWindow, on: bool) {
    let _ = if on { w.show() } else { w.hide() };
}

/// A key press on its way through the system: when it arrives, and what it changes.
type Press = (Instant, Action, f32);

pub struct Controls(HashMap<Action, f32>, Vec<Press>);
impl Controls {
    pub fn new() -> Self {
        Self([(Action::Volume, 0.4), (Action::Brightness, 0.6), (Action::Keyboard, 0.3)].into(), vec![])
    }
    fn arrive(&mut self) {
        let now = Instant::now();
        let (due, later) = self.1.drain(..).partition(|p| p.0 <= now);
        self.1 = later;
        let due: Vec<Press> = due;
        for (_, a, d) in due {
            let v = self.0.get_mut(&a).unwrap();
            *v = (*v + d).clamp(0.0, 1.0);
            println!("system shows {a:?} {v:.3}");
        }
    }
    pub fn get(&mut self, a: Action) -> Option<f32> {
        self.arrive();
        self.0.get(&a).copied()
    }
    pub fn set(&mut self, a: Action, v: f32) {
        self.arrive();
        self.0.insert(a, v);
        println!("{a:?} {v:.3}");
    }
    /// FLITFY_NATIVE=n plays a system that shows its own indicator on route n of 2,
    /// a little after the key press, as real systems do.
    pub fn nudge(&mut self, a: Action, up: bool, route: usize) -> Option<f32> {
        let native = std::env::var("FLITFY_NATIVE").ok()?;
        if route >= 2 {
            return None;
        }
        if native == route.to_string() {
            // FLITFY_FADE=n: the change comes in n parts, 8 ms apart.
            let n = std::env::var("FLITFY_FADE").ok().and_then(|n| n.parse().ok()).unwrap_or(1u32);
            for i in 0..n {
                let at = Instant::now() + Duration::from_millis(25 + 8 * i as u64);
                self.1.push((at, a, if up { STEP } else { -STEP } / n as f32));
            }
        }
        Some(STEP)
    }
    pub fn picture(&mut self, _: Action, _: f32) {}
    pub fn tab(&mut self, next: bool) {
        println!("tab next={next}");
    }
}

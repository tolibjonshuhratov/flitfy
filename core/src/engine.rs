//! Turns raw keys, touches and mouse events into volume, brightness… changes.
//!
//! The platform layer feeds events in. The boolean answers say whether to hide the
//! event from other apps, and `drain` returns what happened.

use crate::config::{Action, Axis, Config, Mode, Shortcut};
use crate::keys;
use serde::Serialize;
use std::time::{Duration, Instant};

/// Movement before a touch becomes a slide, as a share of the trackpad.
const DEAD_ZONE: f32 = 0.015;
/// Sideways movement that shows that the person is only moving the pointer.
const SIDE_LIMIT: f32 = 0.05;
/// Slide across the whole trackpad = this share of the full range.
const GAIN: f32 = 1.0;
/// A resting finger trembles by less than this.
const TREMBLE: f32 = 0.004;
/// Movement from one tab to the next.
const TAB_STEP: f32 = 0.09;
/// Pressing the shortcut while the pointer is moving must not grab the finger.
const STILL: Duration = Duration::from_millis(150);
const STALE: Duration = Duration::from_millis(1000);
/// Tap-to-click arrives a little after the finger is lifted.
const TAP_GUARD: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Contact {
    pub id: i32,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Move,
    Wheel,
    Down(u8),
    Up(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The shortcut is held; these functions are ready.
    Armed(Vec<Action>),
    Disarmed,
    /// A finger landed on a zone.
    Begin(Action),
    /// The first real movement of that finger.
    Slide(Action),
    Adjust(Action, f32),
    Tab { next: bool },
    End(Action),
    Touch(Vec<Contact>),
    Recording(Shortcut),
    /// None: cancelled with Esc.
    Recorded(Option<Shortcut>),
    /// The keys are needed for typing.
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Finger {
    Free,
    /// Belongs to the pointer until every finger is lifted.
    Ignored,
    /// Press mode: on a zone, not pressed yet.
    Hover { zone: usize, id: i32 },
    Held { zone: usize, id: i32, from: (f32, f32), last: f32, moved: bool },
}

pub struct Engine {
    cfg: Config,
    mods: u8,
    key: Option<String>,
    /// Keys whose press we hid, so that their release is hidden too.
    hidden_keys: Vec<String>,
    armed: Option<Shortcut>,
    blocked: bool,
    finger: Finger,
    contacts: Vec<Contact>,
    seen: Instant,
    moved_at: Option<Instant>,
    pressed: bool,
    hidden_buttons: u8,
    guard_until: Option<Instant>,
    recording: Option<Shortcut>,
    /// Report touches even when idle (the settings window is open).
    pub live: bool,
    out: Vec<Event>,
}

impl Engine {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            mods: 0,
            key: None,
            hidden_keys: vec![],
            armed: None,
            blocked: false,
            finger: Finger::Free,
            contacts: vec![],
            seen: Instant::now(),
            moved_at: None,
            pressed: false,
            hidden_buttons: 0,
            guard_until: None,
            recording: None,
            live: false,
            out: vec![],
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn set_config(&mut self, cfg: Config) {
        self.disarm();
        self.cfg = cfg;
        self.blocked = self.mods != 0;
    }

    pub fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.out)
    }

    /// True while a shortcut is held.
    pub fn armed(&self) -> bool {
        self.armed.is_some()
    }

    /// True while a slide is in progress: the pointer has to stay where it is.
    pub fn holding(&self) -> bool {
        matches!(self.finger, Finger::Held { .. })
    }

    pub fn record(&mut self, on: bool) {
        self.disarm();
        self.recording = on.then(Shortcut::default);
        self.blocked = self.mods != 0;
    }

    /// Forget everything that is held, for example after sleep or a locked screen.
    pub fn reset(&mut self) {
        self.disarm();
        self.mods = 0;
        self.key = None;
        self.hidden_keys.clear();
        self.blocked = false;
        self.contacts.clear();
        self.finger = Finger::Free;
        self.pressed = false;
        self.hidden_buttons = 0;
    }

    // ---- keyboard ----

    /// All modifiers held right now.
    pub fn mods(&mut self, mods: u8) {
        if mods == self.mods {
            return;
        }
        let released = self.mods & !mods != 0;
        self.mods = mods;
        if let Some(r) = &mut self.recording {
            if released && r.mods != 0 {
                self.finish_recording();
            } else {
                r.mods = mods;
                let r = r.clone();
                self.out.push(Event::Recording(r));
            }
            return;
        }
        self.refresh();
    }

    /// Any other key. True: hide it from other apps.
    pub fn key(&mut self, code: &str, down: bool) -> bool {
        if !down {
            let hidden = self.hidden_keys.iter().position(|k| k == code).map(|i| self.hidden_keys.remove(i));
            if self.key.as_deref() == Some(code) {
                self.key = None;
                self.refresh();
            }
            return hidden.is_some();
        }
        if let Some(r) = &mut self.recording {
            if code == "Escape" {
                self.recording = None;
                self.out.push(Event::Recorded(None));
            } else if keys::known(code) {
                r.mods = self.mods;
                r.key = Some(code.into());
                self.finish_recording();
            }
            self.hide_key(code);
            return true;
        }
        if self.key.as_deref() == Some(code) {
            return self.hidden_keys.iter().any(|k| k == code); // auto-repeat
        }
        if !self.cfg.enabled {
            return false;
        }
        let now = Shortcut { mods: self.mods, key: Some(code.into()) };
        if !self.blocked && self.uses(&now) {
            self.key = now.key;
            self.hide_key(code);
            self.refresh();
            return true;
        }
        // Cmd+C and friends: this is an ordinary shortcut, stay out of the way.
        if self.mods != 0 || self.armed.is_some() {
            self.blocked = true;
            self.disarm();
        }
        false
    }

    fn hide_key(&mut self, code: &str) {
        if !self.hidden_keys.iter().any(|k| k == code) {
            self.hidden_keys.push(code.into());
        }
    }

    fn finish_recording(&mut self) {
        let r = self.recording.take();
        self.blocked = self.mods != 0;
        self.out.push(match r.filter(|r| r.valid()) {
            Some(r) => Event::Recorded(Some(r)),
            None => Event::Refused,
        });
    }

    fn shortcut(&self, zone: usize) -> &Shortcut {
        self.cfg.zones[zone].shortcut.as_ref().unwrap_or(&self.cfg.shortcut)
    }

    fn uses(&self, s: &Shortcut) -> bool {
        (0..self.cfg.zones.len()).any(|i| self.cfg.zones[i].enabled && self.shortcut(i) == s)
    }

    fn refresh(&mut self) {
        if self.mods == 0 && self.key.is_none() {
            self.blocked = false;
        }
        let now = Shortcut { mods: self.mods, key: self.key.clone() };
        let on = self.cfg.enabled && !self.blocked && self.uses(&now);
        if on && self.armed.as_ref() == Some(&now) {
            return;
        }
        self.disarm();
        if !on {
            return;
        }
        let ready = (0..self.cfg.zones.len())
            .filter(|&i| self.cfg.zones[i].enabled && *self.shortcut(i) == now)
            .map(|i| self.cfg.zones[i].action)
            .collect();
        self.armed = Some(now);
        self.out.push(Event::Armed(ready));
        // A finger that already rests on the trackpad can start right away.
        if self.seen.elapsed() > STALE {
            self.contacts.clear();
        }
        self.finger = match self.contacts.is_empty() {
            true => Finger::Free,
            false if self.moved_at.is_some_and(|t| t.elapsed() < STILL) => Finger::Ignored,
            false => Finger::Free,
        };
        self.out.push(Event::Touch(self.contacts.clone()));
        self.track_finger();
    }

    fn disarm(&mut self) {
        self.release();
        if self.armed.take().is_some() {
            self.out.push(Event::Disarmed);
        }
    }

    // ---- trackpad ----

    /// Every finger on the trackpad right now.
    pub fn touch(&mut self, contacts: Vec<Contact>) {
        let moved = contacts.iter().any(|c| {
            self.contacts
                .iter()
                .any(|o| o.id == c.id && (o.x - c.x).abs() + (o.y - c.y).abs() > 0.002)
        });
        self.seen = Instant::now();
        if moved {
            self.moved_at = Some(self.seen);
        }
        let changed = contacts != self.contacts;
        self.contacts = contacts;
        if changed && (self.armed.is_some() || self.live) {
            self.out.push(Event::Touch(self.contacts.clone()));
        }
        self.track_finger();
    }

    fn zone_at(&self, x: f32, y: f32) -> Option<usize> {
        let held = self.armed.as_ref()?;
        (0..self.cfg.zones.len())
            .rev()
            .find(|&i| self.cfg.zones[i].enabled && self.shortcut(i) == held && self.cfg.zones[i].rect.contains(x, y))
    }

    fn track_finger(&mut self) {
        if self.contacts.is_empty() {
            self.release();
            self.finger = Finger::Free;
            return;
        }
        if self.armed.is_none() {
            return;
        }
        if self.finger == Finger::Free {
            let c = self.contacts[0];
            let zone = if self.contacts.len() == 1 { self.zone_at(c.x, c.y) } else { None };
            match (zone, self.cfg.mode) {
                (None, _) => self.finger = Finger::Ignored,
                (Some(zone), Mode::Press) if !self.pressed => self.finger = Finger::Hover { zone, id: c.id },
                (Some(zone), _) => self.hold(zone, c),
            }
            return;
        }
        match self.finger {
            Finger::Hover { id, .. } => match self.contacts.iter().find(|c| c.id == id).copied() {
                // The finger may wander before it presses.
                Some(c) if self.contacts.len() == 1 => {
                    if let Some(zone) = self.zone_at(c.x, c.y) {
                        self.finger = Finger::Hover { zone, id };
                    } else {
                        self.finger = Finger::Ignored;
                    }
                }
                _ => self.finger = Finger::Ignored,
            },
            Finger::Held { zone, id, from, last, moved } => {
                let c = self.contacts.iter().find(|c| c.id == id).copied();
                let (Some(c), true) = (c, moved || self.contacts.len() == 1) else {
                    self.release(); // lifted, or this is a two-finger scroll
                    self.finger = Finger::Ignored;
                    return;
                };
                self.slide(c, zone, id, from, last, moved);
            }
            _ => {}
        }
    }

    fn slide(&mut self, c: Contact, zone: usize, id: i32, from: (f32, f32), last: f32, moved: bool) {
        let z = &self.cfg.zones[zone];
        let (action, sign) = (z.action, if z.invert { -1.0 } else { 1.0 });
        // Up and right are positive.
        let (along, side) = match z.axis {
            Axis::Vertical => (from.1 - c.y, (c.x - from.0).abs()),
            Axis::Horizontal => (c.x - from.0, (c.y - from.1).abs()),
        };
        if !moved {
            if side > SIDE_LIMIT && side > along.abs() {
                self.release();
                self.finger = Finger::Ignored;
            } else if along.abs() > DEAD_ZONE {
                self.finger = Finger::Held { zone, id, from, last: along, moved: true };
                self.out.push(Event::Slide(action));
            }
            return;
        }
        let mut along = along;
        if action == Action::Tabs {
            // `last` stays at the latest step, so going back undoes it after the same distance.
            let step = TAB_STEP / self.cfg.sensitivity;
            let n = ((along - last) / step) as i32;
            for _ in 0..n.abs() {
                self.out.push(Event::Tab { next: n as f32 * sign > 0.0 });
            }
            along = last + n as f32 * step;
        } else {
            // The level follows as if pulled by a short string, so trembling never turns it back.
            along = last.clamp(along - TREMBLE, along + TREMBLE);
        }
        if action != Action::Tabs && along != last {
            self.out.push(Event::Adjust(action, (along - last) * GAIN * self.cfg.sensitivity * sign));
        }
        self.finger = Finger::Held { zone, id, from, last: along, moved };
    }

    fn hold(&mut self, zone: usize, c: Contact) {
        self.finger = Finger::Held { zone, id: c.id, from: (c.x, c.y), last: 0.0, moved: false };
        self.out.push(Event::Begin(self.cfg.zones[zone].action));
    }

    fn release(&mut self) {
        if let Finger::Held { zone, moved, .. } = self.finger {
            if moved {
                self.guard_until = Some(Instant::now() + TAP_GUARD);
            }
            self.out.push(Event::End(self.cfg.zones[zone].action));
            self.finger = Finger::Ignored;
        }
    }

    // ---- pointer ----

    /// True: hide the event, so the pointer stays still and nothing gets clicked.
    pub fn mouse(&mut self, m: Mouse) -> bool {
        match m {
            Mouse::Move | Mouse::Wheel => self.holding(),
            Mouse::Down(b) => {
                self.pressed = true;
                let hide = match self.finger {
                    Finger::Hover { zone, id } => {
                        if let Some(c) = self.contacts.iter().find(|c| c.id == id).copied() {
                            self.hold(zone, c);
                        }
                        true
                    }
                    Finger::Held { moved, .. } => moved,
                    _ => self.guard_until.is_some_and(|t| Instant::now() < t),
                };
                if hide {
                    self.hidden_buttons |= 1 << b;
                }
                hide
            }
            Mouse::Up(b) => {
                self.pressed = false;
                if self.cfg.mode == Mode::Press {
                    self.release();
                }
                let hidden = self.hidden_buttons & (1 << b) != 0;
                self.hidden_buttons &= !(1 << b);
                hidden
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::*;

    fn engine() -> Engine {
        Engine::new(Config { shortcut: Shortcut::mods(CMD), ..Config::default() })
    }
    fn at(x: f32, y: f32) -> Vec<Contact> {
        vec![Contact { id: 1, x, y }]
    }
    fn total(ev: &[Event], a: Action) -> f32 {
        ev.iter().map(|e| if let Event::Adjust(b, d) = e { if *b == a { *d } else { 0.0 } } else { 0.0 }).sum()
    }

    #[test]
    fn slide_up_on_the_right_raises_volume() {
        let mut e = engine();
        e.mods(CMD);
        for i in 0..=10 {
            e.touch(at(0.9, 0.7 - i as f32 * 0.05));
        }
        assert!(e.mouse(Mouse::Move), "pointer frozen");
        e.touch(vec![]);
        assert!(!e.mouse(Mouse::Move));
        let ev = e.drain();
        let v = total(&ev, Action::Volume);
        assert!(v > 0.4 && v < 0.5, "{v}");
        assert!(ev.contains(&Event::End(Action::Volume)));
    }

    #[test]
    fn trembling_finger_changes_nothing() {
        let mut e = engine();
        e.mods(CMD);
        for i in 0..=10 {
            e.touch(at(0.9, 0.7 - i as f32 * 0.02));
        }
        e.drain();
        for i in 0..40 {
            e.touch(at(0.9, 0.5 + if i % 2 == 0 { 0.003 } else { -0.003 }));
        }
        let ev = e.drain();
        assert!(ev.iter().all(|e| !matches!(e, Event::Adjust(_, d) if *d < 0.0)));
        assert!(total(&ev, Action::Volume) < 0.004);
    }

    #[test]
    fn nothing_without_the_shortcut() {
        let mut e = engine();
        e.touch(at(0.9, 0.7));
        e.touch(at(0.9, 0.2));
        assert!(!e.mouse(Mouse::Move));
        assert!(e.drain().is_empty());
    }

    #[test]
    fn extra_modifier_is_another_shortcut() {
        let mut e = engine();
        e.mods(CMD | SHIFT);
        assert!(e.drain().is_empty());
    }

    #[test]
    fn cmd_c_cancels_until_released() {
        let mut e = engine();
        e.mods(CMD);
        assert!(!e.key("KeyC", true), "Cmd+C reaches the app");
        e.key("KeyC", false);
        e.drain();
        e.touch(at(0.9, 0.7));
        e.touch(at(0.9, 0.2));
        assert!(e.drain().is_empty());
        e.touch(vec![]);
        e.mods(0);
        e.mods(CMD);
        assert!(matches!(e.drain()[0], Event::Armed(_)));
    }

    #[test]
    fn starts_outside_a_zone_belongs_to_the_pointer() {
        let mut e = engine();
        e.mods(CMD);
        e.touch(at(0.5, 0.5));
        e.touch(at(0.9, 0.5));
        e.touch(at(0.9, 0.2));
        assert!(!e.holding());
    }

    #[test]
    fn two_finger_scroll_is_left_alone() {
        let mut e = engine();
        e.mods(CMD);
        e.touch(at(0.9, 0.5));
        e.touch(vec![Contact { id: 1, x: 0.9, y: 0.5 }, Contact { id: 2, x: 0.7, y: 0.5 }]);
        e.touch(vec![Contact { id: 1, x: 0.9, y: 0.2 }, Contact { id: 2, x: 0.7, y: 0.2 }]);
        assert!(!e.mouse(Mouse::Wheel));
        assert_eq!(total(&e.drain(), Action::Volume), 0.0);
    }

    #[test]
    fn sideways_move_goes_back_to_the_pointer() {
        let mut e = engine();
        e.mods(CMD);
        e.touch(at(0.95, 0.4));
        e.touch(at(0.85, 0.4));
        assert!(!e.holding());
    }

    #[test]
    fn moving_pointer_is_not_grabbed() {
        let mut e = engine();
        e.touch(at(0.9, 0.5));
        e.touch(at(0.9, 0.45));
        e.mods(CMD);
        e.touch(at(0.9, 0.3));
        assert!(!e.holding());
    }

    #[test]
    fn plain_click_passes_but_click_after_slide_does_not() {
        let mut e = engine();
        e.mods(CMD);
        e.touch(at(0.9, 0.5));
        assert!(!e.mouse(Mouse::Down(0)) && !e.mouse(Mouse::Up(0)));
        e.touch(at(0.9, 0.3));
        e.touch(vec![]);
        assert!(e.mouse(Mouse::Down(0)) && e.mouse(Mouse::Up(0)));
    }

    #[test]
    fn press_mode_needs_a_press() {
        let mut e = engine();
        let c = Config { mode: Mode::Press, ..e.config().clone() };
        e.set_config(c);
        e.mods(CMD);
        e.touch(at(0.9, 0.6));
        e.touch(at(0.9, 0.5));
        assert_eq!(total(&e.drain(), Action::Volume), 0.0);
        assert!(e.mouse(Mouse::Down(0)));
        e.touch(at(0.9, 0.4));
        e.touch(at(0.9, 0.3));
        assert!(e.mouse(Mouse::Up(0)));
        assert!(total(&e.drain(), Action::Volume) > 0.08);
        e.touch(at(0.9, 0.1));
        assert_eq!(total(&e.drain(), Action::Volume), 0.0);
    }

    #[test]
    fn own_shortcut_per_function() {
        let mut e = engine();
        let mut c = e.config().clone();
        c.zones.iter_mut().find(|z| z.action == Action::Brightness).unwrap().shortcut =
            Some(Shortcut { mods: CTRL, key: Some("KeyB".into()) });
        e.set_config(c);
        e.mods(CMD);
        assert!(matches!(&e.drain()[0], Event::Armed(a) if !a.contains(&Action::Brightness) && a.len() == 3));
        e.mods(0);
        e.mods(CTRL);
        assert!(e.key("KeyB", true), "hidden from apps");
        assert!(e.key("KeyB", true), "repeat hidden too");
        e.touch(at(0.1, 0.5));
        e.touch(at(0.1, 0.55));
        e.touch(at(0.1, 0.65));
        assert!(total(&e.drain(), Action::Brightness) < -0.08);
        assert!(e.key("KeyB", false));
        assert!(!e.holding());
    }

    #[test]
    fn tabs_follow_the_finger_both_ways() {
        let mut e = engine();
        e.mods(CMD);
        for i in (0..=15).chain((0..15).rev()) {
            e.touch(at(0.3 + i as f32 * 0.02, 0.1));
        }
        let ev = e.drain();
        let count = |next| ev.iter().filter(|e| **e == Event::Tab { next }).count();
        assert_eq!((count(true), count(false)), (3, 3));
    }

    #[test]
    fn records_two_keys() {
        let mut e = engine();
        e.record(true);
        e.mods(CMD);
        e.mods(CMD | SHIFT);
        e.mods(SHIFT);
        assert_eq!(e.drain().last(), Some(&Event::Recorded(Some(Shortcut::mods(CMD | SHIFT)))));
        e.mods(0);
        e.record(true);
        assert!(e.key("KeyA", true));
        assert_eq!(e.drain().last(), Some(&Event::Refused), "a bare letter is refused");
        assert!(e.key("KeyA", false));
    }

    #[test]
    fn switched_off_does_nothing() {
        let mut e = engine();
        let c = Config { enabled: false, ..e.config().clone() };
        e.set_config(c);
        e.mods(CMD);
        assert!(!e.key("KeyC", true));
        assert!(e.drain().is_empty());
    }
}

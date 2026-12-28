use crate::keys;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Volume,
    Brightness,
    Keyboard,
    /// Next and previous tab. Took the place of "track" in 0.2.
    #[serde(alias = "track")]
    Tabs,
}

pub const ACTIONS: [Action; 4] = [Action::Brightness, Action::Volume, Action::Keyboard, Action::Tabs];

/// Part of the trackpad. 0..1 on both sides, origin at the top left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

fn mods_out<S: Serializer>(m: &u8, s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(keys::MODS.iter().filter(|k| m & k.0 != 0).map(|k| k.1))
}

fn mods_in<'d, D: Deserializer<'d>>(d: D) -> Result<u8, D::Error> {
    let names = Vec::<String>::deserialize(d)?;
    Ok(keys::MODS
        .iter()
        .filter(|k| names.iter().any(|n| n == k.1))
        .fold(0, |a, k| a | k.0))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    #[serde(serialize_with = "mods_out", deserialize_with = "mods_in")]
    pub mods: u8,
    #[serde(default)]
    pub key: Option<String>,
}

impl Shortcut {
    pub fn mods(mods: u8) -> Self {
        Self { mods, key: None }
    }
    /// A plain letter would make typing impossible, so it needs a modifier.
    pub fn valid(&self) -> bool {
        match &self.key {
            None => self.mods != 0,
            Some(k) => keys::known(k) && k != "Escape" && (keys::works_alone(k) || self.mods & !keys::SHIFT != 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub action: Action,
    pub enabled: bool,
    pub rect: Rect,
    pub axis: Axis,
    #[serde(default)]
    pub invert: bool,
    /// None: the common shortcut.
    #[serde(default)]
    pub shortcut: Option<Shortcut>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Slide with a light touch.
    Touch,
    /// Slide while the trackpad is pressed down.
    Press,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub show: bool,
    /// One of nine places, row then column: "tl", "tc", "tr", "cl", "cc", "cr", "bl", "bc", "br".
    pub position: String,
    pub size: u32,
}

impl Default for Overlay {
    fn default() -> Self {
        Self { show: true, position: "br".into(), size: 220 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub shortcut: Shortcut,
    pub mode: Mode,
    pub sensitivity: f32,
    pub zones: Vec<Zone>,
    pub overlay: Overlay,
    pub autostart: bool,
    pub auto_update: bool,
    pub lang: String,
}

pub fn default_shortcut() -> Shortcut {
    Shortcut::mods(if cfg!(target_os = "macos") { keys::CMD } else { keys::CTRL })
}

fn default_zone(action: Action) -> Zone {
    let (rect, axis) = match action {
        Action::Brightness => (Rect { x: 0.0, y: 0.0, w: 0.22, h: 0.76 }, Axis::Vertical),
        Action::Volume => (Rect { x: 0.78, y: 0.0, w: 0.22, h: 0.76 }, Axis::Vertical),
        Action::Keyboard => (Rect { x: 0.0, y: 0.78, w: 1.0, h: 0.22 }, Axis::Horizontal),
        Action::Tabs => (Rect { x: 0.24, y: 0.0, w: 0.52, h: 0.22 }, Axis::Horizontal),
    };
    Zone { action, enabled: true, rect, axis, invert: false, shortcut: None }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            shortcut: default_shortcut(),
            mode: Mode::Touch,
            sensitivity: 1.0,
            zones: ACTIONS.iter().map(|a| default_zone(*a)).collect(),
            overlay: Overlay::default(),
            autostart: true,
            auto_update: true,
            lang: "uz".into(),
        }
    }
}

fn num(v: f32, lo: f32, hi: f32, or: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { or }
}

impl Config {
    /// Repairs anything a hand-edited or older settings file could get wrong.
    pub fn sanitized(mut self) -> Self {
        if !self.shortcut.valid() {
            self.shortcut = default_shortcut();
        }
        self.sensitivity = num(self.sensitivity, 0.4, 2.5, 1.0);
        self.overlay.size = self.overlay.size.clamp(160, 340);
        let p = self.overlay.position.as_bytes();
        if p.len() != 2 || !b"tcb".contains(&p[0]) || !b"lcr".contains(&p[1]) {
            self.overlay.position = Overlay::default().position;
        }
        if self.lang != "en" {
            self.lang = "uz".into();
        }
        let old = std::mem::take(&mut self.zones);
        // One zone per function, kept in the file's order (later ones lie on top).
        for z in old {
            if !self.zones.iter().any(|o| o.action == z.action) {
                self.zones.push(z);
            }
        }
        for a in ACTIONS {
            if !self.zones.iter().any(|z| z.action == a) {
                self.zones.push(default_zone(a));
            }
        }
        for z in &mut self.zones {
            let r = &mut z.rect;
            r.w = num(r.w, 0.12, 1.0, 0.25);
            r.h = num(r.h, 0.12, 1.0, 0.25);
            r.x = num(r.x, 0.0, 1.0 - r.w, 0.0);
            r.y = num(r.y, 0.0, 1.0 - r.h, 0.0);
            if z.shortcut.as_ref().is_some_and(|s| !s.valid()) {
                z.shortcut = None;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let c = Config::default();
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&s).unwrap(), c);
        assert_eq!(c.clone().sanitized(), c);
    }

    #[test]
    fn repairs_bad_files() {
        let c: Config = serde_json::from_str(
            r#"{"sensitivity":99,"shortcut":{"mods":[],"key":"KeyA"},"overlay":{"position":"xx","size":5},
            "zones":[{"action":"volume","enabled":true,"axis":"vertical","rect":{"x":0.9,"y":-3,"w":0.5,"h":0.01}}]}"#,
        )
        .unwrap();
        let c = c.sanitized();
        assert_eq!(c.sensitivity, 2.5);
        assert_eq!(c.shortcut, default_shortcut());
        assert_eq!(c.overlay.position, "br");
        assert_eq!(c.zones.len(), 4);
        let r = c.zones[0].rect;
        assert!(r.x + r.w <= 1.0001 && r.y == 0.0 && r.h >= 0.12);
    }

    #[test]
    fn old_track_zone_becomes_tabs() {
        let c: Config = serde_json::from_str(
            r#"{"zones":[{"action":"track","enabled":false,"axis":"horizontal","rect":{"x":0.3,"y":0,"w":0.4,"h":0.2}}]}"#,
        )
        .unwrap();
        let c = c.sanitized();
        let z = c.zones.iter().find(|z| z.action == Action::Tabs).unwrap();
        assert!(!z.enabled && z.rect.x == 0.3 && c.auto_update);
    }

    #[test]
    fn shortcut_rules() {
        let k = |mods, key: &str| Shortcut { mods, key: Some(key.into()) };
        assert!(k(keys::CTRL, "KeyA").valid());
        assert!(k(0, "F6").valid());
        assert!(!k(0, "KeyA").valid());
        assert!(!k(keys::SHIFT, "KeyA").valid()); // capital A
        assert!(!Shortcut::default().valid());
    }
}

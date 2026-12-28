//! Key names. Modifiers are bits; other keys use the browser's `KeyboardEvent.code` names,
//! so settings, engine and UI all speak the same language.

pub const CMD: u8 = 1; // ⌘ on macOS, Win on Windows
pub const CTRL: u8 = 2;
pub const ALT: u8 = 4; // ⌥ on macOS
pub const SHIFT: u8 = 8;
pub const FN: u8 = 16; // macOS only

pub const MODS: [(u8, &str); 5] = [
    (FN, "fn"),
    (CTRL, "ctrl"),
    (ALT, "alt"),
    (SHIFT, "shift"),
    (CMD, "cmd"),
];

/// (code, macOS virtual key code, Windows virtual key)
const TABLE: &[(&str, u16, u16)] = &[
    ("KeyA", 0, 0x41), ("KeyB", 11, 0x42), ("KeyC", 8, 0x43), ("KeyD", 2, 0x44),
    ("KeyE", 14, 0x45), ("KeyF", 3, 0x46), ("KeyG", 5, 0x47), ("KeyH", 4, 0x48),
    ("KeyI", 34, 0x49), ("KeyJ", 38, 0x4A), ("KeyK", 40, 0x4B), ("KeyL", 37, 0x4C),
    ("KeyM", 46, 0x4D), ("KeyN", 45, 0x4E), ("KeyO", 31, 0x4F), ("KeyP", 35, 0x50),
    ("KeyQ", 12, 0x51), ("KeyR", 15, 0x52), ("KeyS", 1, 0x53), ("KeyT", 17, 0x54),
    ("KeyU", 32, 0x55), ("KeyV", 9, 0x56), ("KeyW", 13, 0x57), ("KeyX", 7, 0x58),
    ("KeyY", 16, 0x59), ("KeyZ", 6, 0x5A),
    ("Digit0", 29, 0x30), ("Digit1", 18, 0x31), ("Digit2", 19, 0x32), ("Digit3", 20, 0x33),
    ("Digit4", 21, 0x34), ("Digit5", 23, 0x35), ("Digit6", 22, 0x36), ("Digit7", 26, 0x37),
    ("Digit8", 28, 0x38), ("Digit9", 25, 0x39),
    ("Space", 49, 0x20), ("Tab", 48, 0x09), ("Enter", 36, 0x0D), ("Escape", 53, 0x1B),
    ("Backspace", 51, 0x08), ("Delete", 117, 0x2E), ("Backquote", 50, 0xC0),
    ("Minus", 27, 0xBD), ("Equal", 24, 0xBB), ("BracketLeft", 33, 0xDB),
    ("BracketRight", 30, 0xDD), ("Backslash", 42, 0xDC), ("Semicolon", 41, 0xBA),
    ("Quote", 39, 0xDE), ("Comma", 43, 0xBC), ("Period", 47, 0xBE), ("Slash", 44, 0xBF),
    ("ArrowLeft", 123, 0x25), ("ArrowRight", 124, 0x27), ("ArrowDown", 125, 0x28), ("ArrowUp", 126, 0x26),
    ("F1", 122, 0x70), ("F2", 120, 0x71), ("F3", 99, 0x72), ("F4", 118, 0x73),
    ("F5", 96, 0x74), ("F6", 97, 0x75), ("F7", 98, 0x76), ("F8", 100, 0x77),
    ("F9", 101, 0x78), ("F10", 109, 0x79), ("F11", 103, 0x7A), ("F12", 111, 0x7B),
    ("F13", 105, 0x7C), ("F14", 107, 0x7D), ("F15", 113, 0x7E), ("F16", 106, 0x7F),
];

pub const UNKNOWN: &str = "Unknown";

pub fn from_mac(code: u16) -> &'static str {
    TABLE.iter().find(|k| k.1 == code).map_or(UNKNOWN, |k| k.0)
}

pub fn from_win(vk: u16) -> &'static str {
    TABLE.iter().find(|k| k.2 == vk).map_or(UNKNOWN, |k| k.0)
}

pub fn known(name: &str) -> bool {
    TABLE.iter().any(|k| k.0 == name)
}

/// Keys that can be a shortcut by themselves, because nobody types text with them.
pub fn works_alone(name: &str) -> bool {
    name.len() >= 2 && name.starts_with('F') && name[1..].parse::<u8>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_are_unique() {
        for (i, a) in TABLE.iter().enumerate() {
            for b in &TABLE[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1 && a.2 != b.2, "{} / {}", a.0, b.0);
            }
        }
    }
    #[test]
    fn only_function_keys_work_alone() {
        assert!(works_alone("F1") && works_alone("F16"));
        assert!(!works_alone("KeyF") && !works_alone("Space"));
    }
}

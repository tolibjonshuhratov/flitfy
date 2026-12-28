//! What each system has to provide. Every module exports the same functions:
//!
//! - `start()`          begin watching keys, pointer and trackpad on its own threads
//! - `permission()`     may Flitfy see the keyboard?
//! - `ask_permission()` show the system's permission screen
//! - `trackpad()`       is a usable trackpad connected?
//! - `freeze(on)`       a slide began or ended
//! - `mask_modifier()`  stop the held key from opening a menu when it is released
//! - `show_overlay(window, on)` without taking keyboard focus from the current app
//! - `OWN_HUD`          may Flitfy show its own indicator where the system shows none?
//! - `NUDGE_EVERY`      pace of the key presses that `nudge` sends
//! - `Controls`         read and change volume, brightness and keyboard light;
//!   `nudge` presses the system's own key once, so that the system shows its indicator.
//!   There can be several ways (routes) to do so; it returns the size of the step, or None
//!   after the last route. `picture` asks for the system's indicator without a key.

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod imp;
#[cfg(windows)]
#[path = "win.rs"]
mod imp;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "sim.rs"]
mod imp;

pub use imp::*;

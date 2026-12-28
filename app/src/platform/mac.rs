//! macOS. Finger positions come from the private MultitouchSupport framework (the public
//! API only reports touches to the focused app); keys and pointer from an event tap.
#![allow(non_upper_case_globals)]
use crate::runtime::feed;
use flitfy_core::config::Action;
use flitfy_core::engine::{Contact, Mouse};
use flitfy_core::keys;
use objc2::encode::{Encoding, RefEncode};
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool};
use objc2::{class, msg_send, rc::autoreleasepool, sel};
use objc2_foundation::{NSPoint, NSString};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::panic::AssertUnwindSafe;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

type Ref = *const c_void;

/// On a Mac only the Mac's own indicator is shown.
pub const OWN_HUD: bool = false;
pub const NUDGE_EVERY: Duration = Duration::from_millis(160);

/// Marks the key presses that Flitfy sends itself.
const OURS: i64 = 0x0F11_7F1E;
const SOURCE_DATA: u32 = 42;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: Ref;
    static kCFBooleanTrue: Ref;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(r: Ref);
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> *mut c_void;
    fn CFDictionaryCreate(a: Ref, k: *const Ref, v: *const Ref, n: isize, kc: Ref, vc: Ref) -> Ref;
    fn CFMachPortCreateRunLoopSource(a: Ref, port: Ref, order: isize) -> Ref;
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopAddSource(l: Ref, s: Ref, mode: Ref);
    fn CFRunLoopRun();
}

type TapCallback = extern "C" fn(proxy: Ref, kind: u32, event: Ref, info: *mut c_void) -> Ref;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: Ref;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(o: Ref) -> u8;
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, cb: TapCallback, info: *mut c_void) -> Ref;
    fn CGEventTapEnable(tap: Ref, on: bool);
    fn CGEventGetFlags(e: Ref) -> u64;
    fn CGEventGetIntegerValueField(e: Ref, field: u32) -> i64;
    fn CGEventCreate(source: Ref) -> Ref;
    fn CGEventGetLocation(e: Ref) -> NSPoint;
    fn CGEventPost(tap: u32, e: Ref);
    fn CGEventCreateKeyboardEvent(source: Ref, code: u16, down: bool) -> Ref;
    fn CGEventSetFlags(e: Ref, flags: u64);
    fn CGEventSetIntegerValueField(e: Ref, field: u32, v: i64);
    fn CGWarpMouseCursorPosition(p: NSPoint) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(on: u32) -> i32;
    fn CGGetOnlineDisplayList(max: u32, ids: *mut u32, n: *mut u32) -> i32;
    fn CGDisplayIsBuiltin(id: u32) -> u32;
}

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectHasProperty(id: u32, a: *const Address) -> u8;
    fn AudioObjectGetPropertyData(id: u32, a: *const Address, qs: u32, q: Ref, size: *mut u32, data: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(id: u32, a: *const Address, qs: u32, q: Ref, size: u32, data: Ref) -> i32;
}

/// Looks a function up at run time, so a missing private framework only turns one feature off.
unsafe fn load(lib: &CStr, name: &CStr) -> Option<*mut c_void> {
    let h = libc::dlopen(lib.as_ptr(), libc::RTLD_LAZY);
    if h.is_null() {
        return None;
    }
    let f = libc::dlsym(h, name.as_ptr() as *const c_char);
    (!f.is_null()).then_some(f)
}

// ---- trackpad ----

#[repr(C)]
#[derive(Clone, Copy)]
struct MtTouch {
    frame: i32,
    timestamp: f64,
    id: i32,
    state: i32,
    finger: i32,
    hand: i32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    unknown1: i32,
    angle: f32,
    major: f32,
    minor: f32,
    absolute: [f32; 4],
    unknown2: [i32; 2],
    density: f32,
}
const _: () = assert!(std::mem::size_of::<MtTouch>() == 96);

type Dev = *mut c_void;
type FrameCallback = extern "C" fn(Dev, *const MtTouch, c_int, f64, c_int) -> c_int;

struct Mt {
    list: unsafe extern "C" fn() -> Ref,
    on_frame: unsafe extern "C" fn(Dev, FrameCallback),
    off_frame: unsafe extern "C" fn(Dev, FrameCallback),
    start: unsafe extern "C" fn(Dev, c_int) -> i32,
    stop: unsafe extern "C" fn(Dev) -> i32,
    family: unsafe extern "C" fn(Dev, *mut c_int) -> i32,
    device_id: unsafe extern "C" fn(Dev, *mut u64) -> i32,
}

fn mt() -> Option<&'static Mt> {
    static MT: OnceLock<Option<Mt>> = OnceLock::new();
    MT.get_or_init(|| unsafe {
        let lib = c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";
        // The signatures are the ones used by every MultitouchSupport header in circulation.
        Some(Mt {
            list: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> Ref>(load(lib, c"MTDeviceCreateList")?),
            on_frame: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Dev, FrameCallback)>(load(lib, c"MTRegisterContactFrameCallback")?),
            off_frame: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Dev, FrameCallback)>(load(lib, c"MTUnregisterContactFrameCallback")?),
            start: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Dev, c_int) -> i32>(load(lib, c"MTDeviceStart")?),
            stop: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Dev) -> i32>(load(lib, c"MTDeviceStop")?),
            family: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Dev, *mut c_int) -> i32>(load(lib, c"MTDeviceGetFamilyID")?),
            device_id: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Dev, *mut u64) -> i32>(load(lib, c"MTDeviceGetDeviceID")?),
        })
    })
    .as_ref()
}

static HAS_TRACKPAD: AtomicBool = AtomicBool::new(false);
/// The device whose fingers we follow, when several are connected.
static SOURCE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

extern "C" fn on_frame(dev: Dev, touches: *const MtTouch, n: c_int, _: f64, _: c_int) -> c_int {
    let touches = if n > 0 && !touches.is_null() {
        unsafe { std::slice::from_raw_parts(touches, n as usize) }
    } else {
        &[]
    };
    // 3 = landing, 4 = touching; the rest is hovering or leaving.
    let contacts: Vec<Contact> = touches
        .iter()
        .filter(|t| t.state == 3 || t.state == 4)
        .map(|t| Contact { id: t.id, x: t.x, y: 1.0 - t.y })
        .collect();
    let source = SOURCE.load(Relaxed);
    if source != dev {
        if contacts.is_empty() || !source.is_null() {
            return 0;
        }
        SOURCE.store(dev, Relaxed);
    }
    if contacts.is_empty() {
        SOURCE.store(null_mut(), Relaxed);
    }
    feed(|e| e.touch(contacts));
    0
}

fn watch_trackpads() {
    let Some(mt) = mt() else { return };
    let mut running: Vec<(u64, Dev)> = vec![];
    let (mut wall, mut mono) = (SystemTime::now(), Instant::now());
    loop {
        unsafe {
            let list = (mt.list)();
            let mut found = vec![];
            if !list.is_null() {
                for i in 0..CFArrayGetCount(list) {
                    let d = CFArrayGetValueAtIndex(list, i);
                    let (mut family, mut id) = (0, 0u64);
                    (mt.family)(d, &mut family);
                    (mt.device_id)(d, &mut id);
                    // 112 and 113 are Magic Mouse, whose surface is not a trackpad.
                    if family != 112 && family != 113 {
                        found.push((id, d));
                    }
                }
            }
            // Instant stands still during sleep, the wall clock does not.
            let slept = wall.elapsed().unwrap_or_default() > mono.elapsed() + Duration::from_secs(5);
            (wall, mono) = (SystemTime::now(), Instant::now());
            let same = found.len() == running.len() && found.iter().all(|f| running.iter().any(|r| r.0 == f.0));
            if slept || !same {
                for (_, d) in running.drain(..) {
                    (mt.off_frame)(d, on_frame);
                    (mt.stop)(d);
                }
                SOURCE.store(null_mut(), Relaxed);
                feed(|e| e.reset());
                for (_, d) in &found {
                    (mt.on_frame)(*d, on_frame);
                    (mt.start)(*d, 0);
                }
                running = found; // the list owns the devices, so it is kept alive on purpose
            } else if !list.is_null() {
                CFRelease(list);
            }
        }
        HAS_TRACKPAD.store(!running.is_empty(), Relaxed);
        std::thread::sleep(Duration::from_secs(3));
    }
}

pub fn trackpad() -> bool {
    HAS_TRACKPAD.load(Relaxed)
}

// ---- keyboard and pointer ----

static TAP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static HELD_AT: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static LAST_MODS: AtomicU64 = AtomicU64::new(0);

fn mods_of(flags: u64) -> u8 {
    [(0x100000, keys::CMD), (0x40000, keys::CTRL), (0x80000, keys::ALT), (0x20000, keys::SHIFT), (0x800000, keys::FN)]
        .iter()
        .filter(|m| flags & m.0 != 0)
        .fold(0, |a, m| a | m.1)
}

extern "C" fn on_event(_: Ref, kind: u32, event: Ref, _: *mut c_void) -> Ref {
    if matches!(kind, 10 | 11 | 12) && unsafe { CGEventGetIntegerValueField(event, SOURCE_DATA) } == OURS {
        return event;
    }
    let hide = unsafe {
        match kind {
            // macOS switches a tap off when it was slow once; switch it back on.
            0xFFFF_FFFE | 0xFFFF_FFFF => {
                CGEventTapEnable(TAP.load(Relaxed), true);
                false
            }
            12 => {
                let m = mods_of(CGEventGetFlags(event));
                LAST_MODS.store(m as u64, Relaxed);
                feed(|e| e.mods(m));
                false
            }
            10 | 11 => {
                // Arrow and function keys carry the fn flag by themselves, so keep what we knew about it.
                let fun = LAST_MODS.load(Relaxed) as u8 & keys::FN;
                let m = mods_of(CGEventGetFlags(event)) & !keys::FN | fun;
                let code = keys::from_mac(CGEventGetIntegerValueField(event, 9) as u16);
                feed(|e| {
                    e.mods(m);
                    e.key(code, kind == 10)
                })
            }
            5 | 6 | 7 | 27 => {
                let hide = feed(|e| e.mouse(Mouse::Move));
                if hide {
                    if let Some((x, y)) = *HELD_AT.lock().unwrap() {
                        CGWarpMouseCursorPosition(NSPoint { x, y });
                    }
                }
                hide
            }
            22 => feed(|e| e.mouse(Mouse::Wheel)),
            1 | 3 | 25 => feed(|e| e.mouse(Mouse::Down(button(kind)))),
            2 | 4 | 26 => feed(|e| e.mouse(Mouse::Up(button(kind)))),
            _ => false,
        }
    };
    if hide { null() } else { event }
}

fn button(kind: u32) -> u8 {
    match kind {
        1 | 2 => 0,
        3 | 4 => 1,
        _ => 2,
    }
}

fn watch_events() {
    let mask = [1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 22, 25, 26, 27].iter().fold(0u64, |m, k| m | 1 << k);
    loop {
        if permission() {
            unsafe {
                let tap = CGEventTapCreate(1, 0, 0, mask, on_event, null_mut());
                if !tap.is_null() {
                    TAP.store(tap as *mut c_void, Relaxed);
                    let source = CFMachPortCreateRunLoopSource(null(), tap, 0);
                    CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
                    CGEventTapEnable(tap, true);
                    CFRunLoopRun();
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1)); // waiting for the permission
    }
}

pub fn start() {
    std::thread::spawn(watch_trackpads);
    std::thread::spawn(watch_events);
}

pub fn permission() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn ask_permission() {
    unsafe {
        let (k, v) = (kAXTrustedCheckOptionPrompt, kCFBooleanTrue);
        let o = CFDictionaryCreate(
            null(),
            &k,
            &v,
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        AXIsProcessTrustedWithOptions(o); // also adds Flitfy to the list
        CFRelease(o);
    }
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

pub fn freeze(on: bool) {
    unsafe {
        if on {
            let e = CGEventCreate(null());
            if !e.is_null() {
                let p = CGEventGetLocation(e);
                *HELD_AT.lock().unwrap() = Some((p.x, p.y));
                CFRelease(e);
            }
            CGAssociateMouseAndMouseCursorPosition(0);
        } else {
            *HELD_AT.lock().unwrap() = None;
            CGAssociateMouseAndMouseCursorPosition(1);
        }
    }
}

pub fn mask_modifier() {}

pub fn show_overlay(w: &tauri::WebviewWindow, on: bool) {
    let win = w.clone();
    let _ = w.run_on_main_thread(move || {
        let Ok(ns) = win.ns_window() else { return };
        let ns = ns as *mut AnyObject;
        unsafe {
            if on {
                // Every Space, not moved by Exposé, and above full-screen apps.
                let behavior: usize = 1 | 1 << 4 | 1 << 8;
                let _: () = msg_send![ns, setCollectionBehavior: behavior];
                let _: () = msg_send![ns, setLevel: 1000isize];
                let _: () = msg_send![ns, orderFrontRegardless];
            } else {
                let _: () = msg_send![ns, orderOut: null::<AnyObject>()];
            }
        }
    });
}

// ---- controls ----

const fn four(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

unsafe fn audio_get<T: Default>(id: u32, selector: u32, scope: u32, element: u32) -> Option<T> {
    let a = Address { selector, scope, element };
    if AudioObjectHasProperty(id, &a) == 0 {
        return None;
    }
    let (mut v, mut size) = (T::default(), std::mem::size_of::<T>() as u32);
    (AudioObjectGetPropertyData(id, &a, 0, null(), &mut size, &mut v as *mut T as *mut c_void) == 0).then_some(v)
}

unsafe fn audio_set<T>(id: u32, selector: u32, scope: u32, element: u32, v: T) -> bool {
    let a = Address { selector, scope, element };
    AudioObjectHasProperty(id, &a) != 0
        && AudioObjectSetPropertyData(id, &a, 0, null(), std::mem::size_of::<T>() as u32, &v as *const T as Ref) == 0
}

const OUT: u32 = four(b"outp");
const MAIN_VOLUME: u32 = four(b"vmvc");
const CHANNEL_VOLUME: u32 = four(b"volm");
const MUTE: u32 = four(b"mute");

unsafe fn speaker() -> Option<u32> {
    audio_get::<u32>(1, four(b"dOut"), four(b"glob"), 0).filter(|d| *d != 0)
}

#[repr(C)]
struct CgEvent(c_void);
unsafe impl RefEncode for CgEvent {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

type GetBrightness = unsafe extern "C" fn(u32, *mut f32) -> i32;
type SetBrightness = unsafe extern "C" fn(u32, f32) -> i32;

pub struct Controls {
    display: Option<(GetBrightness, SetBrightness)>,
    /// A CoreBrightness `KeyboardBrightnessClient`, owned for the life of the app.
    keyboard: *mut AnyObject,
    /// See `indicator_service`; made when first needed.
    osd: *mut AnyObject,
}

impl Controls {
    pub fn new() -> Self {
        unsafe {
            let lib = c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";
            let display = load(lib, c"DisplayServicesGetBrightness")
                .zip(load(lib, c"DisplayServicesSetBrightness"))
                .map(|(g, s)| (std::mem::transmute::<*mut c_void, GetBrightness>(g), std::mem::transmute::<*mut c_void, SetBrightness>(s)));
            libc::dlopen(c"/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness".as_ptr(), libc::RTLD_LAZY);
            let keyboard = match AnyClass::get(c"KeyboardBrightnessClient") {
                Some(c) => msg_send![c, new],
                None => null_mut(),
            };
            Self { display, keyboard, osd: null_mut() }
        }
    }

    fn screen() -> Option<u32> {
        let (mut ids, mut n) = ([0u32; 16], 0);
        unsafe {
            CGGetOnlineDisplayList(16, ids.as_mut_ptr(), &mut n);
            ids[..n as usize].iter().copied().find(|d| CGDisplayIsBuiltin(*d) != 0)
        }
    }

    unsafe fn keyboard_id(&self) -> Option<u64> {
        if self.keyboard.is_null() {
            return None;
        }
        let can: Bool = msg_send![self.keyboard, respondsToSelector: sel!(copyKeyboardBacklightIDs)];
        if !can.as_bool() {
            return Some(1);
        }
        let ids: *mut AnyObject = msg_send![self.keyboard, copyKeyboardBacklightIDs];
        if ids.is_null() {
            return None;
        }
        let first: *mut AnyObject = msg_send![ids, firstObject];
        let id = if first.is_null() { None } else { Some(msg_send![first, unsignedLongLongValue]) };
        let _: () = msg_send![ids, release];
        id
    }

    pub fn get(&mut self, a: Action) -> Option<f32> {
        autoreleasepool(|_| unsafe {
            match a {
                Action::Volume => {
                    let d = speaker()?;
                    if audio_get::<u32>(d, MUTE, OUT, 0) == Some(1) {
                        return Some(0.0);
                    }
                    audio_get(d, MAIN_VOLUME, OUT, 0).or_else(|| audio_get(d, CHANNEL_VOLUME, OUT, 1))
                }
                Action::Brightness => {
                    let (mut v, id) = (0.0, Self::screen()?);
                    ((self.display?.0)(id, &mut v) == 0).then_some(v)
                }
                Action::Keyboard => {
                    let id = self.keyboard_id()?;
                    Some(msg_send![self.keyboard, brightnessForKeyboard: id])
                }
                Action::Tabs => None,
            }
        })
    }

    pub fn set(&mut self, a: Action, v: f32) {
        autoreleasepool(|_| unsafe {
            match a {
                Action::Volume => {
                    let Some(d) = speaker() else { return };
                    audio_set(d, MUTE, OUT, 0, (v < 0.005) as u32);
                    if !audio_set(d, MAIN_VOLUME, OUT, 0, v) {
                        audio_set(d, CHANNEL_VOLUME, OUT, 1, v);
                        audio_set(d, CHANNEL_VOLUME, OUT, 2, v);
                    }
                }
                Action::Brightness => {
                    if let (Some(id), Some((_, set))) = (Self::screen(), self.display) {
                        set(id, v);
                    }
                }
                Action::Keyboard => {
                    if let Some(id) = self.keyboard_id() {
                        let _: Bool = msg_send![self.keyboard, setBrightness: v, forKeyboard: id];
                    }
                }
                Action::Tabs => {}
            }
        })
    }

    /// Shift and Option make the system move by a quarter of a step.
    pub fn nudge(&mut self, a: Action, up: bool, route: usize) -> Option<f32> {
        const FINE: u64 = 0x20000 | 0x80000;
        const QUARTER: f32 = 1.0 / 64.0;
        const WHOLE: f32 = 1.0 / 16.0;
        let pick = |a, b| if up { a } else { b };
        unsafe {
            match (a, route) {
                (Action::Volume, 0) => media_key(pick(0, 1), FINE),
                (Action::Volume, 1) => media_key(pick(0, 1), 0),
                // The key codes of the brightness keys; some systems want the media key instead.
                (Action::Brightness, 0) => key(pick(144, 145) as u16, FINE),
                (Action::Brightness, 1) => key(pick(144, 145) as u16, 0),
                (Action::Brightness, 2) => media_key(pick(2, 3), FINE),
                (Action::Keyboard, 0) => media_key(pick(21, 22), FINE),
                (Action::Keyboard, 1) => media_key(pick(21, 22), 0),
                _ => return None,
            }
        }
        Some(if matches!(a, Action::Brightness) && route == 2 || route == 0 { QUARTER } else { WHOLE })
    }

    /// The large picture of the system's indicator service, for when no key press works.
    pub fn picture(&mut self, a: Action, level: f32) {
        let image: i64 = match a {
            Action::Brightness => 1,
            Action::Volume if level < 0.005 => 4,
            Action::Volume => 3,
            Action::Keyboard => 11,
            Action::Tabs => return,
        };
        let Some(screen) = Self::screen() else { return };
        if self.osd.is_null() {
            self.osd = unsafe { indicator_service() };
        }
        let osd = AssertUnwindSafe(self.osd);
        if osd.is_null() {
            return;
        }
        let _ = autoreleasepool(|_| {
            objc2::exception::catch(|| unsafe {
                let osd = *osd;
                let _: () = msg_send![
                    osd,
                    showImage: image,
                    onDisplayID: screen,
                    priority: 500u32,
                    msecUntilFade: 1000u32,
                    filledChiclets: (level * 100.0).round() as u32,
                    totalChiclets: 100u32,
                    locked: Bool::NO
                ];
            })
        });
    }

    /// Ctrl+Tab, with Shift to go back.
    pub fn tab(&mut self, next: bool) {
        unsafe { key(48, if next { 0x40000 } else { 0x40000 | 0x20000 }) }
    }
}

/// A proxy of OSDUIHelper, which draws the indicator. Owned for the life of the app.
unsafe fn indicator_service() -> *mut AnyObject {
    libc::dlopen(c"/System/Library/PrivateFrameworks/OSD.framework/OSD".as_ptr(), libc::RTLD_LAZY);
    let made = autoreleasepool(|_| {
        objc2::exception::catch(|| {
            let service: *mut AnyObject = match AnyProtocol::get(c"OSDUIHelperProtocol") {
                Some(p) => {
                    let name = NSString::from_str("com.apple.OSDUIHelper");
                    let c: *mut AnyObject = msg_send![class!(NSXPCConnection), alloc];
                    let c: *mut AnyObject = msg_send![c, initWithMachServiceName: &*name, options: 0usize];
                    let i: *mut AnyObject = msg_send![class!(NSXPCInterface), interfaceWithProtocol: p];
                    let _: () = msg_send![c, setRemoteObjectInterface: i];
                    let _: () = msg_send![c, resume];
                    msg_send![c, remoteObjectProxy]
                }
                None => match AnyClass::get(c"OSDManager") {
                    Some(c) => msg_send![c, sharedManager],
                    None => null_mut(),
                },
            };
            if !service.is_null() {
                let _: *mut AnyObject = msg_send![service, retain];
            }
            service
        })
    });
    made.unwrap_or(null_mut())
}

unsafe fn key(code: u16, flags: u64) {
    for down in [true, false] {
        let e = CGEventCreateKeyboardEvent(null(), code, down);
        if !e.is_null() {
            CGEventSetFlags(e, flags);
            CGEventSetIntegerValueField(e, SOURCE_DATA, OURS);
            CGEventPost(0, e);
            CFRelease(e);
        }
    }
}

unsafe fn media_key(key: isize, flags: u64) {
    autoreleasepool(|_| {
        for state in [0xAisize, 0xB] {
            let e: *mut AnyObject = msg_send![
                class!(NSEvent),
                otherEventWithType: 14usize,
                location: NSPoint { x: 0.0, y: 0.0 },
                modifierFlags: (state << 8) as usize | flags as usize,
                timestamp: 0f64,
                windowNumber: 0isize,
                context: null::<AnyObject>(),
                subtype: 8i16,
                data1: key << 16 | state << 8,
                data2: -1isize
            ];
            if !e.is_null() {
                let cg: *mut CgEvent = msg_send![e, CGEvent];
                CGEventPost(0, cg as Ref);
            }
        }
    })
}

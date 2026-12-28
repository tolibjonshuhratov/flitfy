//! Windows. Finger positions come from the precision touchpad's raw HID reports, which are
//! delivered in the background too; keys and pointer from low-level hooks.
use crate::runtime::feed;
use flitfy_core::config::Action;
use flitfy_core::engine::{Contact, Mouse};
use flitfy_core::keys;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const OWN_HUD: bool = true;
pub const NUDGE_EVERY: Duration = Duration::from_millis(500);

const DIGITIZER: u16 = 0x0D;
const TOUCHPAD: u16 = 0x05;
const TIP: u16 = 0x42;
const CONTACT_ID: u16 = 0x51;
const CONTACT_COUNT: u16 = 0x54;
/// Marks the key presses that Flitfy sends itself.
const OURS: usize = 0x0F11_7F1E;

// ---- trackpad ----

static HAS_TRACKPAD: AtomicBool = AtomicBool::new(false);

struct Pad {
    preparsed: Vec<u64>, // u64 keeps the opaque data aligned
    /// One per finger that fits in a report: collection, range of x, range of y.
    slots: Vec<(u16, (i32, i32), (i32, i32))>,
    /// Fingers of the current frame, which may be spread over several reports.
    frame: Vec<(Contact, bool)>,
    expected: usize,
}

unsafe fn open_pad(dev: HANDLE) -> Option<Pad> {
    let mut size = 0;
    GetRawInputDeviceInfoW(Some(dev), RIDI_PREPARSEDDATA, None, &mut size);
    if size == 0 {
        return None;
    }
    let mut preparsed = vec![0u64; size as usize / 8 + 1];
    let n = GetRawInputDeviceInfoW(Some(dev), RIDI_PREPARSEDDATA, Some(preparsed.as_mut_ptr() as *mut c_void), &mut size);
    if n == u32::MAX {
        return None;
    }
    let pp = PHIDP_PREPARSED_DATA(preparsed.as_ptr() as isize);
    let mut caps = HIDP_CAPS::default();
    if HidP_GetCaps(pp, &mut caps) != HIDP_STATUS_SUCCESS {
        return None;
    }
    let mut len = caps.NumberInputValueCaps;
    let mut values = vec![HIDP_VALUE_CAPS::default(); len as usize];
    if HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut len, pp) != HIDP_STATUS_SUCCESS {
        return None;
    }
    let range = |collection: u16, usage: u16| {
        values[..len as usize]
            .iter()
            .find(|v| {
                let u = if v.IsRange { v.Anonymous.Range.UsageMin } else { v.Anonymous.NotRange.Usage };
                v.UsagePage == 1 && v.LinkCollection == collection && u == usage
            })
            .map(|v| (v.LogicalMin, v.LogicalMax))
            .filter(|r| r.1 > r.0)
    };
    let mut collections: Vec<u16> = values[..len as usize].iter().map(|v| v.LinkCollection).collect();
    collections.sort();
    collections.dedup();
    let slots = collections.into_iter().filter_map(|c| Some((c, range(c, 0x30)?, range(c, 0x31)?))).collect::<Vec<_>>();
    (!slots.is_empty()).then_some(Pad { preparsed, slots, frame: vec![], expected: 0 })
}

impl Pad {
    unsafe fn value(&self, page: u16, collection: u16, usage: u16, report: &[u8]) -> Option<u32> {
        let pp = PHIDP_PREPARSED_DATA(self.preparsed.as_ptr() as isize);
        let mut v = 0;
        (HidP_GetUsageValue(HidP_Input, page, Some(collection), usage, &mut v, pp, report) == HIDP_STATUS_SUCCESS).then_some(v)
    }

    unsafe fn touching(&self, collection: u16, report: &mut [u8]) -> bool {
        let pp = PHIDP_PREPARSED_DATA(self.preparsed.as_ptr() as isize);
        let (mut on, mut n) = ([0u16; 16], 16);
        HidP_GetUsages(HidP_Input, DIGITIZER, Some(collection), on.as_mut_ptr(), &mut n, pp, report) == HIDP_STATUS_SUCCESS
            && on[..n as usize].contains(&TIP)
    }

    /// Returns the fingers once a frame is complete.
    unsafe fn report(&mut self, report: &mut [u8]) -> Option<Vec<Contact>> {
        // The first report of a frame has the count, the following ones say 0.
        let count = self.value(DIGITIZER, 0, CONTACT_COUNT, report)? as usize;
        if count > 0 {
            self.expected = count;
            self.frame.clear();
        }
        for i in 0..self.slots.len() {
            if self.frame.len() >= self.expected {
                break;
            }
            let (c, xr, yr) = self.slots[i];
            let id = self.value(DIGITIZER, c, CONTACT_ID, report)?;
            let x = self.value(1, c, 0x30, report)? as i32;
            let y = self.value(1, c, 0x31, report)? as i32;
            let part = |v: i32, r: (i32, i32)| ((v - r.0) as f32 / (r.1 - r.0) as f32).clamp(0.0, 1.0);
            let touching = self.touching(c, report);
            self.frame.push((Contact { id: id as i32, x: part(x, xr), y: part(y, yr) }, touching));
        }
        if self.expected == 0 || self.frame.len() < self.expected {
            return None;
        }
        self.expected = 0;
        Some(self.frame.drain(..).filter(|f| f.1).map(|f| f.0).collect())
    }
}

thread_local! {
    static PADS: RefCell<HashMap<isize, Option<Pad>>> = RefCell::new(HashMap::new());
}

unsafe fn on_input(l: LPARAM) {
    let input = HRAWINPUT(l.0 as *mut c_void);
    let head = size_of::<RAWINPUTHEADER>() as u32;
    let mut size = 0;
    GetRawInputData(input, RID_INPUT, None, &mut size, head);
    if (size as usize) < size_of::<RAWINPUTHEADER>() + 8 {
        return;
    }
    let mut buf = vec![0u64; size as usize / 8 + 1];
    if GetRawInputData(input, RID_INPUT, Some(buf.as_mut_ptr() as *mut c_void), &mut size, head) == u32::MAX {
        return;
    }
    let raw = buf.as_mut_ptr() as *mut RAWINPUT;
    if (*raw).header.dwType != RIM_TYPEHID.0 {
        return;
    }
    let (each, count) = ((*raw).data.hid.dwSizeHid as usize, (*raw).data.hid.dwCount as usize);
    let data = &raw mut (*raw).data.hid.bRawData as *mut u8;
    let start = data as usize - buf.as_ptr() as usize;
    if each == 0 || start + each * count > buf.len() * 8 {
        return;
    }
    let dev = (*raw).header.hDevice;
    let frames: Vec<_> = PADS.with_borrow_mut(|pads| {
        let Some(pad) = pads.entry(dev.0 as isize).or_insert_with(|| open_pad(dev)) else { return vec![] };
        std::slice::from_raw_parts_mut(data, each * count).chunks_mut(each).filter_map(|r| pad.report(r)).collect()
    });
    for f in frames {
        feed(|e| e.touch(f));
    }
}

unsafe fn find_trackpad() -> bool {
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut n = 0;
    GetRawInputDeviceList(None, &mut n, size);
    let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize + 4];
    n = list.len() as u32;
    let got = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, size);
    if got == u32::MAX {
        return false;
    }
    list[..got as usize].iter().filter(|d| d.dwType == RIM_TYPEHID).any(|d| {
        let mut info = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
        let mut size = info.cbSize;
        let n = GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some(&raw mut info as *mut c_void), &mut size);
        n != u32::MAX && info.Anonymous.hid.usUsagePage == DIGITIZER && info.Anonymous.hid.usUsage == TOUCHPAD
    })
}

pub fn trackpad() -> bool {
    HAS_TRACKPAD.load(Relaxed)
}

// ---- keyboard and pointer ----

/// Left and right modifiers are separate bits here, so releasing one keeps the other.
static DOWN: AtomicU8 = AtomicU8::new(0);
const MOD_KEYS: [(u16, u8); 8] = [
    (0x5B, keys::CMD), (0x5C, keys::CMD), (0xA2, keys::CTRL), (0xA3, keys::CTRL),
    (0xA4, keys::ALT), (0xA5, keys::ALT), (0xA0, keys::SHIFT), (0xA1, keys::SHIFT),
];

fn mods_of(down: u8) -> u8 {
    (0..8).filter(|i| down & (1 << i) != 0).fold(0, |a, i| a | MOD_KEYS[i].1)
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
    if code == HC_ACTION as i32 && k.dwExtraInfo != OURS {
        let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let vk = k.vkCode as u16;
        if let Some(i) = MOD_KEYS.iter().position(|m| m.0 == vk) {
            let old = DOWN.load(Relaxed);
            let now = if down { old | 1 << i } else { old & !(1 << i) };
            DOWN.store(now, Relaxed);
            feed(|e| e.mods(mods_of(now)));
        } else if feed(|e| e.key(keys::from_win(vk), down)) {
            if down {
                mask_modifier();
            }
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = match w.0 as u32 {
            WM_MOUSEMOVE => Some(Mouse::Move),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(Mouse::Wheel),
            WM_LBUTTONDOWN => Some(Mouse::Down(0)),
            WM_LBUTTONUP => Some(Mouse::Up(0)),
            WM_RBUTTONDOWN => Some(Mouse::Down(1)),
            WM_RBUTTONUP => Some(Mouse::Up(1)),
            WM_MBUTTONDOWN => Some(Mouse::Down(2)),
            WM_MBUTTONUP => Some(Mouse::Up(2)),
            _ => None,
        };
        if m.is_some_and(|m| feed(|e| e.mouse(m))) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, w, l)
}

/// Some releases are never reported, for example when Win+L locks the screen.
unsafe fn check_modifiers() {
    let old = DOWN.load(Relaxed);
    let now = (0..8)
        .filter(|i| old & (1 << i) != 0 && GetAsyncKeyState(MOD_KEYS[*i].0 as i32) < 0)
        .fold(0u8, |a, i| a | 1 << i);
    if now != old {
        DOWN.store(now, Relaxed);
        feed(|e| e.mods(mods_of(now)));
    }
}

unsafe extern "system" fn on_message(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_INPUT => on_input(l),
        WM_INPUT_DEVICE_CHANGE => {
            PADS.with_borrow_mut(|p| p.clear());
            HAS_TRACKPAD.store(find_trackpad(), Relaxed);
        }
        WM_TIMER => check_modifiers(),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

unsafe fn watch() -> windows::core::Result<()> {
    HAS_TRACKPAD.store(find_trackpad(), Relaxed);
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let class = w!("FlitfyInput");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: class, ..Default::default() });
    let h = CreateWindowExW(Default::default(), class, PCWSTR::null(), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None)?;
    let pad = RAWINPUTDEVICE {
        usUsagePage: DIGITIZER,
        usUsage: TOUCHPAD,
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: h,
    };
    RegisterRawInputDevices(&[pad], size_of::<RAWINPUTDEVICE>() as u32)?;
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(instance), 0)?;
    SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(instance), 0)?;
    SetTimer(Some(h), 1, 500, None);
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        DispatchMessageW(&m);
    }
    Ok(())
}

pub fn start() {
    std::thread::spawn(|| {
        if let Err(e) = unsafe { watch() } {
            eprintln!("Flitfy could not start watching input: {e}");
        }
    });
}

pub fn permission() -> bool {
    true
}

pub fn ask_permission() {}

/// The mouse hook already hides the movement.
pub fn freeze(_: bool) {}

/// (key, down) in order, as one uninterrupted sequence.
fn send(keys: &[(u16, bool)], extra: usize) {
    let list: Vec<INPUT> = keys
        .iter()
        .map(|(vk, down)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(*vk),
                    dwFlags: if *down { Default::default() } else { KEYEVENTF_KEYUP },
                    dwExtraInfo: extra,
                    ..Default::default()
                },
            },
        })
        .collect();
    unsafe {
        SendInput(&list, size_of::<INPUT>() as i32);
    }
}

fn press(vk: u16, extra: usize) {
    send(&[(vk, true), (vk, false)], extra);
}

/// Win alone opens Start and Alt alone opens the menu bar. An unassigned key in between prevents both.
pub fn mask_modifier() {
    if mods_of(DOWN.load(Relaxed)) & (keys::CMD | keys::ALT) != 0 {
        press(0xE8, OURS);
    }
}

pub fn show_overlay(w: &tauri::WebviewWindow, on: bool) {
    let Ok(h) = w.hwnd() else { return };
    let h = HWND(h.0);
    unsafe {
        let _ = ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if on {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

// ---- controls ----

#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightness", rename_all = "PascalCase")]
struct ScreenLevel {
    active: bool,
    current_brightness: u8,
}

#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightnessMethods")]
struct ScreenMethods {
    #[serde(rename = "__Path")]
    path: String,
    #[serde(rename = "Active")]
    active: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SetScreen {
    timeout: u32,
    brightness: u8,
}

/// Windows has no common way to set the keyboard light; each maker has its own driver.
enum KeyboardLight {
    None,
    /// 0..3, through the ASUS System Control Interface. It cannot be read, so the last value is kept.
    Asus(HANDLE, u32),
    /// 0..2, through the Lenovo energy driver.
    Lenovo(HANDLE, u32),
}

unsafe fn ioctl(h: HANDLE, code: u32, input: &[u32], out: &mut [u32]) -> bool {
    let mut n = 0;
    DeviceIoControl(
        h,
        code,
        Some(input.as_ptr() as *const c_void),
        size_of_val(input) as u32,
        Some(out.as_mut_ptr() as *mut c_void),
        size_of_val(out) as u32,
        Some(&mut n),
        None,
    )
    .is_ok()
}

const ASUS_CALL: u32 = 0x0022_240C;
const ASUS_GET: u32 = 0x5354_5344; // "DSTS"
const ASUS_SET: u32 = 0x5356_4544; // "DEVS"
const ASUS_LIGHT: u32 = 0x0005_0021;
const LENOVO_LIGHT: u32 = 0x8310_2144;

impl KeyboardLight {
    unsafe fn find() -> Self {
        let open = |name: PCWSTR| {
            CreateFileW(
                name,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0x80),
                None,
            )
        };
        if let Ok(h) = open(w!(r"\\.\ATKACPI")) {
            let mut out = [0u32; 4];
            // Bit 16 of the answer: this laptop has the feature.
            if ioctl(h, ASUS_CALL, &[ASUS_GET, 8, ASUS_LIGHT, 0], &mut out) && out[0] & 0x1_0000 != 0 {
                return Self::Asus(h, (out[0] & 0x7F).min(3));
            }
            let _ = CloseHandle(h);
        }
        if let Ok(h) = open(w!(r"\\.\EnergyDrv")) {
            let mut out = [0u32];
            if ioctl(h, LENOVO_LIGHT, &[0x1], &mut out) && out[0] >> 1 == 2 {
                return Self::Lenovo(h, u32::MAX);
            }
            let _ = CloseHandle(h);
        }
        Self::None
    }

    unsafe fn get(&self) -> Option<f32> {
        match self {
            Self::None => None,
            Self::Asus(_, v) => Some(*v as f32 / 3.0),
            Self::Lenovo(h, _) => {
                let mut out = [0u32];
                if !ioctl(*h, LENOVO_LIGHT, &[0x22], &mut out) {
                    return None;
                }
                match out[0] {
                    1 => Some(0.0),
                    3 => Some(0.5),
                    5 => Some(1.0),
                    _ => None,
                }
            }
        }
    }

    unsafe fn set(&mut self, v: f32) {
        match self {
            Self::None => {}
            Self::Asus(h, last) => {
                let n = (v * 3.0).round() as u32;
                if n != *last {
                    *last = n;
                    ioctl(*h, ASUS_CALL, &[ASUS_SET, 8, ASUS_LIGHT, 0x80 | n], &mut [0u32; 4]);
                }
            }
            Self::Lenovo(h, last) => {
                let n = (v * 2.0).round() as u32;
                if n != *last {
                    *last = n;
                    ioctl(*h, LENOVO_LIGHT, &[n << 16 | 0x23], &mut [0u32]);
                }
            }
        }
    }
}

pub struct Controls {
    wmi: Option<wmi::WMIConnection>,
    /// Where to send screen brightness; empty when the built-in screen has none.
    screens: Vec<String>,
    screen: u8,
    light: KeyboardLight,
}

unsafe fn speaker() -> windows::core::Result<IAudioEndpointVolume> {
    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
}

impl Controls {
    pub fn new() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Self { wmi: wmi::WMIConnection::with_namespace_path("ROOT\\WMI").ok(), screens: vec![], screen: 255, light: KeyboardLight::find() }
        }
    }

    pub fn get(&mut self, a: Action) -> Option<f32> {
        unsafe {
            match a {
                Action::Volume => {
                    let s = speaker().ok()?;
                    if s.GetMute().is_ok_and(|m| m.as_bool()) {
                        return Some(0.0);
                    }
                    s.GetMasterVolumeLevelScalar().ok()
                }
                Action::Brightness => {
                    let w = self.wmi.as_ref()?;
                    self.screen = 255;
                    // Read again each time: screens come and go with docks and lids.
                    self.screens = w.query::<ScreenMethods>().ok()?.into_iter().filter(|m| m.active).map(|m| m.path).collect();
                    let now = w.query::<ScreenLevel>().ok()?;
                    now.iter().find(|l| l.active).map(|l| l.current_brightness as f32 / 100.0)
                }
                Action::Keyboard => self.light.get(),
                Action::Tabs => None,
            }
        }
    }

    pub fn set(&mut self, a: Action, v: f32) {
        unsafe {
            match a {
                Action::Volume => {
                    if let Ok(s) = speaker() {
                        let _ = s.SetMute(v < 0.005, std::ptr::null());
                        let _ = s.SetMasterVolumeLevelScalar(v, std::ptr::null());
                    }
                }
                Action::Brightness => {
                    let Some(w) = &self.wmi else { return };
                    let to = (v * 100.0).round() as u8;
                    if to == self.screen {
                        return;
                    }
                    self.screen = to;
                    for path in &self.screens {
                        let to = SetScreen { timeout: 0, brightness: to };
                        let _ = w.exec_instance_method::<ScreenMethods, ()>("WmiSetBrightness", path, to);
                    }
                }
                Action::Keyboard => self.light.set(v),
                Action::Tabs => {}
            }
        }
    }

    /// The volume keys show the volume indicator. Windows offers nothing alike for the other two.
    pub fn nudge(&mut self, a: Action, up: bool, route: usize) -> Option<f32> {
        if a != Action::Volume || route > 0 {
            return None;
        }
        press(if up { VK_VOLUME_UP.0 } else { VK_VOLUME_DOWN.0 }, OURS);
        Some(0.02)
    }

    pub fn picture(&mut self, _: Action, _: f32) {}

    /// Ctrl+Tab, with Shift to go back. Whatever else is held is let go for a moment.
    pub fn tab(&mut self, next: bool) {
        let held = DOWN.load(Relaxed);
        let (mut keys, mut back) = (vec![], vec![]);
        let mut ctrl = false;
        for (_, (vk, m)) in MOD_KEYS.iter().enumerate().filter(|k| held & (1 << k.0) != 0) {
            if *m == keys::CTRL {
                ctrl = true;
            } else {
                keys.push((*vk, false));
                back.push((*vk, true));
            }
        }
        let mut around = vec![];
        if !ctrl {
            around.push(0xA2);
        }
        if !next {
            around.push(0xA0);
        }
        keys.extend(around.iter().map(|k| (*k, true)));
        keys.extend([(0x09, true), (0x09, false)]);
        keys.extend(around.iter().rev().map(|k| (*k, false)));
        keys.extend(back);
        send(&keys, OURS);
    }
}

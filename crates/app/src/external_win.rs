//! Foreground target attachment, live DPI-aware capture, and fast Windows pointer input.
//! All calibrated coordinates are physical desktop pixels.

#![allow(unsafe_code)]

mod display;
mod hdr;

use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use image::RgbaImage;
use windows_sys::Win32::Foundation::{
    ERROR_SUCCESS, FILETIME, GetLastError, HANDLE, HWND, LPARAM, MAX_PATH, POINT, RECT,
    SetLastError, WAIT_TIMEOUT,
};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetPixel,
    HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONULL, MonitorFromPoint, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, GetProcessIdOfThread,
    GetProcessTimes, OpenProcess, OpenThread, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SYNCHRONIZE, WaitForSingleObject,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetAsyncKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD,
    INPUT_MOUSE, IsWindowEnabled, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_MOVE_NOCOALESCE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_LWIN,
    VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GA_ROOT, GUI_INMENUMODE,
    GUI_INMOVESIZE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, GUITHREADINFO, GW_HWNDPREV, GetAncestor,
    GetClassNameW, GetClientRect, GetForegroundWindow, GetGUIThreadInfo, GetPhysicalCursorPos,
    GetSystemMetrics, GetWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, PW_RENDERFULLCONTENT, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_RESTORE, SetForegroundWindow,
    ShowWindow,
};
use wipeink_core::vision::is_slider_fill_color;

const PW_CLIENTONLY: u32 = 1;

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, hdcblt: HDC, nflags: u32) -> i32;
}

pub type Point = [i32; 2];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SliderMode {
    Manual,
    Verified,
    SquareTiles,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TattooView {
    Front,
    Right,
    Back,
    Left,
    Reset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub origin: Point,
    pub size: [u32; 2],
    pub dpi: u32,
}

impl Geometry {
    pub fn contains(self, point: Point) -> bool {
        point
            .into_iter()
            .zip(self.origin)
            .zip(self.size)
            .all(|((p, start), len)| {
                let offset = i64::from(p) - i64::from(start);
                0 <= offset && offset < i64::from(len)
            })
    }

    pub fn contains_rect(self, origin: Point, size: [u32; 2]) -> bool {
        if size[0] == 0 || size[1] == 0 {
            return false;
        }
        origin
            .into_iter()
            .zip(self.origin)
            .zip(size)
            .zip(self.size)
            .all(|(((p, start), len), bound)| {
                let offset = i64::from(p) - i64::from(start);
                offset >= 0 && offset + i64::from(len) <= i64::from(bound)
            })
    }

    /// Converts a physical client-space coordinate `[x, y]` into physical desktop screen space.
    #[allow(dead_code)]
    pub fn client_to_screen(self, client: [f32; 2]) -> Point {
        [
            self.origin[0].saturating_add(client[0].round() as i32),
            self.origin[1].saturating_add(client[1].round() as i32),
        ]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    Rust,
    Paint,
    Custom,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct WindowCandidate {
    pub hwnd: isize,
    pub kind: TargetKind,
    pub title: String,
    pub process_name: String,
    pub size: [u32; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpeedPreset {
    Turbo,
    Fast,
    Balanced,
    Safe,
}

impl SpeedPreset {
    /// Returns the `SpeedProfile` for this preset.
    #[allow(dead_code)]
    pub const fn profile(self) -> SpeedProfile {
        SpeedProfile::preset(self)
    }

    /// Returns exact millisecond timing estimates for this preset without duplicating constants.
    #[allow(dead_code)]
    pub const fn timing_ms(self) -> SpeedTimingMs {
        self.profile().timing_ms()
    }
}

/// Exact millisecond timing values derived from a `SpeedProfile` and Win32 UI settle constants,
/// exposed for pre-run ETA estimation.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedTimingMs {
    pub step_px: u32,
    pub move_delay_ms: f64,
    pub press_dwell_ms: f64,
    pub step_dwell_ms: f64,
    pub release_dwell_ms: f64,
    pub click_dwell_ms: f64,
    pub stroke_overhead_ms: f64,
    pub stroke_step_ms: f64,
    pub ui_settle_ms: f64,
    pub ui_click_ms: f64,
    pub slider_set_ms: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeedProfile {
    pub step_px: u32,
    pub move_delay: Duration,
    pub press_dwell: Duration,
    pub step_dwell: Duration,
    pub release_dwell: Duration,
    pub click_dwell: Duration,
}

const fn max_u64(a: u64, b: u64) -> u64 {
    if a > b { a } else { b }
}

const fn clamp_u32(v: u32, lo: u32, hi: u32) -> u32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

const fn max_duration(a: Duration, b: Duration) -> Duration {
    if a.as_nanos() > b.as_nanos() { a } else { b }
}

impl SpeedProfile {
    pub const fn preset(preset: SpeedPreset) -> Self {
        match preset {
            SpeedPreset::Turbo => Self {
                step_px: 48,
                move_delay: Duration::ZERO,
                press_dwell: Duration::from_millis(2),
                step_dwell: Duration::from_millis(1),
                release_dwell: Duration::from_millis(2),
                click_dwell: Duration::from_millis(4),
            },
            SpeedPreset::Fast => Self {
                step_px: 32,
                move_delay: Duration::from_millis(1),
                press_dwell: Duration::from_millis(4),
                step_dwell: Duration::from_millis(2),
                release_dwell: Duration::from_millis(4),
                click_dwell: Duration::from_millis(8),
            },
            SpeedPreset::Balanced => Self {
                step_px: 24,
                move_delay: Duration::from_millis(2),
                press_dwell: Duration::from_millis(8),
                step_dwell: Duration::from_millis(4),
                release_dwell: Duration::from_millis(8),
                click_dwell: Duration::from_millis(12),
            },
            SpeedPreset::Safe => Self {
                step_px: 16,
                move_delay: Duration::from_millis(4),
                press_dwell: Duration::from_millis(16),
                step_dwell: Duration::from_millis(8),
                release_dwell: Duration::from_millis(16),
                click_dwell: Duration::from_millis(20),
            },
        }
    }

    #[allow(dead_code)]
    pub fn from_frame(frame: Duration) -> Self {
        let clamped = frame.min(MAX_FRAME);
        if clamped <= Duration::from_millis(4) {
            Self::preset(SpeedPreset::Turbo)
        } else if clamped <= Duration::from_millis(9) {
            Self::preset(SpeedPreset::Fast)
        } else if clamped <= Duration::from_millis(18) {
            Self::preset(SpeedPreset::Balanced)
        } else {
            Self {
                step_px: 16,
                move_delay: (clamped / 4).min(Duration::from_millis(8)),
                press_dwell: clamped,
                step_dwell: (clamped / 2).min(Duration::from_millis(12)),
                release_dwell: clamped,
                click_dwell: clamped,
            }
        }
    }

    /// Returns the hardened slider-drag timing profile shared by `drag_slider` and ETA estimation.
    pub const fn slider_profile(self) -> Self {
        Self {
            step_px: clamp_u32(self.step_px, SLIDER_MIN_STEP_PX, SLIDER_MAX_STEP_PX),
            move_delay: max_duration(self.move_delay, SLIDER_MIN_MOVE_DELAY),
            press_dwell: max_duration(self.press_dwell, SLIDER_MIN_PRESS_DWELL),
            step_dwell: max_duration(self.step_dwell, SLIDER_MIN_STEP_DWELL),
            release_dwell: max_duration(self.release_dwell, SLIDER_MIN_RELEASE_DWELL),
            click_dwell: max_duration(self.click_dwell, SLIDER_MIN_CLICK_DWELL),
        }
    }

    #[allow(dead_code)]
    pub const fn move_delay_ms(self) -> u64 {
        self.move_delay.as_millis() as u64
    }

    #[allow(dead_code)]
    pub const fn press_dwell_ms(self) -> u64 {
        self.press_dwell.as_millis() as u64
    }

    #[allow(dead_code)]
    pub const fn step_dwell_ms(self) -> u64 {
        self.step_dwell.as_millis() as u64
    }

    #[allow(dead_code)]
    pub const fn release_dwell_ms(self) -> u64 {
        self.release_dwell.as_millis() as u64
    }

    #[allow(dead_code)]
    pub const fn click_dwell_ms(self) -> u64 {
        self.click_dwell.as_millis() as u64
    }

    /// Total dwell duration in milliseconds for one `click_ui` call.
    pub const fn ui_click_ms(self) -> u64 {
        (UI_HOVER_SETTLE.as_millis() + UI_CLICK_HOLD.as_millis() + UI_POST_CLICK_SETTLE.as_millis())
            as u64
    }

    /// Estimated duration in milliseconds for one `drag_slider` adjustment.
    pub const fn slider_set_ms(self) -> u64 {
        let sp = self.slider_profile();
        let step_px = max_u64(sp.step_px as u64, 1);
        let steps = ESTIMATED_SLIDER_SPAN_PX.div_ceil(step_px);
        let step_wait = max_u64(sp.step_dwell_ms(), sp.move_delay_ms());
        sp.move_delay_ms()
            + sp.press_dwell_ms()
            + steps.saturating_sub(1) * step_wait
            + sp.release_dwell_ms()
            + UI_POST_CLICK_SETTLE.as_millis() as u64
    }

    /// Returns a millisecond breakdown derived directly from this profile's durations and UI constants.
    pub const fn timing_ms(self) -> SpeedTimingMs {
        let move_delay_ms = self.move_delay_ms() as f64;
        let press_dwell_ms = self.press_dwell_ms() as f64;
        let step_dwell_ms = self.step_dwell_ms() as f64;
        let release_dwell_ms = self.release_dwell_ms() as f64;
        let click_dwell_ms = self.click_dwell_ms() as f64;
        let stroke_step_ms = max_u64(self.step_dwell_ms(), self.move_delay_ms()) as f64;
        SpeedTimingMs {
            step_px: self.step_px,
            move_delay_ms,
            press_dwell_ms,
            step_dwell_ms,
            release_dwell_ms,
            click_dwell_ms,
            stroke_overhead_ms: move_delay_ms + press_dwell_ms + release_dwell_ms,
            stroke_step_ms,
            ui_settle_ms: UI_POST_CLICK_SETTLE.as_millis() as f64,
            ui_click_ms: self.ui_click_ms() as f64,
            slider_set_ms: self.slider_set_ms() as f64,
        }
    }
}

impl Default for SpeedProfile {
    fn default() -> Self {
        Self::preset(SpeedPreset::Fast)
    }
}

// HWNDs are opaque User32 identifiers; storing them as integers lets the calibrated target
// be moved to a worker without treating a Win32 identifier as a Rust pointer to shared data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Window {
    id: usize,
    thread: u32,
    process: u32,
}

impl Window {
    fn get(hwnd: HWND) -> Option<Self> {
        if hwnd.is_null() {
            return None;
        }
        let mut process = 0;
        // SAFETY: hwnd is a User32 identifier and process is a valid out parameter.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
        (thread != 0 && process != 0).then_some(Self {
            id: hwnd as usize,
            thread,
            process,
        })
    }

    fn hwnd(self) -> HWND {
        self.id as HWND
    }
}

struct Identity {
    root: Window,
    display: display::Display,
    process: Option<OwnedHandle>,
    process_sync: bool,
    thread: Option<OwnedHandle>,
    thread_sync: bool,
    created: Option<u64>,
    #[allow(dead_code)]
    kind: TargetKind,
    label: String,
    #[allow(dead_code)]
    title: String,
}

#[derive(Clone)]
pub struct DesktopTarget(Arc<Identity>);

const CHANGED: &str = "The calibrated window no longer exists. Capture it again.";
const FOREGROUND: &str = "Bring the calibrated window to the foreground.";
const GEOMETRY_CHANGED: &str =
    "The calibrated window moved, resized, or changed DPI. Review the calibration.";
const POINTER_MOVED: &str =
    "Pointer moved by user (>12 px from stroke path). External drawing paused.";
const INITIAL_SETTLE_WAIT: Duration = Duration::from_millis(20);
const UI_HOVER_SETTLE: Duration = Duration::from_millis(25);
const UI_CLICK_HOLD: Duration = Duration::from_millis(55);
const UI_POST_CLICK_SETTLE: Duration = Duration::from_millis(40);
const SLIDER_MIN_STEP_PX: u32 = 6;
const SLIDER_MAX_STEP_PX: u32 = 14;
const SLIDER_MIN_MOVE_DELAY: Duration = Duration::from_millis(8);
const SLIDER_MIN_PRESS_DWELL: Duration = Duration::from_millis(55);
const SLIDER_MIN_STEP_DWELL: Duration = Duration::from_millis(10);
const SLIDER_MIN_RELEASE_DWELL: Duration = Duration::from_millis(55);
const SLIDER_MIN_CLICK_DWELL: Duration = Duration::from_millis(60);
const ESTIMATED_SLIDER_SPAN_PX: u64 = 150;
const ORBIT_MOVE_DWELL: Duration = Duration::from_millis(25);
const ORBIT_PACKET_COUNTS: usize = 10;
const CATCHUP_WAIT: Duration = Duration::from_millis(6);
#[allow(dead_code)]
const MAX_FRAME: Duration = Duration::from_millis(100);
const INPUT_CHECK_INTERVAL: Duration = Duration::from_millis(4);
const USER_OVERRIDE_TOLERANCE_PX: i64 = 12;
const MAX_CAPTURE_DIM: u32 = 16_384;
const MAX_CAPTURE_PIXELS: u64 = 64_000_000;
#[allow(dead_code)]
const MIN_PICKER_WIDTH: i32 = 200;
#[allow(dead_code)]
const MIN_PICKER_HEIGHT: i32 = 150;
#[allow(dead_code)]
const FOCUS_COMPOSE_WAIT: Duration = Duration::from_millis(100);

/// Returns true when the Windows display UI language is Russian or a CIS language
/// commonly using Russian UI (ru, uk, be, kk); otherwise defaults to English.
pub fn system_prefers_russian() -> bool {
    // SAFETY: GetUserDefaultUILanguage takes no pointers and returns a LANGID u16.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    matches!(lang_id & 0x03FF, 0x19 | 0x22 | 0x23 | 0x3F)
}

/// Enumerates visible, non-minimized top-level windows suitable for target attachment,
/// sorted with `TargetKind::Rust` first, then `Paint`, then `Custom`.
#[allow(dead_code)]
pub fn list_windows() -> Vec<WindowCandidate> {
    let _dpi = DpiScope::physical().ok();
    let own_pid = current_process_id();
    let mut state = EnumWindowsState {
        own_pid,
        candidates: Vec::new(),
    };
    // SAFETY: EnumWindows invokes collect_window_candidate synchronously with a valid pointer to state.
    unsafe {
        EnumWindows(Some(collect_window_candidate), (&raw mut state) as LPARAM);
    }
    sort_window_candidates(&mut state.candidates);
    state.candidates
}

/// Returns the root HWND of WipeInk's own visible window, if one is open.
#[allow(dead_code)]
pub fn current_app_hwnd() -> Option<isize> {
    let own_pid = current_process_id();
    // SAFETY: GetActiveWindow reads the calling thread's active window without pointer dereferences.
    let active = unsafe { GetActiveWindow() };
    if let Some(root) = own_root_hwnd(active, own_pid) {
        return Some(root as isize);
    }
    if let Some(root) = own_root_hwnd(foreground(), own_pid) {
        return Some(root as isize);
    }
    let mut state = OwnWindowSearch {
        own_pid,
        found: null_mut(),
    };
    // SAFETY: EnumWindows invokes find_own_window_proc synchronously with a valid pointer to state.
    unsafe {
        EnumWindows(Some(find_own_window_proc), (&raw mut state) as LPARAM);
    }
    (!state.found.is_null()).then_some(state.found as isize)
}

impl DesktopTarget {
    pub fn from_foreground() -> Result<Self, String> {
        let current_process = current_process_id();
        let fg = foreground();
        let root_hwnd = root_ancestor(fg);
        let root = Window::get(root_hwnd)
            .filter(|window| window.process != current_process)
            .ok_or("Bring Rust, Microsoft Paint, or your target window to the foreground.")?;

        let target = Self::from_root_window(root)?;
        if root_ancestor(foreground()) != root.hwnd() {
            return Err(FOREGROUND.into());
        }
        Ok(target)
    }

    /// Attaches directly to an external window handle (e.g. from `list_windows`)
    /// without requiring foreground focus.
    #[allow(dead_code)]
    pub fn from_hwnd(hwnd: isize) -> Result<Self, String> {
        if hwnd == 0 {
            return Err("Select a valid target window.".into());
        }
        let raw = hwnd as HWND;
        // SAFETY: IsWindow checks whether the opaque User32 identifier refers to a live window.
        if unsafe { IsWindow(raw) } == 0 {
            return Err(CHANGED.into());
        }
        let current_process = current_process_id();
        let root_hwnd = root_ancestor(raw);
        let root = Window::get(root_hwnd)
            .filter(|window| window.process != current_process)
            .ok_or("Cannot attach to WipeInk's own window or an invalid window.")?;

        Self::from_root_window(root)
    }

    fn from_root_window(root: Window) -> Result<Self, String> {
        let _dpi = DpiScope::physical()?;
        // OpenProcess / OpenThread may be restricted on anti-cheat protected targets (e.g. EAC).
        // Retain handles when permitted, and fall back to User32 window checks otherwise.
        let (process, process_sync) = open_process_optional(root.process);
        let (thread, thread_sync) = open_thread_optional(root.thread);
        let created = process
            .as_ref()
            .and_then(|handle| creation_time(handle.as_raw_handle()));
        let exe_name = process
            .as_ref()
            .and_then(|handle| process_exe_name(handle.as_raw_handle()));
        let title = read_window_title(root.hwnd());

        let (kind, label) = classify_target(root.hwnd(), exe_name.as_deref(), &title);
        let target = Self(Arc::new(Identity {
            root,
            display: display::Display::attach(windows::Win32::Foundation::HWND(root.hwnd()))?,
            process,
            process_sync,
            thread,
            thread_sync,
            created,
            kind,
            label,
            title,
        }));
        target.geometry_in_context()?;
        Ok(target)
    }

    pub fn sdr_white_level(&self) -> Option<u32> {
        self.0.display.white()
    }

    pub(crate) fn display_output(&self) -> Option<[u32; 3]> {
        self.0.display.output_id()
    }

    #[allow(dead_code)]
    pub fn hwnd(&self) -> isize {
        self.0.root.id as isize
    }

    pub fn label(&self) -> &str {
        &self.0.label
    }

    #[allow(dead_code)]
    pub fn title(&self) -> &str {
        &self.0.title
    }

    #[allow(dead_code)]
    pub fn kind(&self) -> TargetKind {
        self.0.kind
    }

    pub fn geometry(&self) -> Result<Geometry, String> {
        let _dpi = DpiScope::physical()?;
        self.geometry_in_context()
    }

    pub fn ready(&self, geometry: Geometry) -> Result<(), String> {
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)
    }

    pub fn cursor(&self, geometry: Geometry) -> Result<Point, String> {
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)?;
        let point = physical_cursor()?;
        if !geometry.contains(point) {
            return Err("The cursor is outside the calibrated client area.".into());
        }
        // SAFETY: MonitorFromPoint takes POINT by value.
        if unsafe {
            MonitorFromPoint(
                POINT {
                    x: point[0],
                    y: point[1],
                },
                MONITOR_DEFAULTTONULL,
            )
        }
        .is_null()
        {
            return Err("The cursor is off-screen.".into());
        }
        Ok(point)
    }

    pub fn sample(&self, geometry: Geometry, point: Point) -> Result<[u8; 3], String> {
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)?;
        if !geometry.contains(point) {
            return Err("The point is outside the calibrated client area.".into());
        }
        if self.sdr_white_level().is_some() {
            let frame = self.0.display.read(point, [1, 1])?;
            self.check_ready(geometry, false)?;
            let [r, g, b, _] = frame.get_pixel(0, 0).0;
            return Ok([r, g, b]);
        }
        // SAFETY: NULL HWND requests the screen DC; release immediately on this same thread.
        let pixel = unsafe {
            let dc = GetDC(null_mut());
            if dc.is_null() {
                return Err("Could not sample the target's visible pixel.".into());
            }
            let pixel = GetPixel(dc, point[0], point[1]);
            ReleaseDC(null_mut(), dc);
            pixel
        };
        if pixel != u32::MAX {
            let [red, green, blue, _] = pixel.to_le_bytes();
            return Ok([red, green, blue]);
        }
        // Fallback via 1x1 BitBlt if GetPixel returned CLR_INVALID.
        let captured = bitblt_screen(point, [1, 1])?;
        let [r, g, b, _] = captured.get_pixel(0, 0).0;
        Ok([r, g, b])
    }

    /// Captures the attached window's full client area into an RGBA image in physical pixels.
    #[allow(dead_code)]
    pub fn capture_client(&self) -> Result<RgbaImage, String> {
        let (_, image) = self.capture_client_with_geometry()?;
        Ok(image)
    }

    /// Captures the attached window's full client area along with its physical `Geometry`.
    pub fn capture_client_with_geometry(&self) -> Result<(Geometry, RgbaImage), String> {
        self.capture(None)
    }

    fn capture(&self, region: Option<(Point, [u32; 2])>) -> Result<(Geometry, RgbaImage), String> {
        let _dpi = DpiScope::physical()?;
        let geometry = self.geometry_in_context()?;
        let (origin, size) = region.unwrap_or((geometry.origin, geometry.size));
        validate_capture_size(size)?;
        if !geometry.contains_rect(origin, size) {
            return Err("Capture region falls outside the attached window's client area.".into());
        }
        let root = self.0.root.hwnd();
        let rust = self.0.kind == TargetKind::Rust;
        let fg_match = root_ancestor(foreground()) == root;
        let overlapped = own_window_overlaps(root, origin, size, rust && region.is_none());
        // Rust need not answer PrintWindow. On HDR neither PrintWindow nor GDI
        // preserves the channels above SDR white, even for a one-pixel sample.
        if rust || self.sdr_white_level().is_some() {
            if !fg_match || overlapped {
                return Err(
                    "Bring the target to the foreground without overlapping windows to capture it."
                        .into(),
                );
            }
            let image = self.0.display.read(origin, size)?;
            if root_ancestor(foreground()) != root || self.geometry_in_context()? != geometry {
                return Err("Target changed during capture. Capture the window again.".into());
            }
            return Ok((geometry, image));
        }
        let print = || {
            validate_capture_size(geometry.size)?;
            let full = print_window_client(root, geometry.size)?;
            Ok::<_, String>(if region.is_some() {
                let offset =
                    std::array::from_fn(|axis| origin[axis].abs_diff(geometry.origin[axis]));
                crop_rgba(&full, offset, size)
            } else {
                full
            })
        };
        let image = if fg_match && !overlapped {
            bitblt_screen(origin, size).or_else(|_| print())?
        } else if overlapped {
            print().map_err(|e| {
                format!("{e} Bring the target window to the foreground or use focus capture.")
            })?
        } else {
            print().or_else(|_| bitblt_screen(origin, size))?
        };
        Ok((geometry, image))
    }

    /// Briefly brings this target window to the foreground, waits for compositor/DX11 frame
    /// presentation, captures and restores focus back to `restore_hwnd` if given.
    #[allow(dead_code)]
    pub fn focus_and_capture(
        &self,
        restore_hwnd: Option<isize>,
    ) -> Result<(Geometry, RgbaImage), String> {
        let _dpi = DpiScope::physical()?;
        if !self.root_is_live() {
            return Err(CHANGED.into());
        }
        let target_hwnd = self.0.root.hwnd();
        // SAFETY: target_hwnd is the validated root window.
        if unsafe { IsHungAppWindow(target_hwnd) } != 0 {
            return Err(
                "The target window is not responding. Wait for it before capturing.".into(),
            );
        }
        let was_foreground = root_ancestor(foreground()) == target_hwnd;
        if !was_foreground {
            // Allow foreground handoff before yielding focus away from WipeInk.
            // SAFETY: ASFW_ANY is a documented User32 constant.
            unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            if !bring_to_foreground(target_hwnd) {
                return Err(
                    "Could not bring the target window to the foreground for capture.".into(),
                );
            }
            thread::sleep(FOCUS_COMPOSE_WAIT);
        }

        let capture_result = self.capture_client_with_geometry();

        if let Some(restore) = restore_hwnd
            && restore != 0
            && restore != target_hwnd as isize
        {
            let restore_ptr = restore as HWND;
            // SAFETY: IsWindow checks if the caller-provided HWND is still valid.
            if unsafe { IsWindow(restore_ptr) } != 0 {
                let _ = bring_to_foreground(restore_ptr);
            }
        }

        capture_result
    }

    /// Captures a rectangle `[origin, origin + size]` in physical desktop coordinates inside
    /// the attached window's client area.
    pub fn capture_region(&self, origin: Point, size: [u32; 2]) -> Result<RgbaImage, String> {
        self.capture(Some((origin, size))).map(|(_, frame)| frame)
    }

    #[allow(dead_code)]
    pub fn click(
        &self,
        geometry: Geometry,
        point: Point,
        frame: Duration,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.click_with_profile(geometry, point, SpeedProfile::from_frame(frame), stop)
    }

    #[allow(dead_code)]
    pub fn drag(
        &self,
        geometry: Geometry,
        from: Point,
        to: Point,
        frame: Duration,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.drag_with_profile(geometry, from, to, SpeedProfile::from_frame(frame), stop)
    }

    pub fn click_with_profile(
        &self,
        geometry: Geometry,
        point: Point,
        profile: SpeedProfile,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let _dpi = DpiScope::physical()?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        self.check_ready(geometry, false)?;
        if !geometry.contains(point) {
            return Err("Click point is outside the calibrated client area.".into());
        }
        let desktop = VirtualScreen::read()?;
        pacing.check(false)?;
        pacing.move_and_settle(desktop, point, false, INITIAL_SETTLE_WAIT)?;
        wait_precise(profile.move_delay, || {
            pacing.check_near(point, point, false)
        })?;
        let button = press_mouse(false)?;
        let result = wait_precise(profile.click_dwell, || {
            pacing.check_near(point, point, true)
        });
        button.finish(result)
    }

    /// Clicks a target UI element (palette swatch or tool button) with Unity/game-safe timing:
    /// settles on hover, holds past a full ~30fps frame, releases, and keeps the cursor on the
    /// element briefly so `OnPointerClick` completes before moving back to the canvas.
    pub fn click_ui(
        &self,
        geometry: Geometry,
        point: Point,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let _dpi = DpiScope::physical()?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        self.check_ready(geometry, false)?;
        if !geometry.contains(point) {
            return Err("UI target point is outside the calibrated client area.".into());
        }
        let desktop = VirtualScreen::read()?;
        pacing.check(false)?;
        pacing.move_and_settle(desktop, point, false, INITIAL_SETTLE_WAIT)?;
        wait_precise(UI_HOVER_SETTLE, || pacing.check_near(point, point, false))?;
        let button = press_mouse(false)?;
        let hold = wait_precise(UI_CLICK_HOLD, || pacing.check_near(point, point, true));
        button.finish(hold)?;
        wait_precise(UI_POST_CLICK_SETTLE, || {
            pacing.check_near(point, point, false)
        })
    }

    pub fn drag_with_profile(
        &self,
        geometry: Geometry,
        from: Point,
        to: Point,
        profile: SpeedProfile,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        if from == to {
            return self.click_with_profile(geometry, from, profile, stop);
        }
        let _dpi = DpiScope::physical()?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        self.check_ready(geometry, false)?;
        if !geometry.contains(from) || !geometry.contains(to) {
            return Err("Stroke endpoint is outside the calibrated client area.".into());
        }
        let desktop = VirtualScreen::read()?;
        pacing.check(false)?;
        pacing.move_and_settle(desktop, from, false, INITIAL_SETTLE_WAIT)?;
        wait_precise(profile.move_delay, || pacing.check_near(from, from, false))?;

        let button = press_mouse(false)?;
        let draw = (|| {
            wait_precise(profile.press_dwell, || pacing.check_near(from, from, true))?;
            let step_px = u64::from(profile.step_px.max(1));
            let delta = [
                i64::from(to[0]) - i64::from(from[0]),
                i64::from(to[1]) - i64::from(from[1]),
            ];
            let steps = delta[0]
                .unsigned_abs()
                .max(delta[1].unsigned_abs())
                .div_ceil(step_px);
            let mut prev_prev = from;
            let mut prev = from;
            for step in 1..=steps {
                let point = std::array::from_fn(|axis| {
                    (i64::from(from[axis]) + delta[axis] * step as i64 / steps as i64) as i32
                });
                pacing.ensure_on_track(prev_prev, prev, true)?;
                if point != prev {
                    pacing.send_move(desktop, point)?;
                }
                if point == to {
                    pacing.ensure_on_track(prev, to, true)?;
                    wait_precise(profile.release_dwell, || pacing.check_near(prev, to, true))?;
                } else {
                    wait_precise(profile.step_dwell.max(profile.move_delay), || {
                        pacing.check_near(prev, point, true)
                    })?;
                }
                if step < steps {
                    prev_prev = prev;
                    prev = point;
                }
            }
            Ok(())
        })();
        button.finish(draw)
    }

    /// Draws a straight segment in Rust using Shift+LMB (Line Tool) with LeftShift (0x2a).
    pub fn line_tool_stroke(
        &self,
        geometry: Geometry,
        from: Point,
        to: Point,
        profile: SpeedProfile,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        if from == to {
            return self.click_with_profile(geometry, from, profile, stop);
        }
        let _dpi = DpiScope::physical()?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        self.check_ready(geometry, false)?;
        if !geometry.contains(from) || !geometry.contains(to) {
            return Err("Stroke endpoint is outside the calibrated client area.".into());
        }
        let desktop = VirtualScreen::read()?;
        pacing.check(false)?;
        pacing.move_and_settle(desktop, from, false, INITIAL_SETTLE_WAIT)?;

        let shift = KeyHold::press(0x2a)?;
        let check = |held, start, end| {
            pacing.check_except(held, Some(VK_SHIFT))?;
            check_cursor_path(physical_cursor()?, start, end)
        };
        wait_precise(profile.move_delay.max(Duration::from_millis(8)), || {
            check(HeldButton::None, from, from)
        })?;
        let button = press_mouse(false)?;
        let draw = (|| {
            wait_precise(profile.press_dwell.max(Duration::from_millis(20)), || {
                check(HeldButton::Left, from, from)
            })?;
            pacing.send_move(desktop, to)?;
            wait_precise(profile.release_dwell.max(Duration::from_millis(18)), || {
                check(HeldButton::Left, from, to)
            })?;
            check(HeldButton::Left, to, to)
        })();
        button.finish(draw)?;
        wait_precise(Duration::from_millis(4), || check(HeldButton::None, to, to))?;
        shift.release()?;
        wait_precise(Duration::from_millis(4), || pacing.check(false))?;
        pacing.check(false)
    }

    /// Drags a UI slider smoothly from `from` to `to` with reliable press/release dwells.
    pub fn drag_slider(
        &self,
        geometry: Geometry,
        from: Point,
        to: Point,
        profile: SpeedProfile,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.drag_with_profile(geometry, from, to, profile.slider_profile(), stop)?;
        let _dpi = DpiScope::physical()?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        wait_precise(UI_POST_CLICK_SETTLE, || pacing.check_near(to, to, false))
    }

    /// Num1/Num3 select absolute axes. Ctrl+Q/E roll the canvas instead.
    pub fn tattoo_view(
        &self,
        geometry: Geometry,
        view: TattooView,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        pacing.check(false)?;
        let scan = match view {
            TattooView::Front | TattooView::Back => 0x4f,
            TattooView::Right | TattooView::Left => 0x51,
            TattooView::Reset => 0x13,
        };
        let ctrl = matches!(
            view,
            TattooView::Back | TattooView::Left | TattooView::Reset
        );
        let modifier = ctrl.then(|| KeyHold::press(0x1d)).transpose()?;
        let check = || pacing.check_except(HeldButton::None, ctrl.then_some(VK_CONTROL));
        wait_precise(UI_POST_CLICK_SETTLE, check)?;
        let key = KeyHold::press(scan)?;
        wait_precise(UI_CLICK_HOLD, check)?;
        key.release()?;
        wait_precise(UI_POST_CLICK_SETTLE, check)?;
        if let Some(key) = modifier {
            key.release()?;
        }
        thread::sleep(INPUT_CHECK_INTERVAL);
        wait_precise(Duration::from_millis(350), || pacing.check(false))
    }

    pub fn require_english_keyboard(&self) -> Result<(), String> {
        // SAFETY: User32 accepts a window thread ID, including one that just exited.
        let layout = unsafe { GetKeyboardLayout(self.0.root.thread) };
        if (layout as usize & 0x3ff) != 9 {
            return Err("Switch Rust to the English keyboard layout for HEX input.".into());
        }
        Ok(())
    }

    /// Sends a keyboard shortcut (with optional LeftCtrl / LeftShift modifiers) to the target window.
    pub fn send_hotkey(
        &self,
        geometry: Geometry,
        ctrl: bool,
        shift: bool,
        scan_code: u16,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        pacing.check(false)?;
        let ctrl_hold = ctrl.then(|| KeyHold::press(0x1d)).transpose()?;
        let shift_hold = shift.then(|| KeyHold::press(0x2a)).transpose()?;
        let check = || pacing.check_except_modifiers(HeldButton::None, ctrl, shift);
        if ctrl || shift {
            wait_precise(UI_POST_CLICK_SETTLE, check)?;
        }
        let key = KeyHold::press(scan_code)?;
        wait_precise(UI_CLICK_HOLD, check)?;
        key.release()?;
        if ctrl || shift {
            wait_precise(UI_POST_CLICK_SETTLE, check)?;
        }
        if let Some(key) = shift_hold {
            key.release()?;
        }
        if let Some(key) = ctrl_hold {
            key.release()?;
        }
        wait_precise(UI_POST_CLICK_SETTLE, || pacing.check(false))?;
        pacing.check(false)
    }

    /// Shift + right drag pans vertically without changing the selected axis.
    pub fn pan_tattoo(
        &self,
        geometry: Geometry,
        viewport_right: u32,
        counts: i32,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let delta = [0, -counts];
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)?;
        let viewport_right = viewport_right.min(geometry.size[0]);
        let span = viewport_right.min(geometry.size[1]);
        if span < 120 {
            return Err("The tattoo viewport is too small to rotate safely.".into());
        }
        let center = geometry
            .client_to_screen([viewport_right as f32 * 0.5, geometry.size[1] as f32 * 0.52]);
        let desktop = VirtualScreen::read()?;
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        // Re-anchor released between batches; Windows pointer acceleration must
        // not walk the cursor into the sidebar or onto the toolbar.
        let span = (span as usize / 8).min(110);
        let batches = orbit_magnitude(delta).div_ceil(span);
        let mut previous = [0; 2];
        for batch in 1..=batches {
            let next = rotation_step_point([0; 2], delta, batch, batches);
            let chunk = std::array::from_fn(|i| next[i] - previous[i]);
            previous = next;
            pacing.move_and_settle(desktop, center, false, INITIAL_SETTLE_WAIT)?;
            wait_precise(UI_HOVER_SETTLE, || pacing.check_near(center, center, false))?;
            let shift = KeyHold::press(0x2a)?;
            let check = |held| pacing.check_except(held, Some(VK_SHIFT));
            wait_precise(UI_POST_CLICK_SETTLE, || {
                check(HeldButton::None)?;
                check_cursor_path(physical_cursor()?, center, center)
            })?;
            let button = press_mouse(true)?;
            let steps = orbit_magnitude(chunk).div_ceil(ORBIT_PACKET_COUNTS);
            let orbit = (|| {
                let mut last = center;
                let mut sent = [0; 2];
                for step in 1..=steps {
                    wait_precise(ORBIT_MOVE_DWELL, || check(HeldButton::Right))?;
                    let cursor = physical_cursor()?;
                    let client = [
                        cursor[0] - geometry.origin[0],
                        cursor[1] - geometry.origin[1],
                    ];
                    if client[0] < 0
                        || client[0] >= viewport_right as i32
                        || client[1] < geometry.size[1] as i32 / 10
                        || client[1] >= geometry.size[1] as i32
                        || !cursor_within(cursor, last, 48)
                    {
                        return Err(POINTER_MOVED.into());
                    }
                    last = cursor;
                    let next = rotation_step_point([0; 2], chunk, step, steps);
                    send_mouse(
                        MOUSEEVENTF_MOVE | MOUSEEVENTF_MOVE_NOCOALESCE,
                        std::array::from_fn(|i| next[i] - sent[i]),
                    )?;
                    sent = next;
                }
                wait_precise(ORBIT_MOVE_DWELL, || check(HeldButton::Right))
            })();
            button.finish(orbit)?;
            // SendInput queues the release. Do not start the next batch
            // until Windows has observed it; otherwise our own right button
            // can be mistaken for a competing user press.
            let release_deadline = Instant::now() + UI_POST_CLICK_SETTLE;
            while key_down(VK_RBUTTON) {
                check(HeldButton::Right)?;
                if Instant::now() >= release_deadline {
                    return Err("Release the right mouse button before rotating.".into());
                }
                thread::sleep(Duration::from_millis(1));
            }
            shift.release()?;
            thread::sleep(INPUT_CHECK_INTERVAL);
        }
        wait_precise(UI_POST_CLICK_SETTLE, || pacing.check(false))
    }

    /// Zooms out via the tattoo editor's wheel without touching the model or tools.
    pub fn widen_viewport(
        &self,
        geometry: Geometry,
        viewport_right: u32,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let _dpi = DpiScope::physical()?;
        self.check_ready(geometry, false)?;
        let center = geometry.client_to_screen([
            viewport_right.min(geometry.size[0]) as f32 * 0.5,
            geometry.size[1] as f32 * 0.52,
        ]);
        let pacing = Pacing {
            root: self.0.root.hwnd(),
            geometry,
            stop,
        };
        pacing.move_and_settle(VirtualScreen::read()?, center, false, INITIAL_SETTLE_WAIT)?;
        for _ in 0..18 {
            wait_precise(Duration::from_millis(40), || {
                pacing.check_near(center, center, false)
            })?;
            send_mouse_data(
                windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_WHEEL,
                [0, 0],
                (-120i32) as u32,
            )?;
        }
        wait_precise(UI_POST_CLICK_SETTLE, || pacing.check(false))
    }

    /// Sets the size before painting. For auto-detected tracks, verify the live fill instead
    /// of treating a successfully injected mouse event as a successful brush change.
    pub fn set_slider_ratio(
        &self,
        geometry: Geometry,
        [start, end]: [Point; 2],
        ratio: f32,
        mode: SliderMode,
        profile: SpeedProfile,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let verify_green_fill = mode != SliderMode::Manual;
        if !geometry.contains(start) || !geometry.contains(end) {
            return Err(
                "The Size slider is outside the calibrated client area. Recapture it first.".into(),
            );
        }
        if verify_green_fill && (start[0] >= end[0] || start[1] != end[1]) {
            return Err("The calibrated Size track is invalid. Recapture it first.".into());
        }
        let ratio = ratio.clamp(0.0, 1.0);
        let (target, left, requested_offset) = if mode == SliderMode::SquareTiles {
            square_slider_target(start, end, geometry.origin[0], ratio)
        } else {
            let target = slider_point(start, end, ratio);
            let offset = start[0].abs_diff(target[0]);
            (
                target,
                slider_readback_left(start[0], geometry.origin[0], offset),
                offset,
            )
        };
        let span = if mode == SliderMode::SquareTiles {
            left.abs_diff(end[0])
        } else {
            start[0].abs_diff(end[0])
        };
        let observe = || -> Result<u32, String> {
            let _dpi = DpiScope::physical()?;
            self.check_ready(geometry, false)?;
            let top = (start[1] - 5).max(geometry.origin[1]);
            let bottom = (start[1] + 6).min(geometry.origin[1] + geometry.size[1] as i32);
            // Calibration excludes the editable numeric field. Do not sample its
            // background or bright digits as part of the track, even at maximum.
            let strip = self
                .0
                .display
                .read([left, top], [span + 1, (bottom - top) as u32])?;
            self.check_ready(geometry, false)?;
            slider_fill_edge(&strip).ok_or_else(|| {
                "Size slider: the track is unreadable. No further strokes sent; recapture the slider before resuming."
                    .into()
            })
        };
        let matches = |edge| {
            if mode == SliderMode::SquareTiles {
                edge == requested_offset
            } else {
                slider_position_matches(edge, requested_offset, span)
            }
        };
        if verify_green_fill && matches(observe()?) {
            return Ok(());
        }
        self.click_ui(geometry, target, stop)?;
        // Prefer the observed fill edge; when it cannot supply a useful drag,
        // start near the small end rather than briefly selecting a large brush.
        let fallback = slider_point(start, end, if ratio < 0.04 { 0.08 } else { 0.0 });
        let anchor = if verify_green_fill {
            let edge = observe()?;
            if matches(edge) {
                return Ok(());
            }
            if edge.abs_diff(requested_offset) < 4 {
                fallback
            } else {
                [(left + edge as i32).max(start[0]), start[1]]
            }
        } else {
            fallback
        };
        // The first detected column can be just inside Unity's handle travel.
        // Drag through the left stop, then require an exactly empty fill.
        let end_point = if verify_green_fill && requested_offset == 0 {
            [start[0].saturating_sub(3).max(geometry.origin[0]), start[1]]
        } else {
            target
        };
        self.drag_slider(geometry, anchor, end_point, profile, stop)?;
        if verify_green_fill {
            let observed = observe()?;
            if !matches(observed) {
                let requested = (f64::from(ratio) * 100.0).round();
                let observed = 100.0 * f64::from(observed) / f64::from(span);
                return Err(format!(
                    "Size slider: expected {requested:.0}% of the track, observed {observed:.0}%. No further strokes sent; recapture the slider before resuming."
                ));
            }
        }
        Ok(())
    }

    fn root_is_live(&self) -> bool {
        let Identity {
            root,
            process,
            process_sync,
            thread,
            thread_sync,
            created,
            ..
        } = self.0.as_ref();
        // SAFETY: IsWindow, GetAncestor, and GetWindowThreadProcessId only inspect User32 IDs.
        let window_ok = unsafe {
            IsWindow(root.hwnd()) != 0
                && Window::get(root.hwnd()) == Some(*root)
                && GetAncestor(root.hwnd(), GA_ROOT) == root.hwnd()
        };
        if !window_ok {
            return false;
        }
        if let Some(proc_handle) = process.as_ref() {
            let handle = proc_handle.as_raw_handle();
            // SAFETY: open handle, zero-timeout WaitForSingleObject cannot block.
            if *process_sync && unsafe { WaitForSingleObject(handle, 0) } != WAIT_TIMEOUT {
                return false;
            }
            if let Some(expected_created) = created
                && creation_time(handle) != Some(*expected_created)
            {
                return false;
            }
        }
        if let Some(thread_handle) = thread.as_ref() {
            let handle = thread_handle.as_raw_handle();
            // SAFETY: open handle, zero-timeout WaitForSingleObject cannot block.
            if *thread_sync && unsafe { WaitForSingleObject(handle, 0) } != WAIT_TIMEOUT {
                return false;
            }
            // SAFETY: thread handle was opened with THREAD_QUERY_LIMITED_INFORMATION.
            let tid_pid = unsafe { GetProcessIdOfThread(handle) };
            if tid_pid != 0 && tid_pid != root.process {
                return false;
            }
        }
        true
    }

    fn geometry_in_context(&self) -> Result<Geometry, String> {
        let root = self.0.root.hwnd();
        if !self.root_is_live() {
            return Err(CHANGED.into());
        }
        // SAFETY: these queries take a User32 identifier, not a dereferenced pointer.
        if unsafe { IsHungAppWindow(root) } != 0 {
            return Err("The target window is not responding.".into());
        }
        let visible = unsafe { IsWindowVisible(root) != 0 && IsIconic(root) == 0 };
        if !visible || is_cloaked(root) == Some(true) {
            return Err("The calibrated window is hidden or minimized.".into());
        }
        let client = client_geometry(root).ok_or("Could not read the target client geometry.")?;
        self.0.display.validate(
            windows::Win32::Foundation::HWND(root),
            (self.0.kind == TargetKind::Rust).then_some(client),
        )?;
        Ok(client)
    }

    fn check_ready(&self, geometry: Geometry, pressed: bool) -> Result<(), String> {
        let root = self.0.root;
        if self.geometry_in_context()? != geometry {
            return Err(GEOMETRY_CHANGED.into());
        }
        if root_ancestor(foreground()) != root.hwnd() {
            return Err(FOREGROUND.into());
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: info is writable and cbSize is initialized; root is an opaque HWND.
        if unsafe { GetGUIThreadInfo(root.thread, &mut info) } != 0 {
            if (!info.hwndActive.is_null() && root_ancestor(info.hwndActive) != root.hwnd())
                || unsafe { IsWindowEnabled(root.hwnd()) } == 0
            {
                return Err(FOREGROUND.into());
            }
            if info.flags
                & (GUI_INMENUMODE | GUI_INMOVESIZE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE)
                != 0
            {
                return Err("Close menus and finish moving or resizing before drawing.".into());
            }
        } else if unsafe { IsWindowEnabled(root.hwnd()) } == 0 {
            return Err(FOREGROUND.into());
        }
        if mouse_buttons_down(pressed) {
            return Err("Release the mouse buttons before using the calibrated target.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct VirtualScreen {
    origin: Point,
    size: Point,
}

impl VirtualScreen {
    fn read() -> Result<Self, String> {
        // SAFETY: all metric indices are valid. The caller selected physical DPI awareness.
        let screen = unsafe {
            Self {
                origin: [
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                ],
                size: [
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                ],
            }
        };
        if screen
            .size
            .into_iter()
            .any(|size| !(1..=65_536).contains(&size))
        {
            return Err(
                "The virtual screen cannot be addressed precisely with Windows pointer input."
                    .into(),
            );
        }
        Ok(screen)
    }

    fn normalize(self, point: Point) -> Result<Point, String> {
        let mut absolute = [0; 2];
        for axis in 0..2 {
            let offset = i64::from(point[axis]) - i64::from(self.origin[axis]);
            let size = i64::from(self.size[axis]);
            if !(0..size).contains(&offset) {
                return Err("The point is outside the virtual screen.".into());
            }
            // Address the center of the pixel's bucket in the 16-bit virtual desktop.
            absolute[axis] = ((offset * 65_536 + 32_768) / size) as i32;
        }
        Ok(absolute)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum HeldButton {
    None,
    Left,
    Right,
}

impl HeldButton {
    const fn from_left_pressed(pressed: bool) -> Self {
        if pressed { Self::Left } else { Self::None }
    }
}

/// Screen capture and checkpoint writes can outlast an entire Esc press.
/// Latch it independently, without registering a hotkey that would hide Esc from Rust.
pub(crate) fn with_escape_stop<T>(
    stop: &AtomicBool,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    use std::sync::mpsc::{self, RecvTimeoutError};

    thread::scope(|scope| {
        let (done, finished) = mpsc::channel::<()>();
        if key_down(VK_ESCAPE) {
            stop.store(true, Ordering::Release);
            return Err("Emergency stop requested.".into());
        }
        thread::Builder::new()
            .name("paint-escape".into())
            .spawn_scoped(scope, move || {
                while !stop.load(Ordering::Acquire) {
                    // SAFETY: VK_ESCAPE is a valid virtual key. Sample the held bit
                    // and also honor the recent-press bit if Windows provides it.
                    let state = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) };
                    if state < 0 || state & 1 != 0 {
                        stop.store(true, Ordering::Release);
                        break;
                    }
                    if finished.recv_timeout(Duration::from_millis(2))
                        != Err(RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                }
            })
            .map_err(|error| format!("Cannot start external painting worker: {error}"))?;
        let result = work();
        drop(done);
        result
    })
}

struct Pacing<'a> {
    root: HWND,
    geometry: Geometry,
    stop: &'a AtomicBool,
}

impl Pacing<'_> {
    fn check(&self, pressed: bool) -> Result<(), String> {
        self.check_with(HeldButton::from_left_pressed(pressed))
    }

    fn check_with(&self, held: HeldButton) -> Result<(), String> {
        self.check_except(held, None)
    }

    fn check_except(&self, held: HeldButton, modifier: Option<u16>) -> Result<(), String> {
        self.check_except_modifiers(
            held,
            modifier == Some(VK_CONTROL),
            modifier == Some(VK_SHIFT),
        )
    }

    fn check_target(
        &self,
        escape: bool,
        focused: bool,
        current: Option<Geometry>,
    ) -> Result<(), String> {
        if escape {
            self.stop.store(true, Ordering::Release);
            return Err("Emergency stop requested.".into());
        }
        if self.stop.load(Ordering::Acquire) {
            return Err("External drawing was stopped.".into());
        }
        if !focused {
            return Err(FOREGROUND.into());
        }
        if current != Some(self.geometry) {
            return Err(GEOMETRY_CHANGED.into());
        }
        Ok(())
    }

    fn check_except_modifiers(
        &self,
        held: HeldButton,
        allow_ctrl: bool,
        allow_shift: bool,
    ) -> Result<(), String> {
        self.check_target(
            key_down(VK_ESCAPE),
            root_ancestor(foreground()) == self.root,
            client_geometry(self.root),
        )?;
        if mouse_buttons_down_with(held)
            || [
                (VK_SHIFT, allow_shift),
                (VK_CONTROL, allow_ctrl),
                (VK_MENU, false),
                (VK_LWIN, false),
                (VK_RWIN, false),
            ]
            .into_iter()
            .any(|(key, allowed)| !allowed && key_down(key))
        {
            return Err("Release mouse buttons and modifier keys before drawing.".into());
        }
        Ok(())
    }

    fn check_near(&self, seg_a: Point, seg_b: Point, pressed: bool) -> Result<(), String> {
        self.check_near_with(seg_a, seg_b, HeldButton::from_left_pressed(pressed))
    }

    fn check_near_with(&self, seg_a: Point, seg_b: Point, held: HeldButton) -> Result<(), String> {
        self.check_with(held)?;
        check_cursor_path(physical_cursor()?, seg_a, seg_b)
    }

    fn send_move(&self, desktop: VirtualScreen, point: Point) -> Result<(), String> {
        let position = desktop.normalize(point)?;
        send_mouse(
            MOUSEEVENTF_MOVE
                | MOUSEEVENTF_ABSOLUTE
                | MOUSEEVENTF_VIRTUALDESK
                | MOUSEEVENTF_MOVE_NOCOALESCE,
            position,
        )
    }

    fn move_and_settle(
        &self,
        desktop: VirtualScreen,
        point: Point,
        pressed: bool,
        timeout: Duration,
    ) -> Result<(), String> {
        self.check(pressed)?;
        if cursor_within(physical_cursor()?, point, 0) {
            return Ok(());
        }
        self.send_move(desktop, point)?;
        let deadline = Instant::now() + timeout;
        loop {
            self.check(pressed)?;
            if cursor_within(physical_cursor()?, point, USER_OVERRIDE_TOLERANCE_PX) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("Windows did not move the pointer to the calibrated point.".into());
            }
            thread::yield_now();
        }
    }

    fn ensure_on_track(&self, prev_prev: Point, prev: Point, pressed: bool) -> Result<(), String> {
        self.ensure_on_track_with(prev_prev, prev, HeldButton::from_left_pressed(pressed))
    }

    fn ensure_on_track_with(
        &self,
        prev_prev: Point,
        prev: Point,
        held: HeldButton,
    ) -> Result<(), String> {
        self.check_with(held)?;
        let cursor = physical_cursor()?;
        if cursor_within(cursor, prev, USER_OVERRIDE_TOLERANCE_PX) {
            return Ok(());
        }
        if !cursor_on_segment(cursor, prev_prev, prev, USER_OVERRIDE_TOLERANCE_PX) {
            return Err(POINTER_MOVED.into());
        }
        let deadline = Instant::now() + CATCHUP_WAIT;
        loop {
            self.check_with(held)?;
            let cursor = physical_cursor()?;
            if cursor_within(cursor, prev, USER_OVERRIDE_TOLERANCE_PX) {
                return Ok(());
            }
            if !cursor_on_segment(cursor, prev_prev, prev, USER_OVERRIDE_TOLERANCE_PX) {
                return Err(POINTER_MOVED.into());
            }
            if Instant::now() >= deadline {
                return Err(POINTER_MOVED.into());
            }
            thread::yield_now();
        }
    }
}

fn wait_precise(duration: Duration, check: impl Fn() -> Result<(), String>) -> Result<(), String> {
    if duration.is_zero() {
        return check();
    }
    let deadline = Instant::now() + duration;
    loop {
        check()?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        if remaining > Duration::from_millis(2) {
            thread::sleep((remaining - Duration::from_millis(1)).min(INPUT_CHECK_INTERVAL));
        } else {
            thread::yield_now();
        }
    }
}

fn cursor_within(cursor: Point, target: Point, tolerance: i64) -> bool {
    (i64::from(cursor[0]) - i64::from(target[0])).abs() <= tolerance
        && (i64::from(cursor[1]) - i64::from(target[1])).abs() <= tolerance
}

fn check_cursor_path(cursor: Point, a: Point, b: Point) -> Result<(), String> {
    if !cursor_on_segment(cursor, a, b, USER_OVERRIDE_TOLERANCE_PX) {
        return Err(POINTER_MOVED.into());
    }
    Ok(())
}

fn cursor_on_segment(cursor: Point, a: Point, b: Point, tolerance: i64) -> bool {
    point_to_segment_sq(cursor, a, b) <= tolerance * tolerance
}

fn point_to_segment_sq(p: Point, a: Point, b: Point) -> i64 {
    let ax = i64::from(a[0]);
    let ay = i64::from(a[1]);
    let bx = i64::from(b[0]);
    let by = i64::from(b[1]);
    let px = i64::from(p[0]);
    let py = i64::from(p[1]);
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = abx * abx + aby * aby;
    if len_sq == 0 {
        let dx = px - ax;
        let dy = py - ay;
        return dx * dx + dy * dy;
    }
    let apx = px - ax;
    let apy = py - ay;
    let dot = (apx * abx + apy * aby).clamp(0, len_sq);
    let num_x = apx * len_sq - abx * dot;
    let num_y = apy * len_sq - aby * dot;
    let dist_sq_scaled = (num_x as i128) * (num_x as i128) + (num_y as i128) * (num_y as i128);
    let denom = (len_sq as i128) * (len_sq as i128);
    ((dist_sq_scaled + denom - 1) / denom) as i64
}

fn slider_point(start: Point, end: Point, ratio: f32) -> Point {
    let t = f64::from(ratio.clamp(0.0, 1.0));
    std::array::from_fn(|axis| {
        let s = f64::from(start[axis]);
        let e = f64::from(end[axis]);
        (s + (e - s) * t).round() as i32
    })
}

// Vision insets the first safe click by one column, but the ratio describes
// the entire fill. Interpolating between clicks selected Size 2.40 for a
// 2 px square at 1080p. A zero fill and the first column share a click point;
// distinguish them by readback and drag through the stop only for zero.
fn square_slider_target(
    start: Point,
    end: Point,
    client_left: i32,
    ratio: f32,
) -> (Point, i32, u32) {
    let left = slider_readback_left(start[0], client_left, 0);
    let span = left.abs_diff(end[0]);
    let offset = ((f64::from(span + 1) * f64::from(ratio)).round() as u32).min(span);
    (
        [(left + offset as i32).max(start[0]), start[1]],
        left,
        offset,
    )
}

fn slider_readback_left(click_start: i32, client_left: i32, offset: u32) -> i32 {
    if offset == 0 {
        click_start.saturating_sub(1).max(client_left)
    } else {
        click_start
    }
}

fn slider_fill_edge(strip: &RgbaImage) -> Option<u32> {
    // Measure the bright prefix only. Once the unfilled track begins, text or
    // other isolated green pixels cannot extend the measured fill.
    let support = strip.height() / 2 + 1;
    let mut track_columns = 0;
    let mut edge = 0;
    for x in 0..strip.width() {
        let (mut color, mut track) = (0, 0);
        for y in 0..strip.height() {
            let pixel = strip.get_pixel(x, y).0;
            color += u32::from(is_slider_fill_color(pixel));
            let [r, g, b, a] = pixel;
            track += u32::from(a >= 224 && g >= 24 && g.saturating_add(4) >= r && g >= b);
        }
        let visible = track >= support;
        track_columns += u32::from(visible);
        if x == edge {
            if !visible {
                return None;
            }
            edge += u32::from(color >= support);
        }
    }
    let span = strip.width() - 1;
    (track_columns >= strip.width() - span / 10).then_some(edge.min(span))
}

fn slider_position_matches(edge: u32, target: u32, span: u32) -> bool {
    if target == 0 || target == span {
        edge == target
    } else {
        edge != 0 && edge.abs_diff(target) <= 3
    }
}

fn orbit_magnitude(delta: Point) -> usize {
    delta[0].unsigned_abs().max(delta[1].unsigned_abs()) as usize
}

fn rotation_step_point(start: Point, end: Point, step: usize, steps: usize) -> Point {
    if steps == 0 {
        return start;
    }
    let step = step.min(steps) as i64;
    let total = steps as i64;
    let dx = i64::from(end[0]) - i64::from(start[0]);
    let dy = i64::from(end[1]) - i64::from(start[1]);
    [
        (i64::from(start[0]) + (dx * step + (total / 2) * dx.signum()) / total) as i32,
        (i64::from(start[1]) + (dy * step + (total / 2) * dy.signum()) / total) as i32,
    ]
}

struct KeyHold(u16);

impl KeyHold {
    fn send(scan: u16, up: bool) -> Result<(), String> {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wScan: scan,
                    dwFlags: KEYEVENTF_SCANCODE | if up { KEYEVENTF_KEYUP } else { 0 },
                    ..Default::default()
                },
            },
        };
        // SAFETY: the initialized keyboard member matches the type and lives through SendInput.
        if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1 {
            Ok(())
        } else {
            Err("Windows rejected camera input.".into())
        }
    }

    fn press(scan: u16) -> Result<Self, String> {
        Self::send(scan, false)?;
        Ok(Self(scan))
    }

    fn release(mut self) -> Result<(), String> {
        Self::send(self.0, true)?;
        self.0 = 0;
        Ok(())
    }
}

impl Drop for KeyHold {
    fn drop(&mut self) {
        if self.0 != 0 {
            let _ = Self::send(self.0, true);
        }
    }
}

struct MouseHold<F: FnMut() -> Result<(), String>> {
    active: bool,
    release: F,
}

fn press_mouse(right: bool) -> Result<MouseHold<impl FnMut() -> Result<(), String>>, String> {
    let (down_flag, up_flag) = if right {
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
    } else {
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
    };
    send_mouse(down_flag, [0; 2])?;
    Ok(MouseHold {
        active: true,
        release: move || send_mouse(up_flag, [0; 2]),
    })
}

impl<F: FnMut() -> Result<(), String>> MouseHold<F> {
    fn finish(mut self, result: Result<(), String>) -> Result<(), String> {
        // Keep Drop armed if Windows rejected the release. Never retry the stroke.
        let Err(release) = (self.release)() else {
            self.active = false;
            return result;
        };
        match result {
            Ok(()) => Err(format!(
                "Could not release the Windows mouse button: {release}"
            )),
            Err(error) => Err(format!(
                "{error} Could not release the Windows mouse button: {release}"
            )),
        }
    }
}

impl<F: FnMut() -> Result<(), String>> Drop for MouseHold<F> {
    fn drop(&mut self) {
        if self.active {
            let _ = (self.release)();
        }
    }
}

fn send_mouse(flags: MOUSE_EVENT_FLAGS, delta: Point) -> Result<(), String> {
    send_mouse_data(flags, delta, 0)
}

fn send_mouse_data(flags: MOUSE_EVENT_FLAGS, [dx, dy]: Point, data: u32) -> Result<(), String> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    // SAFETY: INPUT has a matching mouse union member, valid size, and lives through the call.
    let error = unsafe {
        SetLastError(ERROR_SUCCESS);
        if SendInput(1, &input, size_of::<INPUT>() as i32) == 1 {
            return Ok(());
        }
        GetLastError()
    };
    if error == ERROR_SUCCESS {
        Err("Windows rejected pointer input.".into())
    } else {
        Err(format!("Windows rejected pointer input (error {error})."))
    }
}

fn validate_capture_size([w, h]: [u32; 2]) -> Result<(), String> {
    if w == 0 || h == 0 || w > MAX_CAPTURE_DIM || h > MAX_CAPTURE_DIM {
        return Err("Capture dimensions are empty or exceed the maximum supported size.".into());
    }
    if u64::from(w) * u64::from(h) > MAX_CAPTURE_PIXELS {
        return Err("Capture area exceeds the maximum pixel budget.".into());
    }
    Ok(())
}

struct ScreenDc(HDC);

impl ScreenDc {
    fn acquire() -> Result<Self, String> {
        // SAFETY: NULL requests the screen DC; released in Drop on the same thread.
        let dc = unsafe { GetDC(null_mut()) };
        if dc.is_null() {
            Err("Could not acquire screen device context.".into())
        } else {
            Ok(Self(dc))
        }
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: self.0 was returned by GetDC(null_mut()).
        unsafe { ReleaseDC(null_mut(), self.0) };
    }
}

struct CompatibleDc(HDC);

impl CompatibleDc {
    fn create(reference: HDC) -> Result<Self, String> {
        // SAFETY: reference is a valid screen HDC.
        let dc = unsafe { CreateCompatibleDC(reference) };
        if dc.is_null() {
            Err("Could not create memory device context.".into())
        } else {
            Ok(Self(dc))
        }
    }
}

impl Drop for CompatibleDc {
    fn drop(&mut self) {
        // SAFETY: self.0 was created by CreateCompatibleDC.
        unsafe { DeleteDC(self.0) };
    }
}

struct CompatibleBitmap(HBITMAP);

impl CompatibleBitmap {
    fn create(reference: HDC, w: i32, h: i32) -> Result<Self, String> {
        // SAFETY: reference is a valid screen HDC and dimensions are validated positive.
        let bmp = unsafe { CreateCompatibleBitmap(reference, w, h) };
        if bmp.is_null() {
            Err("Could not allocate capture bitmap.".into())
        } else {
            Ok(Self(bmp))
        }
    }
}

impl Drop for CompatibleBitmap {
    fn drop(&mut self) {
        // SAFETY: self.0 was created by CreateCompatibleBitmap and is deselected first.
        unsafe { DeleteObject(self.0 as HGDIOBJ) };
    }
}

struct SelectedObject {
    dc: HDC,
    previous: HGDIOBJ,
}

impl SelectedObject {
    fn select(dc: HDC, obj: HGDIOBJ) -> Result<Self, String> {
        // SAFETY: dc and obj are valid GDI handles on this thread.
        let previous = unsafe { SelectObject(dc, obj) };
        if previous.is_null() {
            Err("Could not select capture bitmap into memory DC.".into())
        } else {
            Ok(Self { dc, previous })
        }
    }
}

impl Drop for SelectedObject {
    fn drop(&mut self) {
        // SAFETY: restores the DC's original GDI object before bitmap destruction.
        unsafe { SelectObject(self.dc, self.previous) };
    }
}

fn bitblt_screen(origin: Point, size: [u32; 2]) -> Result<RgbaImage, String> {
    let screen = ScreenDc::acquire()?;
    bitblt_rgba(screen.0, origin, size)
}

fn bitblt_rgba(source: HDC, [x, y]: Point, [w, h]: [u32; 2]) -> Result<RgbaImage, String> {
    let mem = CompatibleDc::create(source)?;
    let bitmap = CompatibleBitmap::create(source, w as i32, h as i32)?;
    let selected = SelectedObject::select(mem.0, bitmap.0 as HGDIOBJ)?;
    // SAFETY: source is live on this thread; the destination bitmap has the requested size.
    let ok = unsafe { BitBlt(mem.0, 0, 0, w as i32, h as i32, source, x, y, SRCCOPY) };
    drop(selected);
    if ok == 0 {
        return Err("BitBlt screen capture failed.".into());
    }
    read_dib_rgba(source, bitmap.0, w, h)
}

fn print_window_client(hwnd: HWND, [w, h]: [u32; 2]) -> Result<RgbaImage, String> {
    let screen = ScreenDc::acquire()?;
    let mem = CompatibleDc::create(screen.0)?;
    let bitmap = CompatibleBitmap::create(screen.0, w as i32, h as i32)?;
    let selected = SelectedObject::select(mem.0, bitmap.0 as HGDIOBJ)?;
    // SAFETY: hwnd is a live window, mem.0 has a matching client-sized bitmap selected.
    let ok = unsafe { PrintWindow(hwnd, mem.0, PW_CLIENTONLY | PW_RENDERFULLCONTENT) };
    drop(selected);
    if ok == 0 {
        return Err("PrintWindow capture failed.".into());
    }
    read_dib_rgba_checked(screen.0, bitmap.0, w, h)
}

fn read_dib_rgba(dc: HDC, bitmap: HBITMAP, w: u32, h: u32) -> Result<RgbaImage, String> {
    let mut buf = read_dib_bgra(dc, bitmap, w, h)?;
    bgra_to_rgba(&mut buf);
    RgbaImage::from_raw(w, h, buf).ok_or_else(|| "Invalid capture image dimensions.".into())
}

fn read_dib_rgba_checked(dc: HDC, bitmap: HBITMAP, w: u32, h: u32) -> Result<RgbaImage, String> {
    let mut buf = read_dib_bgra(dc, bitmap, w, h)?;
    if is_uniform_bgra_rgb(&buf) {
        return Err("Window capture returned a blank or uniform surface.".into());
    }
    bgra_to_rgba(&mut buf);
    RgbaImage::from_raw(w, h, buf).ok_or_else(|| "Invalid capture image dimensions.".into())
}

fn is_uniform_bgra_rgb(buf: &[u8]) -> bool {
    let mut chunks = buf.as_chunks::<4>().0.iter();
    let Some(&[b0, g0, r0, _]) = chunks.next() else {
        return true;
    };
    chunks.all(|&[b, g, r, _]| b == b0 && g == g0 && r == r0)
}

fn read_dib_bgra(dc: HDC, bitmap: HBITMAP, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w as i32;
    bmi.bmiHeader.biHeight = -(h as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    // SAFETY: bitmap is deselected, buf has exact capacity for w*h*4 BGRA bytes, bmi is top-down.
    let lines = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            h,
            buf.as_mut_ptr().cast(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines != h as i32 {
        return Err("GetDIBits failed to read captured pixels.".into());
    }
    Ok(buf)
}

fn bgra_to_rgba(buf: &mut [u8]) {
    for px in buf.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
}

fn crop_rgba(source: &RgbaImage, [ox, oy]: [u32; 2], [w, h]: [u32; 2]) -> RgbaImage {
    image::imageops::crop_imm(source, ox, oy, w, h).to_image()
}

fn is_monitor_window(hwnd: HWND) -> bool {
    matches!(
        read_window_title(hwnd).as_str(),
        "Монитор WipeInk" | "WipeInk Monitor"
    )
}

/// Checks only WipeInk's own windows above `root` during capture.
/// When `ignore_monitor` is set (for live Rust watchdog captures), skips the compact
/// always-on-top session monitor HUD so it does not self-block `BitBlt` while the
/// watchdog still validates the palette, slider, and brush controls directly on pixels.
fn own_window_overlaps(root: HWND, origin: Point, size: [u32; 2], ignore_monitor: bool) -> bool {
    // SAFETY: GetCurrentProcessId has no pointer arguments.
    let own_pid = unsafe { GetCurrentProcessId() };
    let right = i64::from(origin[0]) + i64::from(size[0]);
    let bottom = i64::from(origin[1]) + i64::from(size[1]);
    let mut window = root;
    for _ in 0..64 {
        // SAFETY: non-blocking User32 state queries.
        unsafe {
            window = GetWindow(window, GW_HWNDPREV);
            if window.is_null() {
                return false;
            }
            if IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
                continue;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid != own_pid {
                continue;
            }
            if ignore_monitor && is_monitor_window(window) {
                continue;
            }
            let mut rect = RECT::default();
            if GetWindowRect(window, &mut rect) == 0 {
                continue;
            }
            if i64::from(rect.left) < right
                && i64::from(rect.right) > i64::from(origin[0])
                && i64::from(rect.top) < bottom
                && i64::from(rect.bottom) > i64::from(origin[1])
            {
                return true;
            }
        }
    }
    false
}

fn current_process_id() -> u32 {
    // SAFETY: GetCurrentProcessId takes no pointers or buffers.
    unsafe { GetCurrentProcessId() }
}

#[allow(dead_code)]
struct EnumWindowsState {
    own_pid: u32,
    candidates: Vec<WindowCandidate>,
}

#[allow(dead_code)]
unsafe extern "system" fn collect_window_candidate(hwnd: HWND, lparam: LPARAM) -> i32 {
    if hwnd.is_null() {
        return 1;
    }
    // SAFETY: lparam was created from &mut EnumWindowsState for the duration of EnumWindows.
    let state = unsafe { &mut *(lparam as *mut EnumWindowsState) };
    // SAFETY: User32 queries operate on opaque window handles without dereferencing pointers.
    let visible = unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
    if !visible || is_cloaked(hwnd) == Some(true) {
        return 1;
    }
    // SAFETY: GetAncestor validates and traverses the window's parent chain.
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return 1;
    }
    let Some(win) = Window::get(hwnd) else {
        return 1;
    };
    if win.process == state.own_pid {
        return 1;
    }
    if is_class(hwnd, "Progman") {
        return 1;
    }
    let mut rect = RECT::default();
    // SAFETY: rect is writable local storage.
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return 1;
    }
    if rect.right < MIN_PICKER_WIDTH || rect.bottom < MIN_PICKER_HEIGHT {
        return 1;
    }

    let title = read_window_title(hwnd);
    let (process, _) = open_process_optional(win.process);
    let process_name = process
        .as_ref()
        .and_then(|handle| process_exe_name(handle.as_raw_handle()))
        .unwrap_or_default();
    if title.is_empty() && process_name.is_empty() {
        return 1;
    }
    let exe_opt = (!process_name.is_empty()).then_some(process_name.as_str());
    let (kind, _) = classify_target(hwnd, exe_opt, &title);

    state.candidates.push(WindowCandidate {
        hwnd: hwnd as isize,
        kind,
        title,
        process_name,
        size: [rect.right as u32, rect.bottom as u32],
    });
    1
}

#[allow(dead_code)]
fn sort_window_candidates(candidates: &mut [WindowCandidate]) {
    candidates.sort_by_key(|candidate| match candidate.kind {
        TargetKind::Rust => 0_u8,
        TargetKind::Paint => 1_u8,
        TargetKind::Custom => 2_u8,
    });
}

#[allow(dead_code)]
struct OwnWindowSearch {
    own_pid: u32,
    found: HWND,
}

#[allow(dead_code)]
fn own_root_hwnd(hwnd: HWND, own_pid: u32) -> Option<HWND> {
    if hwnd.is_null() {
        return None;
    }
    let root = root_ancestor(hwnd);
    let win = Window::get(root)?;
    if win.process != own_pid {
        return None;
    }
    // SAFETY: opaque HWND visibility checks.
    let visible = unsafe { IsWindowVisible(root) != 0 && IsIconic(root) == 0 };
    visible.then_some(root)
}

#[allow(dead_code)]
unsafe extern "system" fn find_own_window_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    if hwnd.is_null() {
        return 1;
    }
    // SAFETY: lparam was created from &mut OwnWindowSearch for the duration of EnumWindows.
    let state = unsafe { &mut *(lparam as *mut OwnWindowSearch) };
    if let Some(root) = own_root_hwnd(hwnd, state.own_pid) {
        state.found = root;
        return 0;
    }
    1
}

#[allow(dead_code)]
fn bring_to_foreground(hwnd: HWND) -> bool {
    // SAFETY: hwnd is a validated live root HWND.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let mut switched = SetForegroundWindow(hwnd) != 0;
        if switched && root_ancestor(foreground()) == hwnd {
            return true;
        }
        if switched {
            thread::sleep(Duration::from_millis(10));
            if root_ancestor(foreground()) == hwnd {
                return true;
            }
        }
        let fg = foreground();
        let fg_tid = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, null_mut())
        };
        let cur_tid = GetCurrentThreadId();
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        BringWindowToTop(hwnd);
        switched = SetForegroundWindow(hwnd) != 0 || switched;
        if attached {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
        if root_ancestor(foreground()) == hwnd {
            return true;
        }
        let deadline = Instant::now() + Duration::from_millis(40);
        while Instant::now() < deadline {
            if root_ancestor(foreground()) == hwnd {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        switched
    }
}

fn foreground() -> HWND {
    // SAFETY: no inputs or out parameters.
    unsafe { GetForegroundWindow() }
}

fn root_ancestor(hwnd: HWND) -> HWND {
    if hwnd.is_null() {
        return hwnd;
    }
    // SAFETY: GetAncestor returns the root window for an opaque HWND.
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_null() { hwnd } else { root }
}

fn physical_cursor() -> Result<Point, String> {
    let mut cursor = POINT::default();
    // SAFETY: cursor is a valid out parameter; no system input state is changed.
    if unsafe { GetPhysicalCursorPos(&mut cursor) } == 0 {
        return Err("Could not read the physical cursor position.".into());
    }
    Ok([cursor.x, cursor.y])
}

fn mouse_buttons_down(own_left_down: bool) -> bool {
    mouse_buttons_down_with(HeldButton::from_left_pressed(own_left_down))
}

fn mouse_buttons_down_with(held: HeldButton) -> bool {
    (held != HeldButton::Left && key_down(VK_LBUTTON))
        || (held != HeldButton::Right && key_down(VK_RBUTTON))
        || [VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
            .into_iter()
            .any(key_down)
}

fn key_down(key: u16) -> bool {
    // SAFETY: callers supply valid virtual keys. Only the high bit reports the current state.
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

fn open_process_optional(pid: u32) -> (Option<OwnedHandle>, bool) {
    // SAFETY: only limited query/sync access requested; gracefully returns None if blocked (e.g. EAC).
    unsafe {
        let full = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if !full.is_null() {
            return (Some(OwnedHandle::from_raw_handle(full)), true);
        }
        let query = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !query.is_null() {
            return (Some(OwnedHandle::from_raw_handle(query)), false);
        }
        (None, false)
    }
}

fn open_thread_optional(tid: u32) -> (Option<OwnedHandle>, bool) {
    // SAFETY: only limited query/sync access requested; gracefully returns None if blocked.
    unsafe {
        let full = OpenThread(
            THREAD_QUERY_LIMITED_INFORMATION | THREAD_SYNCHRONIZE,
            0,
            tid,
        );
        if !full.is_null() {
            return (Some(OwnedHandle::from_raw_handle(full)), true);
        }
        let query = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, tid);
        if !query.is_null() {
            return (Some(OwnedHandle::from_raw_handle(query)), false);
        }
        (None, false)
    }
}

fn is_class(hwnd: HWND, expected: &str) -> bool {
    let mut class = [0u16; 128];
    // SAFETY: class is a writable UTF-16 buffer with the specified capacity.
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    len > 0
        && class[..len as usize]
            .iter()
            .copied()
            .eq(expected.encode_utf16())
}

fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: buf is writable UTF-16 storage of length 256.
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
        .trim()
        .to_owned()
}

fn creation_time(process: HANDLE) -> Option<u64> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: process is an open query handle; all four times have separate valid storage.
    (unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) } != 0)
        .then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn process_exe_name(process: HANDLE) -> Option<String> {
    let mut image = [0u16; MAX_PATH as usize];
    let mut image_len = image.len() as u32;
    // SAFETY: process is a query handle; image and image_len are valid outputs.
    if unsafe { QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut image_len) } == 0 {
        return None;
    }
    let full = String::from_utf16(&image[..image_len as usize]).ok()?;
    Path::new(&full)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
}

fn classify_target(hwnd: HWND, exe_name: Option<&str>, title: &str) -> (TargetKind, String) {
    let is_rust_exe = exe_name.is_some_and(|exe| {
        exe.eq_ignore_ascii_case("RustClient.exe") || exe.eq_ignore_ascii_case("Rust.exe")
    });
    let is_paint_exe = exe_name.is_some_and(|exe| exe.eq_ignore_ascii_case("mspaint.exe"));
    let is_unity = is_class(hwnd, "UnityWndClass");
    let is_paint_class = is_class(hwnd, "MSPaintApp");

    if is_paint_class || is_paint_exe {
        return (TargetKind::Paint, "Microsoft Paint".to_owned());
    }
    if is_rust_exe || (is_unity && title.eq_ignore_ascii_case("Rust")) {
        return (TargetKind::Rust, "Rust".to_owned());
    }
    let label = if !title.is_empty() {
        title.to_owned()
    } else if let Some(exe) = exe_name {
        exe.to_owned()
    } else {
        "External window".to_owned()
    };
    (TargetKind::Custom, label)
}

struct DpiScope(DPI_AWARENESS_CONTEXT);

impl DpiScope {
    fn physical() -> Result<Self, String> {
        // SAFETY: enter the physical DPI context for this thread only.
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        (!previous.is_null())
            .then(|| Self(previous))
            .ok_or_else(|| "Could not read physical Windows client coordinates.".into())
    }
}

impl Drop for DpiScope {
    fn drop(&mut self) {
        // SAFETY: restores an OS-returned context on the same thread that entered it.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

fn client_geometry(hwnd: HWND) -> Option<Geometry> {
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: called in the physical DPI scope, with writable locals and only an opaque HWND.
    let dpi = unsafe {
        if GetClientRect(hwnd, &mut client) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        GetDpiForWindow(hwnd)
    };
    (client.right > 0 && client.bottom > 0 && dpi != 0).then_some(Geometry {
        origin: [origin.x, origin.y],
        size: [client.right as u32, client.bottom as u32],
        dpi,
    })
}

fn is_cloaked(hwnd: HWND) -> Option<bool> {
    let mut cloaked = 0u32;
    // SAFETY: DWMWA_CLOAKED returns a DWORD in the supplied, correctly sized buffer.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    (result >= 0).then_some(cloaked != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_pointer_mapping_addresses_negative_and_last_pixels() {
        let screen = VirtualScreen {
            origin: [-1_920, -120],
            size: [3_840, 1_200],
        };
        for point in [[-1_920, -120], [-1, -1], [0, 0], [1_919, 1_079]] {
            let absolute = screen.normalize(point).unwrap();
            let landed: Point = std::array::from_fn(|axis| {
                screen.origin[axis] + absolute[axis] * screen.size[axis] / 65_536
            });
            assert_eq!(landed, point);
        }
        assert!(screen.normalize([1_920, 0]).is_err());
        assert!(screen.normalize([-1_921, 0]).is_err());
    }

    #[test]
    fn physical_pixels_survive_mixed_desktop_layouts() {
        for (origin, size) in [
            ([-1920, -180], [4480, 1620]),
            ([-3840, -2160], [7280, 3600]),
            ([0, -1080], [3840, 3240]),
        ] {
            let screen = VirtualScreen { origin, size };
            for axis in 0..2 {
                for offset in 0..size[axis] {
                    let mut point = origin;
                    point[axis] += offset;
                    let absolute = screen.normalize(point).unwrap();
                    assert_eq!(absolute[axis] * size[axis] / 65_536, offset);
                }
            }
        }
        let output = Geometry {
            origin: [-3840, -240],
            size: [3840, 2160],
            dpi: 144,
        };
        assert!(output.contains_rect([-1920, 0], [1920, 1080]));
        assert!(!output.contains_rect([-1919, 0], [1920, 1080]));
        assert!(!output.contains_rect([-3840, -241], [3840, 2160]));
    }

    #[test]
    fn sdr_bitblt_reads_each_channel_top_down_without_losing_highlights() {
        use windows_sys::Win32::Graphics::Gdi::SetPixelV;

        // A private memory DC exercises the GDI path without reading the desktop.
        let screen = ScreenDc::acquire().unwrap();
        let src = CompatibleDc::create(screen.0).unwrap();
        let bitmap = CompatibleBitmap::create(screen.0, 256, 2).unwrap();
        let _selected = SelectedObject::select(src.0, bitmap.0 as HGDIOBJ).unwrap();
        let rgb = |x: u8, y| {
            if y == 0 {
                [x, 255 - x, 255]
            } else {
                [247, x, x]
            }
        };
        for y in 0..2 {
            for x in 0..=255_u8 {
                let [r, g, b] = rgb(x, y);
                // SAFETY: the selected source bitmap spans all of these points.
                assert_ne!(
                    unsafe { SetPixelV(src.0, i32::from(x), y, u32::from_le_bytes([r, g, b, 0])) },
                    0
                );
            }
        }
        let frame = bitblt_rgba(src.0, [0, 0], [256, 2]).unwrap();
        for (x, y, p) in frame.enumerate_pixels() {
            let [r, g, b] = rgb(x as u8, y as i32);
            assert_eq!(p.0, [r, g, b, 255]);
        }
    }

    #[test]
    fn geometry_contains_points_and_subrects() {
        let geo = Geometry {
            origin: [-100, 50],
            size: [800, 600],
            dpi: 96,
        };
        assert!(geo.contains([-100, 50]));
        assert!(geo.contains([699, 649]));
        assert!(!geo.contains([700, 50]));
        assert!(!geo.contains([-101, 50]));

        assert!(geo.contains_rect([-100, 50], [800, 600]));
        assert!(geo.contains_rect([0, 100], [100, 200]));
        assert!(!geo.contains_rect([0, 100], [0, 200]));
        assert!(!geo.contains_rect([601, 100], [100, 100]));
    }

    #[test]
    fn interruption_during_motion_only_releases_the_button() {
        let geometry = Geometry {
            origin: [-100, 50],
            size: [800, 600],
            dpi: 96,
        };
        let stop = AtomicBool::new(false);
        let pacing = Pacing {
            root: std::ptr::null_mut(),
            geometry,
            stop: &stop,
        };
        let scaled = Geometry {
            dpi: 120,
            ..geometry
        };
        let interrupted = |blocked, reason: &str| {
            let mut releases = 0;
            let button = MouseHold {
                active: true,
                release: || {
                    releases += 1;
                    Ok(())
                },
            };
            assert_eq!(button.finish(blocked).unwrap_err(), reason);
            assert_eq!(releases, 1);
        };
        interrupted(
            pacing.check_target(false, false, Some(geometry)),
            FOREGROUND,
        );
        interrupted(
            pacing.check_target(false, true, Some(scaled)),
            GEOMETRY_CHANGED,
        );
        interrupted(pacing.check_target(false, true, None), GEOMETRY_CHANGED);
        interrupted(
            check_cursor_path([50, 113], [0, 100], [100, 100]),
            POINTER_MOVED,
        );
        interrupted(
            check_cursor_path([50, 100], [100, 100], [100, 100]),
            POINTER_MOVED,
        );
        interrupted(
            pacing.check_target(true, true, Some(geometry)),
            "Emergency stop requested.",
        );
        interrupted(
            pacing.check_target(false, true, Some(geometry)),
            "External drawing was stopped.",
        );
    }

    #[test]
    fn rejected_release_keeps_cleanup_armed_without_losing_the_motion_error() {
        let mut releases = 0;
        let button = MouseHold {
            active: true,
            release: || {
                releases += 1;
                if releases == 1 {
                    Err("release rejected".into())
                } else {
                    Ok(())
                }
            },
        };
        let error = button.finish(Err(POINTER_MOVED.into())).unwrap_err();
        assert_eq!(releases, 2);
        assert!(error.contains(POINTER_MOVED));
        assert!(error.contains("release rejected"));
    }

    #[test]
    fn point_to_segment_sq_detects_user_grab_outside_tolerance() {
        assert_eq!(point_to_segment_sq([150, 100], [100, 100], [200, 100]), 0);
        assert!(cursor_on_segment([150, 110], [100, 100], [200, 100], 12));
        assert!(!cursor_on_segment([150, 113], [100, 100], [200, 100], 12));
        assert!(!cursor_on_segment([80, 100], [100, 100], [200, 100], 12));
        assert!(cursor_on_segment([105, 105], [100, 100], [100, 100], 12));
    }

    #[test]
    fn slider_ratio_clamps_and_interpolates_endpoints() {
        assert_eq!(slider_point([100, 50], [300, 50], -0.5), [100, 50]);
        assert_eq!(slider_point([100, 50], [300, 50], 0.0), [100, 50]);
        assert_eq!(slider_point([100, 50], [300, 50], 0.5), [200, 50]);
        assert_eq!(slider_point([100, 50], [300, 50], 1.5), [300, 50]);
    }

    #[test]
    fn square_tiles_use_the_nearest_fill_column_including_the_left_inset() {
        for (start, span, scale, column) in [(1649, 186, 1.0, 2), (-362, 249, 4.0 / 3.0, 1)] {
            let a = [start, 383];
            let b = [start + span, 383];
            let target = |ratio| square_slider_target(a, b, -1920, ratio);
            let ratio = (2.0 - scale) / (99.0 * scale);
            let (click, left, fill) = target(ratio);
            assert_eq!(fill, column);
            assert_eq!(click[0], start - 1 + column as i32);
            assert_eq!(left, start - 1);
            assert_eq!(target(0.0), (a, left, 0));
            assert_eq!(target(1.0), (b, left, span as u32 + 1));
        }
    }

    #[test]
    fn minimum_brush_rejects_a_single_green_column_before_the_click_point() {
        let start = 1649;
        let left = slider_readback_left(start, 0, 0);
        let strip = RgbaImage::from_fn(187, 11, |x, _| {
            image::Rgba(if left + (x as i32) == 1648 {
                [115, 140, 68, 255]
            } else {
                [71, 83, 53, 255]
            })
        });
        assert!(!slider_position_matches(
            slider_fill_edge(&strip).unwrap(),
            0,
            186
        ));
        assert_eq!(slider_readback_left(-1920, -1920, 0), -1920);
    }

    #[test]
    fn slider_readback_requires_visible_fill_and_ignores_disconnected_bright_pixels() {
        const WIDTH: u32 = 188;
        let strip = |filled, bright_suffix| {
            RgbaImage::from_fn(WIDTH, 11, |x, y| {
                image::Rgba(
                    if x < filled || (bright_suffix && x >= WIDTH - 6 && y < 8) {
                        [132, 164, 75, 255]
                    } else {
                        [71, 83, 53, 255]
                    },
                )
            })
        };
        let span = WIDTH - 1;
        let edge = |filled| slider_fill_edge(&strip(filled, false)).unwrap();
        assert!(slider_position_matches(edge(0), 0, span));
        assert!(!slider_position_matches(edge(0), 1, span));
        assert!(!slider_position_matches(edge(1), 0, span));
        assert!(slider_position_matches(edge(152), 152, span));
        assert!(!slider_position_matches(edge(WIDTH - 2), span, span));
        assert!(slider_position_matches(edge(WIDTH), span, span));

        // A two-pixel empty gap is enough: the previous reader bridged it to
        // the bright suffix and reported a false maximum.
        let interrupted = slider_fill_edge(&strip(WIDTH - 8, true)).unwrap();
        assert_eq!(interrupted, WIDTH - 8);
        assert!(!slider_position_matches(interrupted, span, span));

        // A covered first column must not turn a full brush into a false minimum.
        let covered = RgbaImage::from_fn(WIDTH, 11, |x, _| {
            image::Rgba(if x == 0 {
                [21, 21, 12, 255]
            } else {
                [132, 164, 75, 255]
            })
        });
        assert_eq!(slider_fill_edge(&covered), None);
    }

    #[test]
    fn speed_profile_presets_and_from_frame() {
        let turbo = SpeedProfile::preset(SpeedPreset::Turbo);
        let fast = SpeedProfile::preset(SpeedPreset::Fast);
        let balanced = SpeedProfile::preset(SpeedPreset::Balanced);
        let safe = SpeedProfile::preset(SpeedPreset::Safe);
        assert!(turbo.step_px > fast.step_px && fast.step_px > balanced.step_px);
        assert!(balanced.step_px > safe.step_px);
        assert!(turbo.press_dwell <= fast.press_dwell);
        assert_eq!(SpeedProfile::from_frame(Duration::from_millis(2)), turbo);
        assert_eq!(SpeedProfile::from_frame(Duration::from_millis(8)), fast);
    }

    #[test]
    fn bgra_to_rgba_swaps_channels_and_forces_opaque_alpha() {
        let mut raw = [10_u8, 20, 30, 0, 200, 150, 100, 42];
        bgra_to_rgba(&mut raw);
        assert_eq!(raw, [30, 20, 10, 255, 100, 150, 200, 255]);
    }

    #[test]
    fn uniform_bgra_rgb_detects_all_black_and_solid_frames() {
        assert!(is_uniform_bgra_rgb(&[]));
        assert!(is_uniform_bgra_rgb(&[0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(is_uniform_bgra_rgb(&[0, 0, 0, 255, 0, 0, 0, 255]));
        assert!(is_uniform_bgra_rgb(&[12, 34, 56, 255, 12, 34, 56, 0]));
        assert!(!is_uniform_bgra_rgb(&[0, 0, 0, 255, 1, 0, 0, 255]));
    }

    #[test]
    fn sort_window_candidates_orders_rust_then_paint_then_custom() {
        let make = |hwnd, kind, title: &str| WindowCandidate {
            hwnd,
            kind,
            title: title.to_owned(),
            process_name: String::new(),
            size: [800, 600],
        };
        let mut list = vec![
            make(1, TargetKind::Custom, "Browser"),
            make(2, TargetKind::Paint, "Untitled - Paint"),
            make(3, TargetKind::Custom, "Notes"),
            make(4, TargetKind::Rust, "Rust"),
            make(5, TargetKind::Paint, "Second - Paint"),
        ];
        sort_window_candidates(&mut list);
        let ordered: Vec<(isize, TargetKind)> = list.iter().map(|c| (c.hwnd, c.kind)).collect();
        assert_eq!(
            ordered,
            vec![
                (4, TargetKind::Rust),
                (2, TargetKind::Paint),
                (5, TargetKind::Paint),
                (1, TargetKind::Custom),
                (3, TargetKind::Custom),
            ]
        );
    }

    #[test]
    fn from_hwnd_rejects_null_and_list_windows_enforces_min_size() {
        assert!(DesktopTarget::from_hwnd(0).is_err());
        for candidate in list_windows() {
            assert_ne!(candidate.hwnd, 0);
            assert!(candidate.size[0] >= MIN_PICKER_WIDTH as u32);
            assert!(candidate.size[1] >= MIN_PICKER_HEIGHT as u32);
        }
    }

    #[test]
    fn geometry_client_to_screen_handles_multi_monitor_origins() {
        let geo = Geometry {
            origin: [-1920, 120],
            size: [1920, 1080],
            dpi: 96,
        };
        assert_eq!(geo.client_to_screen([0.0, 0.0]), [-1920, 120]);
        assert_eq!(geo.client_to_screen([100.4, 50.6]), [-1820, 171]);
    }

    #[test]
    fn viewport_rotation_packets_preserve_both_relative_axes() {
        for delta in [[640, 0], [-505, 235], [0, -318]] {
            let steps = orbit_magnitude(delta).div_ceil(ORBIT_PACKET_COUNTS);
            let mut last = [0; 2];
            for step in 1..=steps {
                let next = rotation_step_point([0; 2], delta, step, steps);
                let packet = std::array::from_fn(|i| next[i] - last[i]);
                assert!(orbit_magnitude(packet) <= ORBIT_PACKET_COUNTS);
                for i in 0..2 {
                    assert!(packet[i] == 0 || packet[i].signum() == delta[i].signum());
                }
                last = next;
            }
            assert_eq!(last, delta);
        }
    }

    #[test]
    fn speed_preset_profile_and_timing_ms_match_constants() {
        for preset in [
            SpeedPreset::Turbo,
            SpeedPreset::Fast,
            SpeedPreset::Balanced,
            SpeedPreset::Safe,
        ] {
            assert_eq!(preset.profile(), SpeedProfile::preset(preset));
            let timing = preset.timing_ms();
            let profile = preset.profile();
            assert_eq!(timing.step_px, profile.step_px);
            assert_eq!(timing.move_delay_ms, profile.move_delay.as_millis() as f64);
            assert_eq!(
                timing.press_dwell_ms,
                profile.press_dwell.as_millis() as f64
            );
            assert_eq!(timing.step_dwell_ms, profile.step_dwell.as_millis() as f64);
            assert_eq!(
                timing.release_dwell_ms,
                profile.release_dwell.as_millis() as f64
            );
            assert_eq!(
                timing.click_dwell_ms,
                profile.click_dwell.as_millis() as f64
            );
            assert_eq!(
                timing.ui_click_ms,
                (UI_HOVER_SETTLE + UI_CLICK_HOLD + UI_POST_CLICK_SETTLE).as_millis() as f64
            );
            assert!(timing.slider_set_ms > timing.ui_settle_ms);
        }

        let turbo = SpeedPreset::Turbo.timing_ms();
        let safe = SpeedPreset::Safe.timing_ms();
        assert!(turbo.stroke_overhead_ms < safe.stroke_overhead_ms);
        assert!(turbo.stroke_step_ms < safe.stroke_step_ms);
        assert!(turbo.slider_set_ms <= safe.slider_set_ms);
    }
}

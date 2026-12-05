//! Platform boundary: only a factory-created, thread-owned practice HWND receives mouse messages.

use super::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem,
    GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use wipeink_core::plan::Stroke;

const WAKE: u32 = WM_APP + 1;
const RELEASE: u32 = WM_APP + 2;
const SHUTDOWN: u32 = WM_APP + 3;
const STYLE: WINDOW_STYLE = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
const LEFT_BUTTON: WPARAM = 1; // MK_LBUTTON
const MOUSE_HANDLED: LRESULT = 1;
const REQUEST_TIMEOUT: Duration = Duration::from_millis(500);
const CLASS: &[u16] = &ascii_wide(b"WipeInk.PracticeEditor\0");
const TITLE: &[u16] = &ascii_wide(b"WipeInk Practice Editor\0");

const fn ascii_wide<const N: usize>(text: &[u8; N]) -> [u16; N] {
    let mut wide = [0; N];
    let mut i = 0;
    while i < N {
        wide[i] = text[i] as u16;
        i += 1;
    }
    wide
}

/// The numeric HWND is never exposed. Use from outside its thread is limited to command wakeups.
#[derive(Clone, Copy)]
struct Target {
    raw: usize,
    thread: u32,
    pid: u32,
}

impl Target {
    fn hwnd(self) -> HWND {
        self.raw as HWND
    }

    fn exists(self) -> bool {
        let mut pid = 0;
        // SAFETY: HWND is a Win32 identifier; the output is a valid stack u32.
        unsafe {
            GetWindowThreadProcessId(self.hwnd(), &mut pid) == self.thread
                && pid == self.pid
                && pid == GetCurrentProcessId()
        }
    }

    fn post(self, message: u32) -> bool {
        // SAFETY: posts only private wakeups, never pointer payloads or mouse messages.
        self.exists() && unsafe { PostMessageW(self.hwnd(), message, 0, 0) != 0 }
    }
}

struct Shared {
    snapshot: Mutex<Snapshot>,
    raster: Mutex<Raster>,
    pending: Mutex<Option<Request>>,
    request_gate: Mutex<()>,
    epoch: AtomicU64,
    closing: AtomicBool,
}

impl Shared {
    fn new(dim: [u32; 2]) -> Self {
        Self {
            snapshot: Mutex::new(Snapshot::default()),
            raster: Mutex::new(Raster::new(dim)),
            pending: Mutex::new(None),
            request_gate: Mutex::new(()),
            epoch: AtomicU64::new(0),
            closing: AtomicBool::new(false),
        }
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }
}

struct Request {
    command: Command,
    epoch: u64,
    reply: SyncSender<Result<(), String>>,
}

enum Command {
    Dispatch(Stroke, bool, bool),
    Arm(CalibrationStep),
    Confirm,
    Generated,
    Clear,
}

pub(crate) struct Practice {
    target: Target,
    shared: Arc<Shared>,
}

impl Practice {
    pub(crate) fn open(dim: [u32; 2], mut colors: Vec<Color>) -> Result<Self, String> {
        if colors.is_empty() {
            colors.push([0, 0, 0, 255]);
        }
        let mut indices = HashMap::new();
        colors.retain(|&color| {
            let index = indices.len();
            if let std::collections::hash_map::Entry::Vacant(slot) = indices.entry(color) {
                slot.insert(index);
                true
            } else {
                false
            }
        });
        let layout = Layout::new(dim, colors.len())?;
        let shared = Arc::new(Shared::new(dim));
        let editor = Arc::clone(&shared);
        let (ready, open) = mpsc::sync_channel(0);
        thread::Builder::new()
            .name("WipeInk practice editor".into())
            .spawn(move || run_window(editor, layout, colors, indices, ready))
            .map_err(|error| format!("Could not start the practice window thread: {error}"))?;
        let target = open
            .recv_timeout(Duration::from_secs(3))
            .map_err(|error| {
                shared.closing.store(true, Ordering::Release);
                format!("The practice window did not finish opening: {error}")
            })??;
        Ok(Self { target, shared })
    }

    pub(crate) fn dispatch(
        &self,
        stroke: Stroke,
        select_color: bool,
        select_radius: bool,
    ) -> Result<(), String> {
        self.request(Command::Dispatch(stroke, select_color, select_radius))
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        *self.shared.snapshot.lock().unwrap()
    }

    pub(crate) fn canvas(&self) -> RgbaImage {
        self.shared.raster.lock().unwrap().image.clone()
    }

    pub(crate) fn arm_calibration(&self, step: CalibrationStep) -> Result<(), String> {
        self.request(Command::Arm(step))
    }

    pub(crate) fn complete_calibration(&self) -> Result<(), String> {
        self.request(Command::Confirm)
    }

    pub(crate) fn use_generated_calibration(&self) -> Result<(), String> {
        self.request(Command::Generated)
    }

    pub(crate) fn clear(&self) -> Result<(), String> {
        self.request(Command::Clear)
    }

    pub(crate) fn abort(&self) {
        self.shared.cancel();
        self.target.post(RELEASE);
    }

    fn request(&self, command: Command) -> Result<(), String> {
        let _one_at_a_time = self
            .shared
            .request_gate
            .try_lock()
            .map_err(|_| "A practice editor request is already in flight.")?;
        let (reply, result) = mpsc::sync_channel(1);
        *self.shared.pending.lock().unwrap() = Some(Request {
            command,
            epoch: self.shared.epoch(),
            reply,
        });
        if !self.target.post(WAKE) {
            self.shared.pending.lock().unwrap().take();
            return Err("The owned practice editor is no longer available.".into());
        }
        match result.recv_timeout(REQUEST_TIMEOUT) {
            Ok(result) => result,
            Err(error) => {
                self.abort();
                self.shared.pending.lock().unwrap().take();
                Err(format!(
                    "The practice editor did not acknowledge the request: {error}"
                ))
            }
        }
    }
}

impl Drop for Practice {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        self.shared.cancel();
        self.target.post(SHUTDOWN);
    }
}

struct Window {
    target: Target,
    shared: Arc<Shared>,
    layout: Layout,
    colors: Vec<Color>,
    indices: HashMap<Color, usize>,
    color: usize,
    radius: u8,
    geometry: Option<Geometry>,
    drag: Option<Drag>,
    dispatch_epoch: Option<u64>,
}

struct Drag {
    last: Option<[u32; 2]>,
    manual: bool,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

fn with_window<T>(hwnd: HWND, f: impl FnOnce(&mut Window) -> T) -> Option<T> {
    WINDOW.with_borrow_mut(|window| window.as_mut().filter(|w| w.target.hwnd() == hwnd).map(f))
}

fn run_window(
    shared: Arc<Shared>,
    layout: Layout,
    colors: Vec<Color>,
    indices: HashMap<Color, usize>,
    ready: SyncSender<Result<Target, String>>,
) {
    let target = match create_window() {
        Ok(target) => target,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let hwnd = target.hwnd();
    WINDOW.set(Some(Window {
        target,
        shared: Arc::clone(&shared),
        layout,
        colors,
        indices,
        color: 0,
        radius: 0,
        geometry: None,
        drag: None,
        dispatch_epoch: None,
    }));
    // SAFETY: this is the window just created on this thread. No Rust borrow crosses the callback.
    let opened = unsafe {
        if fit_client(hwnd) {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            visible(hwnd)
                && client_area(hwnd)
                    .is_some_and(|client| Geometry::verify(layout, client, [None; 4]).is_ok())
        } else {
            false
        }
    };
    shared.snapshot.lock().unwrap().visible = opened;
    let result = if opened {
        Ok(target)
    } else {
        Err("Could not verify the native practice canvas and control geometry.".into())
    };
    if ready.send(result).is_ok() && opened && !shared.closing.load(Ordering::Acquire) {
        // SAFETY: this thread owns the message queue and the callback's thread-local window state.
        unsafe {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    if target.exists() {
        // SAFETY: only the creating thread destroys this window.
        unsafe { DestroyWindow(hwnd) };
    }
    WINDOW.set(None);
}

fn create_window() -> Result<Target, String> {
    static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
    // SAFETY: this is a dedicated thread, and the class callback and UTF-16 names have static storage.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(null());
        if module.is_null() {
            return Err(win_error("Could not get the practice editor module"));
        }
        REGISTERED.get_or_init(|| register_class(module)).clone()?;
        let rect = window_rect(GetDpiForSystem())
            .ok_or_else(|| win_error("Could not size the practice editor"))?;
        let hwnd = CreateWindowExW(
            0,
            CLASS.as_ptr(),
            TITLE.as_ptr(),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            return Err(win_error("Could not create the practice editor"));
        }
        Ok(Target {
            raw: hwnd as usize,
            thread: GetCurrentThreadId(),
            pid: GetCurrentProcessId(),
        })
    }
}

fn register_class(module: HINSTANCE) -> Result<(), String> {
    // SAFETY: the module is this executable; the class stores only a static name and callback.
    unsafe {
        let class = WNDCLASSW {
            hInstance: module,
            lpszClassName: CLASS.as_ptr(),
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        (RegisterClassW(&class) != 0)
            .then_some(())
            .ok_or_else(|| win_error("Could not register the practice editor window class"))
    }
}

fn win_error(context: &str) -> String {
    format!("{context}: {}", std::io::Error::last_os_error())
}

fn window_rect(dpi: u32) -> Option<RECT> {
    let mut rect = as_rect(CLIENT);
    // SAFETY: local in/out RECT for the same nonclient style used by CreateWindowExW.
    (unsafe { AdjustWindowRectExForDpi(&mut rect, STYLE, 0, 0, dpi) } != 0).then_some(rect)
}

fn fit_client(hwnd: HWND) -> bool {
    // SAFETY: the caller holds the exact window on its creating thread. No Rust borrow spans callbacks.
    unsafe {
        let Some(rect) = window_rect(GetDpiForWindow(hwnd)) else {
            return false;
        };
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
        ) != 0
    }
}

fn visible(hwnd: HWND) -> bool {
    // SAFETY: these Win32 queries use the supplied window identifier and no pointer payload.
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

fn client_area(hwnd: HWND) -> Option<Area> {
    let mut area = RECT::default();
    // SAFETY: GetClientRect receives a writable stack RECT.
    (unsafe { GetClientRect(hwnd, &mut area) } != 0).then(|| from_rect(area))
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if with_window(hwnd, |_| ()).is_none() {
        // SAFETY: Win32 supplies these callback arguments, including during window creation.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    match message {
        WAKE => process_request(hwnd),
        RELEASE => interrupt(hwnd, false, false),
        SHUTDOWN => {
            if with_window(hwnd, |window| window.shared.closing.load(Ordering::Acquire))
                == Some(true)
            {
                close_window(hwnd);
            }
        }
        WM_CLOSE => close_window(hwnd),
        WM_DESTROY => {
            with_window(hwnd, |window| {
                window.invalidate(true);
                window.shared.snapshot.lock().unwrap().visible = false;
                window.shared.pending.lock().unwrap().take();
            });
            // SAFETY: terminates only this window's creating thread's pump.
            unsafe { PostQuitMessage(0) };
        }
        WM_SIZE | WM_SHOWWINDOW => {
            let visible = if message == WM_SHOWWINDOW {
                wparam != 0 && visible(hwnd)
            } else {
                wparam != SIZE_MINIMIZED as usize && visible(hwnd)
            };
            interrupt(hwnd, true, false);
            with_window(hwnd, |window| {
                window.shared.snapshot.lock().unwrap().visible = visible
            });
        }
        WM_DPICHANGED => {
            interrupt(hwnd, true, false);
            fit_client(hwnd);
        }
        WM_CANCELMODE | WM_CAPTURECHANGED => interrupt(hwnd, false, false),
        WM_KEYDOWN if wparam == usize::from(VK_ESCAPE) => interrupt(hwnd, true, true),
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
            return mouse_message(hwnd, message, wparam, lparam);
        }
        WM_PAINT => paint_window(hwnd),
        WM_PRINTCLIENT => {
            // SAFETY: WM_PRINTCLIENT's WPARAM is the caller's HDC, used only inside this callback.
            unsafe { with_window(hwnd, |window| draw(wparam as HDC, window, CLIENT)) };
        }
        WM_ERASEBKGND => return 1, // WM_PAINT always paints an opaque backdrop.
        _ => {
            // SAFETY: Win32 supplies all callback arguments unchanged.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
    }
    0
}

fn close_window(hwnd: HWND) {
    interrupt(hwnd, true, true);
    with_window(hwnd, |window| {
        window.shared.snapshot.lock().unwrap().visible = false
    });
    // SAFETY: this runs in this window's callback, with no thread-local borrow held.
    unsafe { DestroyWindow(hwnd) };
}

fn repaint(hwnd: HWND, area: Option<Area>) {
    let rect = area.map(as_rect);
    // SAFETY: InvalidateRect reads the local RECT only during this call; null updates the whole client.
    unsafe { InvalidateRect(hwnd, rect.as_ref().map_or(null(), std::ptr::from_ref), 0) };
}

fn interrupt(hwnd: HWND, invalidate: bool, stop: bool) {
    let interrupted = with_window(hwnd, |window| {
        let was_dragging = window.drag.take().is_some();
        if invalidate || was_dragging {
            window.invalidate(stop);
        }
        was_dragging
    })
    .unwrap_or(false);
    if interrupted {
        release_capture(hwnd);
    }
    if invalidate || interrupted {
        repaint(hwnd, None);
    }
}

fn release_capture(hwnd: HWND) {
    // SAFETY: this touches capture only if this exact practice window currently owns it on this thread.
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}

impl Window {
    fn invalidate(&mut self, stop: bool) {
        self.geometry = None;
        self.shared.cancel();
        let mut snapshot = self.shared.snapshot.lock().unwrap();
        snapshot.calibration = CalibrationStatus::default();
        snapshot.stop_requested |= stop;
    }

    fn arm(&mut self, step: CalibrationStep) {
        self.geometry = None;
        let mut snapshot = self.shared.snapshot.lock().unwrap();
        snapshot.calibration.armed = Some(step);
        snapshot.calibration.captured[step.index()] = None;
        snapshot.calibration.valid = false;
    }

    fn confirm(&mut self, client: Area, generated: bool) -> Result<(), String> {
        let mut snapshot = self.shared.snapshot.lock().unwrap();
        let captured = if generated {
            [None; 4]
        } else {
            if snapshot.calibration.armed.is_some() {
                return Err("Click the currently marked practice point before confirming.".into());
            }
            snapshot.calibration.captured
        };
        self.geometry = Some(Geometry::verify(self.layout, client, captured)?);
        snapshot.calibration = CalibrationStatus {
            armed: None,
            captured,
            valid: true,
        };
        snapshot.stop_requested = false;
        Ok(())
    }

    fn paint_to(&self, from: [u32; 2], to: [u32; 2]) -> Option<Area> {
        if !self
            .shared
            .raster
            .lock()
            .unwrap()
            .paint(from, to, self.radius, self.colors[self.color])
        {
            return None;
        }
        self.shared.snapshot.lock().unwrap().revision += 1;
        let left_top = self
            .layout
            .pixel(std::array::from_fn(|i| from[i].min(to[i])));
        let right_bottom = self
            .layout
            .pixel(std::array::from_fn(|i| from[i].max(to[i])));
        let origin = left_top.origin;
        Some(
            Area {
                origin,
                size: std::array::from_fn(|i| {
                    right_bottom.origin[i] - origin[i] + right_bottom.size[i]
                }),
            }
            .outset(i32::from(self.radius) * self.layout.scale),
        )
    }
}

fn process_request(hwnd: HWND) {
    let Some((request, shared)) = with_window(hwnd, |window| {
        window
            .shared
            .pending
            .lock()
            .unwrap()
            .take()
            .map(|request| (request, Arc::clone(&window.shared)))
    })
    .flatten() else {
        return;
    };
    let result = if request.epoch != shared.epoch() || shared.closing.load(Ordering::Acquire) {
        Err("The practice editor request was interrupted before delivery.".into())
    } else {
        match request.command {
            Command::Dispatch(stroke, color, radius) => {
                dispatch(hwnd, stroke, color, radius, request.epoch)
            }
            Command::Arm(step) => {
                interrupt(hwnd, false, false);
                with_window(hwnd, |window| window.arm(step));
                repaint(hwnd, None);
                Ok(())
            }
            Command::Confirm | Command::Generated => {
                if !visible(hwnd) {
                    Err("Restore the practice editor before confirming calibration.".into())
                } else if let Some(client) = client_area(hwnd) {
                    interrupt(hwnd, false, false);
                    let generated = matches!(request.command, Command::Generated);
                    let result =
                        with_window(hwnd, |window| window.confirm(client, generated)).unwrap();
                    repaint(hwnd, None);
                    result
                } else {
                    Err("Could not read the owned practice editor's client area.".into())
                }
            }
            Command::Clear => {
                interrupt(hwnd, false, false);
                shared.raster.lock().unwrap().clear();
                let mut snapshot = shared.snapshot.lock().unwrap();
                snapshot.revision += 1;
                snapshot.stroke_count = 0;
                drop(snapshot);
                repaint(hwnd, None);
                Ok(())
            }
        }
    };
    let _ = request.reply.send(result);
}

struct Gesture {
    target: Target,
    begin: Point,
    end: Point,
    color: Option<Point>,
    radius: Option<Point>,
}

impl Window {
    fn gesture(
        &self,
        stroke: Stroke,
        select_color: bool,
        select_radius: bool,
    ) -> Result<Gesture, String> {
        let snapshot = *self.shared.snapshot.lock().unwrap();
        if !snapshot.visible || snapshot.stop_requested {
            return Err("The practice editor is hidden or stopped.".into());
        }
        if self.drag.is_some() || self.dispatch_epoch.is_some() {
            return Err("A mouse drag is already active in the practice editor.".into());
        }
        let geometry = self
            .geometry
            .ok_or("Verify practice editor calibration before painting.")?;
        let &index = self
            .indices
            .get(&stroke.color)
            .ok_or("The requested RGBA swatch is not in this practice palette.")?;
        if usize::from(stroke.radius) >= RADIUS_COUNT {
            return Err("The requested brush radius has no practice selector.".into());
        }
        if (!select_color && self.color != index)
            || (!select_radius && self.radius != stroke.radius)
        {
            return Err("Practice selection changed; reselect the planned color and radius before painting.".into());
        }
        let point = |pos| {
            geometry
                .pixel(pos)
                .ok_or("The stroke point is outside the practice canvas.")
        };
        Ok(Gesture {
            target: self.target,
            begin: point(stroke.start)?,
            end: point(stroke.end)?,
            color: select_color.then(|| geometry.swatch(index)),
            radius: select_radius.then(|| RADII.button(usize::from(stroke.radius)).center()),
        })
    }
}

fn dispatch(
    hwnd: HWND,
    stroke: Stroke,
    select_color: bool,
    select_radius: bool,
    epoch: u64,
) -> Result<(), String> {
    let gesture = with_window(hwnd, |window| {
        window.gesture(stroke, select_color, select_radius)
    })
    .unwrap()?;
    // Only the thread that created the retained HWND can send mouse input, and only to that HWND.
    // SAFETY: this query has no pointer arguments.
    if !gesture.target.exists()
        || gesture.target.thread != unsafe { GetCurrentThreadId() }
        || !visible(hwnd)
    {
        return Err("Practice window identity or visibility changed before dispatch.".into());
    }
    let before = with_window(hwnd, |window| {
        window.dispatch_epoch = Some(epoch);
        window.shared.snapshot.lock().unwrap().stroke_count
    })
    .unwrap();
    let result = (|| {
        for point in [gesture.color, gesture.radius].into_iter().flatten() {
            send_mouse(gesture.target, WM_LBUTTONDOWN, LEFT_BUTTON, point)?;
            send_mouse(gesture.target, WM_LBUTTONUP, 0, point)?;
        }
        if with_window(hwnd, |window| (window.colors[window.color], window.radius))
            != Some((stroke.color, stroke.radius))
        {
            return Err("The practice editor did not select the expected swatch and brush.".into());
        }
        send_mouse(gesture.target, WM_LBUTTONDOWN, LEFT_BUTTON, gesture.begin)?;
        if gesture.begin != gesture.end {
            send_mouse(gesture.target, WM_MOUSEMOVE, LEFT_BUTTON, gesture.end)?;
        }
        send_mouse(gesture.target, WM_LBUTTONUP, 0, gesture.end)?;
        if with_window(hwnd, |window| {
            window.shared.snapshot.lock().unwrap().stroke_count
        }) != Some(before + 1)
        {
            return Err(
                "The practice editor did not acknowledge the completed mouse stroke.".into(),
            );
        }
        Ok(())
    })();
    with_window(hwnd, |window| window.dispatch_epoch = None);
    if result.is_err() {
        interrupt(hwnd, false, false);
    }
    result
}

fn send_mouse(target: Target, message: u32, wparam: WPARAM, point: Point) -> Result<(), String> {
    let [x, y] = point.map(|axis| axis as i16 as u16);
    let packed = (u32::from(x) | (u32::from(y) << 16)) as LPARAM;
    // SAFETY: dispatch proved thread/process identity and has no message pump between the scoped
    // synchronous sends. The LPARAM is packed client coordinates, never a pointer.
    if unsafe { SendMessageW(target.hwnd(), message, wparam, packed) } == MOUSE_HANDLED {
        Ok(())
    } else {
        Err("The practice editor rejected or interrupted its native mouse gesture.".into())
    }
}

#[derive(Default)]
struct MouseEffect {
    handled: bool,
    dirty: Option<Area>,
    capture: Option<bool>,
    interrupt: bool,
}

fn mouse_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = [i32::from(lparam as i16), i32::from((lparam >> 16) as i16)];
    let Some(effect) = with_window(hwnd, |window| window.mouse(message, wparam, point)) else {
        return 0;
    };
    if effect.interrupt {
        interrupt(hwnd, false, false);
    }
    if let Some(acquire) = effect.capture {
        if acquire {
            // SAFETY: only a real manual down inside this practice canvas acquires capture.
            unsafe { SetCapture(hwnd) };
        } else {
            release_capture(hwnd);
        }
    }
    if let Some(area) = effect.dirty {
        repaint(hwnd, Some(area));
    }
    if effect.handled { MOUSE_HANDLED } else { 0 }
}

impl Window {
    fn mouse(&mut self, message: u32, buttons: WPARAM, point: Point) -> MouseEffect {
        let manual = self.dispatch_epoch.is_none();
        if self
            .dispatch_epoch
            .is_some_and(|epoch| epoch != self.shared.epoch())
            || self.shared.closing.load(Ordering::Acquire)
        {
            return MouseEffect {
                interrupt: self.drag.is_some(),
                ..Default::default()
            };
        }
        let mut effect = MouseEffect::default();
        let index = PALETTE.hit(point, self.colors.len());
        let radius = RADII.hit(point, RADIUS_COUNT);
        let pixel = self.layout.hit_canvas(point);
        match message {
            WM_LBUTTONDOWN => {
                let mut snapshot = self.shared.snapshot.lock().unwrap();
                if let Some(step) = snapshot.calibration.armed {
                    if manual && self.layout.target(step).contains(point) {
                        snapshot.calibration.captured[step.index()] = Some(point);
                        snapshot.calibration.armed = None;
                        effect.dirty = Some(CLIENT);
                    }
                    return effect;
                }
                if snapshot.stop_requested || self.drag.is_some() {
                    return effect;
                }
                drop(snapshot);
                if let Some(index) = index {
                    self.color = index;
                    effect.dirty = Some(PANEL);
                } else if let Some(radius) = radius {
                    self.radius = radius as u8;
                    effect.dirty = Some(PANEL);
                } else if let Some(pixel) = pixel {
                    self.drag = Some(Drag {
                        last: Some(pixel),
                        manual,
                    });
                    effect.dirty = self.paint_to(pixel, pixel);
                    effect.capture = manual.then_some(true);
                } else {
                    return effect;
                }
                effect.handled = true;
            }
            WM_MOUSEMOVE | WM_LBUTTONUP => {
                if let Some(mut drag) = self.drag.take() {
                    if message == WM_MOUSEMOVE && buttons & LEFT_BUTTON == 0 {
                        self.drag = Some(drag);
                        return MouseEffect {
                            interrupt: true,
                            ..Default::default()
                        };
                    }
                    if let Some(pixel) = pixel
                        && drag.last != Some(pixel)
                    {
                        effect.dirty = self.paint_to(drag.last.unwrap_or(pixel), pixel);
                    }
                    drag.last = pixel;
                    if message == WM_LBUTTONUP {
                        self.shared.snapshot.lock().unwrap().stroke_count += 1;
                        effect.capture = drag.manual.then_some(false);
                    } else {
                        self.drag = Some(drag);
                    }
                    effect.handled = true;
                } else if message == WM_LBUTTONUP {
                    effect.handled = index.is_some() || radius.is_some();
                }
            }
            _ => unreachable!(),
        }
        effect
    }
}

const PANEL: Area = Area::new(506, 40, 252, 486);
const BG: [u8; 3] = [32, 36, 43];
const INK: [u8; 3] = [237, 240, 246];
const MUTED: [u8; 3] = [180, 191, 208];
const ACCENT: [u8; 3] = [93, 227, 249];

fn as_rect(area: Area) -> RECT {
    RECT {
        left: area.origin[0],
        top: area.origin[1],
        right: area.origin[0] + area.size[0],
        bottom: area.origin[1] + area.size[1],
    }
}

fn from_rect(rect: RECT) -> Area {
    Area::new(
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    )
}

fn colorref([r, g, b]: [u8; 3]) -> COLORREF {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn paint_window(hwnd: HWND) {
    // SAFETY: BeginPaint/EndPaint are paired in this HWND's WM_PAINT callback.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        if !dc.is_null() {
            with_window(hwnd, |window| draw(dc, window, from_rect(paint.rcPaint)));
        }
        EndPaint(hwnd, &paint);
    }
}

unsafe fn draw(dc: HDC, window: &Window, clip: Area) {
    let canvas = window.layout.canvas;
    let snapshot = *window.shared.snapshot.lock().unwrap();
    // SAFETY: the paint callback supplies a live HDC. DIB pixels and headers stay live for the call.
    unsafe {
        let brush = GetStockObject(DC_BRUSH);
        let old_font = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        SetBkMode(dc, TRANSPARENT as i32);
        fill(dc, brush, clip, BG);
        if clip.intersects(canvas.outset(1)) {
            fill(dc, brush, canvas.outset(1), MUTED);
            let [w, h] = window.layout.dim.map(|axis| axis as i32);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            SetStretchBltMode(dc, COLORONCOLOR);
            let raster = window.shared.raster.lock().unwrap();
            StretchDIBits(
                dc,
                canvas.origin[0],
                canvas.origin[1],
                canvas.size[0],
                canvas.size[1],
                0,
                0,
                w,
                h,
                raster.dib.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
        if clip.intersects(Area::new(0, 0, 758, 40)) {
            let header = if let Some(step) = snapshot.calibration.armed {
                step.instruction()
            } else if snapshot.stop_requested {
                "Stopped. Return to WipeInk to start a new practice run."
            } else if !snapshot.calibration.valid {
                "Verify practice geometry in WipeInk before sending strokes."
            } else {
                "Practice canvas   |   Draw here, or send your design from WipeInk."
            };
            label(dc, Area::new(16, 5, 725, 30), header, INK, 0);
        }
        if clip.intersects(PANEL) {
            label(dc, Area::new(514, 43, 232, 22), "PALETTE", INK, 0);
            for (index, &color) in window.colors.iter().enumerate() {
                let area = PALETTE.button(index);
                if clip.intersects(area.outset(1)) {
                    if index == window.color {
                        fill(dc, brush, area.outset(1), ACCENT);
                    }
                    fill(dc, brush, area, over_paper(color));
                }
            }
            let [r, g, b, a] = window.colors[window.color];
            let selection = format!("Selected RGBA: #{r:02X}{g:02X}{b:02X}{a:02X}");
            label(dc, Area::new(514, 296, 235, 21), &selection, MUTED, 0);
            label(
                dc,
                Area::new(514, 320, 235, 21),
                "BRUSH RADIUS (PIXELS)",
                INK,
                0,
            );
            for radius in 0..RADIUS_COUNT {
                let area = RADII.button(radius);
                if clip.intersects(area) {
                    let selected = radius == usize::from(window.radius);
                    fill(
                        dc,
                        brush,
                        area,
                        if selected { ACCENT } else { [57, 64, 77] },
                    );
                    let digits = [
                        b'0' as u16 + (radius / 10) as u16,
                        b'0' as u16 + (radius % 10) as u16,
                    ];
                    text(
                        dc,
                        area,
                        if radius < 10 { &digits[1..] } else { &digits },
                        if selected { BG } else { INK },
                        DT_CENTER,
                    );
                }
            }
            label(
                dc,
                Area::new(514, 424, 232, 22),
                "Esc stops practice dispatch.",
                MUTED,
                0,
            );
        }
        if let Some(step) = snapshot.calibration.armed {
            let marker = window.layout.target(step).outset(3);
            SetDCBrushColor(dc, colorref(ACCENT));
            FrameRect(dc, &as_rect(marker), brush);
            SetDCBrushColor(dc, colorref(BG));
            FrameRect(dc, &as_rect(marker.outset(1)), brush);
        }
        if !old_font.is_null() {
            SelectObject(dc, old_font);
        }
    }
}

unsafe fn fill(dc: HDC, brush: HBRUSH, area: Area, color: [u8; 3]) {
    // SAFETY: the caller owns the HDC paint scope and uses a stock DC brush.
    unsafe {
        SetDCBrushColor(dc, colorref(color));
        FillRect(dc, &as_rect(area), brush);
    }
}

unsafe fn label(dc: HDC, area: Area, label: &str, color: [u8; 3], flags: DRAW_TEXT_FORMAT) {
    let mut wide = [0; 96];
    let mut len = 0;
    for (out, unit) in wide.iter_mut().zip(label.encode_utf16()) {
        *out = unit;
        len += 1;
    }
    // SAFETY: text reads the UTF-16 stack buffer synchronously.
    unsafe { text(dc, area, &wide[..len], color, flags) };
}

unsafe fn text(dc: HDC, area: Area, label: &[u16], color: [u8; 3], flags: DRAW_TEXT_FORMAT) {
    // SAFETY: no DT_MODIFYSTRING flag is used; label is a readable slice and rect is local.
    unsafe {
        SetTextColor(dc, colorref(color));
        DrawTextW(
            dc,
            label.as_ptr(),
            label.len() as i32,
            &mut as_rect(area),
            flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
    }
}

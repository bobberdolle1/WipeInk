//! Bind screen reads to the display and white level used at calibration.

use std::mem::size_of;
use std::sync::{Arc, Mutex, Weak};

use image::RgbaImage;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{
    ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_SUCCESS, HWND, LUID,
};
use windows::Win32::Graphics::Gdi::{
    DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_BOOT, DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_PATH,
    DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_SYSTEM, GetMonitorInfoW, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
};

use super::{Geometry, Point, bitblt_screen, hdr};

const CHANGED: &str = "Display or HDR settings changed. Capture the window again.";
const CHECK_DISPLAY: &str =
    "No live display image. Turn on or reconnect the monitor, then capture the window again.";

// DXGI permits only one duplication per process per output. A new calibration can
// capture while the previous attachment is still alive. Don't hold the desktop
// duplication open once the last attachment has been dropped.
struct SharedOutput {
    monitor: isize,
    capture: Mutex<Option<hdr::Capture>>,
}

impl SharedOutput {
    fn acquire(monitor: isize) -> Arc<Self> {
        static OUTPUTS: Mutex<Vec<Weak<SharedOutput>>> = Mutex::new(Vec::new());
        let mut outputs = OUTPUTS.lock().unwrap();
        outputs.retain(|entry| entry.strong_count() > 0);
        if let Some(output) = outputs
            .iter()
            .filter_map(Weak::upgrade)
            .find(|output| output.monitor == monitor)
        {
            return output;
        }
        let output = Arc::new(Self {
            monitor,
            capture: Mutex::new(None),
        });
        outputs.push(Arc::downgrade(&output));
        output
    }

    fn read(&self, origin: Point, size: [u32; 2], white: u32) -> Result<RgbaImage, String> {
        let mut slot = self
            .capture
            .lock()
            .map_err(|_| "HDR capture stopped. Reattach the window.")?;
        let capture = match slot.as_mut() {
            Some(capture) => capture,
            None => slot.insert(hdr::Capture::new(self.monitor)?),
        };
        let result = capture.read(origin, size, white);
        if result.is_err() {
            *slot = None;
        }
        result
    }
}

pub(super) struct Display {
    monitor: isize,
    target: Option<Target>,
    hdr: Option<(u32, Arc<SharedOutput>)>,
}

impl Display {
    pub(super) fn attach(hwnd: HWND) -> Result<Self, String> {
        // SAFETY: hwnd is a validated top-level window. The handle is never dereferenced.
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let target = find_target(monitor)?;
        let monitor = monitor.0 as isize;
        let hdr = white_level(target)?.map(|level| (level, SharedOutput::acquire(monitor)));
        Ok(Self {
            monitor,
            target,
            hdr,
        })
    }

    pub(super) fn white(&self) -> Option<u32> {
        self.hdr.as_ref().map(|(level, _)| *level)
    }

    // A source number alone can refer to an output on a different GPU.
    // Do not store a monitor serial number or a process-local HMONITOR.
    pub(super) fn output_id(&self) -> Option<[u32; 3]> {
        self.target
            .map(|t| [t.adapter.LowPart, t.adapter.HighPart as u32, t.id])
    }

    pub(super) fn validate(&self, hwnd: HWND, rust_client: Option<Geometry>) -> Result<(), String> {
        // SAFETY: handle-only lookup for the attached window.
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if monitor.0 as isize != self.monitor {
            return Err(CHANGED.into());
        }
        if let Some(client) = rust_client {
            // MonitorFromWindow picks the largest intersection. GDI would also
            // return pixels from a second output, possibly with different HDR.
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: the live monitor was just resolved and info is sized and writable.
            if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
                return Err(CHANGED.into());
            }
            let bounds = info.rcMonitor;
            let screen = Geometry {
                origin: [bounds.left, bounds.top],
                size: [
                    bounds.right.abs_diff(bounds.left),
                    bounds.bottom.abs_diff(bounds.top),
                ],
                dpi: client.dpi,
            };
            if !screen.contains_rect(client.origin, client.size) {
                return Err(
                    "Move the entire Rust window onto one display and capture again.".into(),
                );
            }
        }
        if white_level(self.target)? != self.white() {
            return Err(self.display_error(CHANGED.into()));
        }
        Ok(())
    }

    pub(super) fn read(&self, origin: Point, size: [u32; 2]) -> Result<RgbaImage, String> {
        match &self.hdr {
            Some((level, output)) => output.read(origin, size, *level).map_err(|error| {
                if error == hdr::NO_FRAME {
                    self.display_error(error)
                } else {
                    error
                }
            }),
            None => bitblt_screen(origin, size),
        }
    }

    fn display_error(&self, original: String) -> String {
        // Windows can keep a disconnected target active. Check the current path
        // only after a failure: forced outputs can still deliver valid frames.
        let monitor = HMONITOR(self.monitor as _);
        match find_target(monitor) {
            Ok(Some(target)) if target.unavailable_or_forced => CHECK_DISPLAY.into(),
            _ => original,
        }
    }
}

#[derive(Clone, Copy)]
struct Target {
    adapter: LUID,
    id: u32,
    unavailable_or_forced: bool,
}

fn unavailable_or_forced(available: bool, flags: u32) -> bool {
    const FORCED: u32 = DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_BOOT
        | DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_PATH
        | DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_SYSTEM;
    !available || flags & FORCED != 0
}

// Resolve the GDI source to its physical display target once per attachment.
// A source ID is not a valid substitute for the target ID on multi-GPU systems.
fn find_target(monitor: HMONITOR) -> Result<Option<Target>, String> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: monitorInfo is the first field of the sized repr(C) extended structure.
    if !unsafe { GetMonitorInfoW(monitor, &raw mut info.monitorInfo) }.as_bool() {
        return Err(CHANGED.into());
    }
    let (mut count, mut mode_count) = (0, 0);
    // SAFETY: both counts point to writable locals.
    let status =
        unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut count, &mut mode_count) };
    if status == ERROR_NOT_SUPPORTED {
        return Ok(None); // Legacy non-WDDM desktop.
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Cannot query display configuration ({}).",
            status.0
        ));
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    // SAFETY: each array holds the capacity supplied in its corresponding count.
    let status = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(CHANGED.into());
    }
    for path in &paths[..count as usize] {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        // SAFETY: the header describes its enclosing packet, passed by raw pointer.
        if unsafe { DisplayConfigGetDeviceInfo(&raw mut source.header) } == 0
            && source.viewGdiDeviceName == info.szDevice
        {
            return Ok(Some(Target {
                adapter: path.targetInfo.adapterId,
                id: path.targetInfo.id,
                unavailable_or_forced: unavailable_or_forced(
                    path.targetInfo.targetAvailable.as_bool(),
                    path.targetInfo.statusFlags,
                ),
            }));
        }
    }
    Err(CHANGED.into())
}

fn white_level(target: Option<Target>) -> Result<Option<u32>, String> {
    let Some(target) = target else {
        return Ok(None);
    };
    let header = |kind, size| DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size,
        adapterId: target.adapter,
        id: target.id,
    };
    let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
        header: header(
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
        ),
        ..Default::default()
    };
    // SAFETY: both requests below are writable repr(C) packets with matching type and size.
    let status = unsafe { DisplayConfigGetDeviceInfo(&raw mut color.header) } as u32;
    if status == ERROR_INVALID_PARAMETER.0 || status == ERROR_NOT_SUPPORTED.0 {
        return Ok(None); // Windows versions predating Advanced Color.
    }
    if status != 0 {
        return Err(CHANGED.into());
    }
    // SAFETY: on success the documented advancedColorEnabled bit is bit 1 of value.
    if unsafe { color.Anonymous.value } & 2 == 0 {
        return Ok(None);
    }
    let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
        header: header(
            DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
        ),
        ..Default::default()
    };
    // SAFETY: header is the first field of the requested packet.
    if unsafe { DisplayConfigGetDeviceInfo(&raw mut white.header) } != 0 || white.SDRWhiteLevel == 0
    {
        return Err("Cannot read the display's SDR white level. Capture the window again.".into());
    }
    Ok(Some(white.SDRWhiteLevel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_forced_paths_from_connected_or_merely_forceable_outputs() {
        use windows::Win32::Graphics::Gdi::{
            DISPLAYCONFIG_TARGET_FORCIBLE, DISPLAYCONFIG_TARGET_IN_USE,
        };

        let active = DISPLAYCONFIG_TARGET_IN_USE;
        assert!(!unavailable_or_forced(true, active));
        assert!(!unavailable_or_forced(
            true,
            active | DISPLAYCONFIG_TARGET_FORCIBLE
        ));
        assert!(unavailable_or_forced(false, active));
        for mode in [
            DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_BOOT,
            DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_PATH,
            DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_SYSTEM,
        ] {
            assert!(unavailable_or_forced(true, active | mode));
        }
    }
}

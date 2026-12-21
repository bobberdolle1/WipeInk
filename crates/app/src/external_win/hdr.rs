//! Capture a physical desktop region before Windows clips scRGB highlights for GDI.

use std::time::{Duration, Instant};

use half::f16;
use image::RgbaImage;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_MODE_ROTATION_IDENTITY,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    IDXGIAdapter1, IDXGIFactory1, IDXGIOutput5, IDXGIOutputDuplication,
};
use windows::core::{Error, Interface};

const FRAME_WAIT: Duration = Duration::from_millis(250);
pub(super) const NO_FRAME: &str =
    "No new HDR desktop image. Bring the target to the foreground and capture again.";

fn failed(operation: &'static str) -> impl FnOnce(Error) -> String {
    move |error| {
        format!("HDR capture failed ({operation}): {error}. Capture again or turn off Windows HDR.")
    }
}

fn find_output(monitor: isize) -> windows::core::Result<(IDXGIAdapter1, IDXGIOutput5, RECT)> {
    // SAFETY: DXGI owns the enumerated objects; the bindings return owned COM references.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut index = 0;
    loop {
        // SAFETY: the live factory reports DXGI_ERROR_NOT_FOUND at the end of enumeration.
        let adapter = unsafe { factory.EnumAdapters1(index)? };
        for output_index in 0.. {
            // SAFETY: output indices are checked by DXGI, independently for each adapter.
            let output = match unsafe { adapter.EnumOutputs(output_index) } {
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                result => result?,
            };
            // SAFETY: the binding provides writable storage for this live output's descriptor.
            let desc = unsafe { output.GetDesc()? };
            if desc.AttachedToDesktop.as_bool() && desc.Monitor.0 as isize == monitor {
                return Ok((adapter, output.cast()?, desc.DesktopCoordinates));
            }
        }
        index += 1;
    }
}

pub(super) struct Capture {
    desktop: RECT,
    duplication: IDXGIOutputDuplication,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: Option<Staging>,
    transfer: Transfer,
}

impl Capture {
    pub(super) fn new(monitor: isize) -> Result<Self, String> {
        let (adapter, output, desktop) =
            find_output(monitor).map_err(failed("find DXGI output"))?;
        let mut device = None;
        let mut context = None;
        // SAFETY: UNKNOWN selects the explicit adapter; both out parameters live through the call.
        // Keep D3D's default multithread support. Only &mut Capture uses the immediate context.
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(failed("create D3D11 device"))?;
        let device = device.ok_or("HDR capture did not receive a D3D11 device.")?;
        let context = context.ok_or("HDR capture did not receive a D3D11 context.")?;
        // DXGI recommends including BGRA8 even when requesting FP16. Only accept FP16 below.
        let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
        // SAFETY: the device belongs to this output's adapter and formats lives through the call.
        let duplication = unsafe { output.DuplicateOutput1(&device, 0, &formats) }
            .map_err(failed("duplicate output; close other screen recorders"))?;
        // SAFETY: the duplication owns a valid output descriptor.
        if unsafe { duplication.GetDesc() }.Rotation != DXGI_MODE_ROTATION_IDENTITY {
            return Err("HDR capture requires an unrotated display. Use landscape orientation or turn off Windows HDR.".into());
        }
        Ok(Self {
            desktop,
            duplication,
            device,
            context,
            staging: None,
            transfer: Transfer::new(),
        })
    }

    pub(super) fn read(
        &mut self,
        origin: [i32; 2],
        size: [u32; 2],
        sdr_white_level: u32,
    ) -> Result<RgbaImage, String> {
        let region = source_box(self.desktop, origin, size)?;
        self.transfer.set_white(sdr_white_level)?;
        let [width, height] = size;
        let staging = match &self.staging {
            Some(s) if s.size[0] >= width && s.size[1] >= height => s,
            _ => self.staging.insert(Staging::new(&self.device, size)?),
        };
        let (mut frame, texture) = Frame::acquire(&self.duplication)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: texture is still acquired; desc is writable.
        unsafe { texture.GetDesc(&mut desc) };
        if desc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT {
            return Err("DXGI did not deliver FP16 HDR pixels. Use borderless windowed mode or turn off Windows HDR.".into());
        }
        if desc.Width != self.desktop.right.abs_diff(self.desktop.left)
            || desc.Height != self.desktop.bottom.abs_diff(self.desktop.top)
        {
            return Err("The HDR display geometry changed. Capture the target again.".into());
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the region fits the acquired desktop and the unmapped staging texture.
        // Both are single-sample FP16 resources on this device. Map waits for the copy.
        unsafe {
            self.context.CopySubresourceRegion(
                &staging.texture,
                0,
                0,
                0,
                0,
                &texture,
                0,
                Some(&region),
            );
            self.context
                .Map(&staging.texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(failed("read staging texture"))?;
        let _mapping = Mapping(&self.context, &staging.texture);
        drop(texture);
        frame.release().map_err(failed("release desktop frame"))?;

        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for y in 0..height as usize {
            // SAFETY: the mapping keeps each copied row readable and at least u16-aligned.
            // Only read the initialized width, excluding row padding and unused staging space.
            let row = unsafe {
                let ptr = mapped.pData.byte_add(y * mapped.RowPitch as usize);
                std::slice::from_raw_parts(ptr.cast::<[u16; 4]>(), width as usize)
            };
            pixels.extend(row.iter().map(|&pixel| self.transfer.rgba(pixel)));
        }
        Ok(RgbaImage::from_raw(width, height, pixels.into_flattened())
            .expect("one RGBA pixel per copied texel"))
    }
}

fn source_box(desktop: RECT, [x, y]: [i32; 2], size: [u32; 2]) -> Result<D3D11_BOX, String> {
    super::validate_capture_size(size)?;
    let [width, height] = size;
    if x < desktop.left
        || y < desktop.top
        || i64::from(x) + i64::from(width) > i64::from(desktop.right)
        || i64::from(y) + i64::from(height) > i64::from(desktop.bottom)
    {
        return Err("Move the entire capture area onto one HDR display and capture again.".into());
    }
    let left = x.abs_diff(desktop.left);
    let top = y.abs_diff(desktop.top);
    Ok(D3D11_BOX {
        left,
        top,
        front: 0,
        right: left + width,
        bottom: top + height,
        back: 1,
    })
}

struct Staging {
    texture: ID3D11Texture2D,
    size: [u32; 2],
}

impl Staging {
    fn new(device: &ID3D11Device, size: [u32; 2]) -> Result<Self, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size[0],
            Height: size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        // SAFETY: valid descriptor and out parameter; staging data is initialized by GPU copy.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .map_err(failed("create staging texture"))?;
        Ok(Self {
            texture: texture.ok_or("HDR capture did not receive a staging texture.")?,
            size,
        })
    }
}

struct Mapping<'a>(&'a ID3D11DeviceContext, &'a ID3D11Texture2D);

impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        // SAFETY: constructed once on successful Map of subresource zero, after its last read.
        unsafe { self.0.Unmap(self.1, 0) };
    }
}

struct Frame<'a>(Option<&'a IDXGIOutputDuplication>);

impl<'a> Frame<'a> {
    fn acquire(duplication: &'a IDXGIOutputDuplication) -> Result<(Self, ID3D11Texture2D), String> {
        let deadline = Instant::now() + FRAME_WAIT;
        loop {
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            if remaining == 0 {
                return Err(NO_FRAME.into());
            }
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            // SAFETY: no outstanding frame; both out parameters live through this bounded wait.
            match unsafe { duplication.AcquireNextFrame(remaining, &mut info, &mut resource) } {
                Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    return Err(NO_FRAME.into());
                }
                Err(error) => return Err(failed("acquire desktop frame")(error)),
                Ok(()) => {}
            }
            let mut guard = Self(Some(duplication));
            // A hardware pointer change alone can wake DXGI without a new desktop image.
            if info.LastPresentTime == 0 {
                guard.release().map_err(failed("release pointer frame"))?;
                continue;
            }
            let texture = resource
                .ok_or("DXGI did not return a desktop image. Capture again.")?
                .cast()
                .map_err(failed("open desktop texture"))?;
            return Ok((guard, texture));
        }
    }

    fn release(&mut self) -> windows::core::Result<()> {
        if let Some(duplication) = self.0.take() {
            // SAFETY: each successful acquisition is released once, including on early returns.
            unsafe { duplication.ReleaseFrame()? };
        }
        Ok(())
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

/// Cache the transfer by raw binary16 code, so even full-screen reads use three lookups per pixel.
struct Transfer {
    white: u32,
    srgb: Box<[u8; 1 << 16]>,
}

impl Transfer {
    fn new() -> Self {
        Self {
            white: 0,
            srgb: Box::new([0; 1 << 16]),
        }
    }

    fn set_white(&mut self, white: u32) -> Result<(), String> {
        if white == 0 {
            return Err(
                "Windows reported no SDR white level. Check the HDR display settings.".into(),
            );
        }
        if self.white == white {
            return Ok(());
        }
        self.white = white;
        let scale = white as f32 / 1000.0;
        // Positive half-floats are ordered by bits. Negatives and NaNs stay black.
        for bits in 0..=f16::INFINITY.to_bits() {
            let linear = f16::from_bits(bits).to_f32() / scale;
            if linear >= 1.0 {
                self.srgb[bits as usize..=f16::INFINITY.to_bits() as usize].fill(255);
                break;
            }
            let encoded = if linear <= 0.003_130_8 {
                12.92 * linear
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            };
            self.srgb[bits as usize] = (encoded * 255.0).round() as u8;
        }
        Ok(())
    }

    fn rgba(&self, [r, g, b, _]: [u16; 4]) -> [u8; 4] {
        [
            self.srgb[r as usize],
            self.srgb[g as usize],
            self.srgb[b as usize],
            255,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_before_clipping_and_tracks_white_changes() {
        let mut transfer = Transfer::new();
        let pixel = [1.5, 3.0, -0.5, 0.0].map(|v| f16::from_f32(v).to_bits());
        transfer.set_white(1000).unwrap();
        assert_eq!(transfer.rgba(pixel), [255, 255, 0, 255]);
        transfer.set_white(3000).unwrap();
        assert_eq!(transfer.rgba(pixel), [188, 255, 0, 255]);
        let dark = [0.003, 0.009, 0.0, 1.0].map(|v| f16::from_f32(v).to_bits());
        assert_eq!(transfer.rgba(dark), [3, 10, 0, 255]);
    }

    #[test]
    fn scrgb_round_trips_the_sdr_ramp_across_white_level_changes() {
        let mut transfer = Transfer::new();
        for white in [1000, 1500, 3000, 5000, 1000] {
            transfer.set_white(white).unwrap();
            let encode = |v: u8| {
                let c = f32::from(v) / 255.0;
                let linear = if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                };
                f16::from_f32(linear * white as f32 / 1000.0).to_bits()
            };
            for v in 0..=255 {
                let pixel = [encode(255), encode(v), encode(255 - v), 0];
                assert_eq!(transfer.rgba(pixel), [255, v, 255 - v, 255]);
            }
        }
        assert!(transfer.set_white(0).is_err());
    }

    #[test]
    fn negative_desktop_origin_and_exclusive_output_edges() {
        let desktop = RECT {
            left: -800,
            top: -50,
            right: 0,
            bottom: 550,
        };
        let region = source_box(desktop, [-3, 548], [3, 2]).unwrap();
        assert_eq!(
            [region.left, region.top, region.right, region.bottom],
            [797, 598, 800, 600]
        );
        assert!(source_box(desktop, [-801, 0], [1, 1]).is_err());
        assert!(source_box(desktop, [-3, 548], [3, 3]).is_err());
        assert!(source_box(desktop, [i32::MAX, 0], [1, 1]).is_err());
    }
}

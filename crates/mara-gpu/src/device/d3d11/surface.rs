//! The flip model swapchain of one window.
//!
//! No stretching while resizing (`DXGI_SCALING_NONE`), one queued frame, vsync
//! presents. The tearing flag is set where the system allows it, so that a
//! future low latency mode (and variable refresh) does not need a new chain.
//! Swapchains made for an `HWND` cannot blend with the desktop, so transparent
//! windows are opaque, as in the CPU tier.

use std::sync::Arc;

use raw_window_handle::RawWindowHandle;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{BOOL, Interface};

use super::{GpuError, Presented, WindowTarget, error};

pub(crate) struct D3d11Surface {
    swapchain: IDXGISwapChain1,
    flags: u32,
    width: u32,
    height: u32,
}

fn hwnd<W: WindowTarget>(window: &W) -> Result<HWND, GpuError> {
    let handle = window
        .window_handle()
        .map_err(|e| GpuError::new(format!("no window handle: {e}")))?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Ok(HWND(win32.hwnd.get() as *mut _)),
        _ => Err(GpuError::new("not a Win32 window")),
    }
}

fn allows_tearing(factory: &IDXGIFactory2) -> bool {
    let Ok(factory) = factory.cast::<IDXGIFactory5>() else {
        return false;
    };
    let mut allowed = BOOL::default();
    // SAFETY: the out buffer is a BOOL, the type this feature returns.
    let result = unsafe {
        factory.CheckFeatureSupport(
            DXGI_FEATURE_PRESENT_ALLOW_TEARING,
            (&raw mut allowed).cast(),
            std::mem::size_of::<BOOL>() as u32,
        )
    };
    result.is_ok() && allowed.as_bool()
}

impl D3d11Surface {
    pub(super) fn new<W: WindowTarget>(
        device: &ID3D11Device,
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        let hwnd = hwnd(window.as_ref())?;
        let dxgi = device
            .cast::<IDXGIDevice>()
            .map_err(|e| error("no DXGI device", e))?;
        // SAFETY: a getter on a live interface.
        let adapter = unsafe { dxgi.GetAdapter() }.map_err(|e| error("no DXGI adapter", e))?;
        // SAFETY: as above; a DXGI adapter's parent is its factory.
        let factory: IDXGIFactory2 =
            unsafe { adapter.GetParent() }.map_err(|e| error("no DXGI factory", e))?;
        let flags = if allows_tearing(&factory) {
            DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32
        } else {
            0
        };
        let (width, height) = (width.max(1), height.max(1));
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_NONE,
            // Sequential keeps the buffers, which dirty rects require.
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: flags,
        };
        // SAFETY: a valid window and description; the chain only references the
        // window handle, which the caller keeps alive with the surface.
        let swapchain = unsafe { factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None) }
            .map_err(|e| error("CreateSwapChainForHwnd", e))?;
        // The application owns fullscreen; DXGI must not grab Alt+Enter.
        // SAFETY: the factory that made the chain, and a valid window.
        let _ = unsafe { factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER) };
        Ok(Self {
            swapchain,
            flags,
            width,
            height,
        })
    }

    pub(super) fn resize(
        &mut self,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
    ) -> windows::core::Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        // SAFETY: no reference to a back buffer outlives `present`; flushing
        // releases the deferred ones.
        unsafe {
            context.ClearState();
            context.Flush();
            self.swapchain.ResizeBuffers(
                0,
                width,
                height,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(self.flags as i32),
            )?;
        }
        (self.width, self.height) = (width, height);
        Ok(())
    }

    pub(super) fn present(
        &mut self,
        context: &ID3D11DeviceContext,
        canvas: &ID3D11Texture2D,
        canvas_size: [u32; 2],
        damage: &[[u32; 4]],
    ) -> windows::core::Result<Presented> {
        // SAFETY: buffer 0 exists; it is dropped before this function returns.
        let back: ID3D11Texture2D = unsafe { self.swapchain.GetBuffer(0)? };
        let area = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: canvas_size[0].min(self.width),
            bottom: canvas_size[1].min(self.height),
            back: 1,
        };
        // SAFETY: same format, and the box lies inside both textures.
        unsafe {
            context.CopySubresourceRegion(&back, 0, 0, 0, 0, canvas, 0, Some(&area));
        }
        drop(back);
        // Dirty rects tell the compositor how little changed.
        let mut rects: Vec<RECT> = damage
            .iter()
            .filter_map(|&[x, y, w, h]| {
                let right = (x + w).min(self.width);
                let bottom = (y + h).min(self.height);
                (x < right && y < bottom).then_some(RECT {
                    left: x as i32,
                    top: y as i32,
                    right: right as i32,
                    bottom: bottom as i32,
                })
            })
            .collect();
        let parameters = DXGI_PRESENT_PARAMETERS {
            DirtyRectsCount: rects.len() as u32,
            pDirtyRects: if rects.is_empty() {
                std::ptr::null_mut()
            } else {
                rects.as_mut_ptr()
            },
            pScrollRect: std::ptr::null_mut(),
            pScrollOffset: std::ptr::null_mut(),
        };
        // SAFETY: the parameters point at `rects`, alive across the call.
        let result = unsafe { self.swapchain.Present1(1, DXGI_PRESENT(0), &parameters) };
        if result == windows::Win32::Foundation::DXGI_STATUS_OCCLUDED {
            return Ok(Presented::Skipped);
        }
        result.ok()?;
        Ok(Presented::Shown)
    }
}

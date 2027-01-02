//! Transfer DXVA decoder surfaces through Mara's D3D11 shared texture path.
//! The decoder's array slices are held only until the producer copy is queued.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mara_scene::{
    SharedFormat, SharedHandle, SharedSync, SharedTexture, SharedVideoReadback, VideoFrame,
};
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, HMODULE, S_OK};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Graphics::Dxgi::{
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIDevice, IDXGIKeyedMutex,
    IDXGIResource1,
};
use windows::Win32::Media::MediaFoundation::{IMFDXGIBuffer, IMFDXGIDeviceManager, IMFSample};
use windows::core::{Interface, PCWSTR};

use super::api::{Api, required};
use super::frames::{Layout, copy_planes};

const POOL: usize = 4;
const KEY: u64 = 0;
const WAIT_MS: u32 = 4;
static NEXT: AtomicU64 = AtomicU64::new(1);

struct NtHandle(isize);

impl Drop for NtHandle {
    fn drop(&mut self) {
        // SAFETY: this is a unique NT handle from CreateSharedHandle.
        let _ = unsafe { CloseHandle(HANDLE(self.0 as *mut c_void)) };
    }
}

struct Surface {
    texture: ID3D11Texture2D,
    mutex: IDXGIKeyedMutex,
    handle: NtHandle,
    id: u64,
    size: (u32, u32),
}

impl Surface {
    fn lock(&self) -> Option<Locked<'_>> {
        // SAFETY: this interface is live. Only S_OK denotes acquisition;
        // timeout and abandoned are successful HRESULT values, too.
        let hr = unsafe {
            (Interface::vtable(&self.mutex).AcquireSync)(self.mutex.as_raw(), KEY, WAIT_MS)
        };
        (hr == S_OK).then(|| Locked(&self.mutex))
    }
}

struct Locked<'a>(&'a IDXGIKeyedMutex);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: this guard exists only after a successful acquisition.
        let _ = unsafe { self.0.ReleaseSync(KEY) };
    }
}

struct Staging {
    texture: ID3D11Texture2D,
    size: (u32, u32),
}

struct Device {
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: Mutex<Option<Staging>>,
}

impl Device {
    fn texture(&self, size: (u32, u32), staging: bool) -> windows::core::Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: if staging {
                D3D11_USAGE_STAGING
            } else {
                D3D11_USAGE_DEFAULT
            },
            BindFlags: if staging {
                0
            } else {
                D3D11_BIND_SHADER_RESOURCE.0 as u32
            },
            CPUAccessFlags: if staging {
                D3D11_CPU_ACCESS_READ.0 as u32
            } else {
                0
            },
            MiscFlags: if staging {
                0
            } else {
                (D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX).0
                    as u32
            },
        };
        let mut texture = None;
        // SAFETY: valid descriptor and out pointer. No CPU initial data is supplied.
        unsafe { self.d3d.CreateTexture2D(&desc, None, Some(&mut texture))? };
        required(texture)
    }

    fn surface(&self, size: (u32, u32)) -> windows::core::Result<Surface> {
        let texture = self.texture(size, false)?;
        let mutex = texture.cast()?;
        let resource = texture.cast::<IDXGIResource1>()?;
        // SAFETY: this is a shareable NT-handle texture, unnamed and non-inheritable.
        let handle = unsafe {
            resource.CreateSharedHandle(
                None,
                (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0,
                PCWSTR::null(),
            )
        }?;
        Ok(Surface {
            texture,
            mutex,
            handle: NtHandle(handle.0 as isize),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            size,
        })
    }

    fn readback(&self, surface: &Surface, layout: Layout, pts: Duration) -> Option<VideoFrame> {
        let mut staging = self.staging.lock().unwrap_or_else(PoisonError::into_inner);
        if staging
            .as_ref()
            .is_none_or(|entry| entry.size != surface.size)
        {
            *staging = Some(Staging {
                texture: self.texture(surface.size, true).ok()?,
                size: surface.size,
            });
        }
        let staging = staging.as_ref()?;
        let access = surface.lock()?;
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both resources belong to this device and have matching
        // dimensions. The keyed mutex covers all accesses to the source.
        // The staging slot lock prevents concurrent copies/maps of this slot.
        unsafe {
            self.context
                .CopyResource(&staging.texture, &surface.texture);
            self.context.Flush();
        }
        drop(access);
        // SAFETY: this context is multithread-protected, and the staging slot
        // remains locked until the paired Unmap below.
        unsafe {
            self.context
                .Map(&staging.texture, 0, D3D11_MAP_READ, 0, Some(&mut map))
        }
        .ok()?;
        let mapped = Mapped {
            context: &self.context,
            staging: &staging.texture,
        };
        let stride = map.RowPitch as usize;
        let h = staging.size.1 as usize;
        if map.pData.is_null() || stride < staging.size.0 as usize {
            return None;
        }
        let length = stride.checked_mul(h + h / 2)?;
        // SAFETY: mapped NV12 staging memory is RowPitch * (height + height/2)
        // bytes. The guard keeps the map and its texture live.
        let bytes = unsafe { std::slice::from_raw_parts(map.pData.cast::<u8>(), length) };
        let (width, height) = layout.size;
        let (y, uv) = copy_planes(bytes, stride, width, height).ok()?;
        drop(mapped);
        layout.from_planes(y, uv, stride, pts).ok()
    }
}

struct Mapped<'a> {
    context: &'a ID3D11DeviceContext,
    staging: &'a ID3D11Texture2D,
}

impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: balances the successful Map, while holding the slot lock.
        unsafe { self.context.Unmap(self.staging, 0) };
    }
}

pub(super) struct Gpu {
    pub(super) manager: IMFDXGIDeviceManager,
    device: Arc<Device>,
    pool: Vec<Arc<Surface>>,
}

impl Gpu {
    pub(super) fn new(api: &Api) -> windows::core::Result<Self> {
        let (mut d3d, mut context) = (None, None);
        // SAFETY: same default hardware adapter and feature level as Mara's
        // D3D11 renderer. The device also permits calls from the MF threads.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut context),
            )?;
        }
        let (d3d, context) = (required(d3d)?, required(context)?);
        let multithread = context.cast::<ID3D11Multithread>()?;
        let dxgi = d3d.cast::<IDXGIDevice>()?;
        let (mut token, mut manager) = (0, None);
        // SAFETY: interfaces and out pointers are live. Multithread protection
        // makes calls from MF's MTA and the CPU renderer safe. DXGI description
        // is used to reject the Microsoft software device.
        unsafe {
            let _ = multithread.SetMultithreadProtected(true);
            if dxgi.GetAdapter()?.GetDesc()?.VendorId == 0x1414 {
                return Err(E_FAIL.into());
            }
            (api.dxgi_manager)(&mut token, &mut manager).ok()?;
        }
        let manager = required(manager)?;
        // SAFETY: the manager was created with this token and takes a device reference.
        unsafe { manager.ResetDevice(&d3d, token)? };
        Ok(Self {
            manager,
            device: Arc::new(Device {
                d3d,
                context,
                staging: Mutex::default(),
            }),
            pool: Vec::new(),
        })
    }

    pub(super) fn alive(&self) -> bool {
        // SAFETY: a scalar query on the live D3D11 device.
        unsafe { self.device.d3d.GetDeviceRemovedReason() }.is_ok()
    }

    pub(super) fn picture(
        &mut self,
        layout: Layout,
        sample: &IMFSample,
        pts: Duration,
    ) -> Option<VideoFrame> {
        // SAFETY: the worker owns the sample, whose first buffer may wrap a DXGI surface.
        let buffer = unsafe { sample.GetBufferByIndex(0) }
            .ok()?
            .cast::<IMFDXGIBuffer>()
            .ok()?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: the IID and pointer agree and GetResource transfers a reference.
        unsafe { buffer.GetResource(&ID3D11Texture2D::IID, &mut raw) }.ok()?;
        if raw.is_null() {
            return None;
        }
        // SAFETY: the successful call returned the requested texture interface.
        let source = unsafe { ID3D11Texture2D::from_raw(raw) };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: scalar getter with a live out pointer, and the sample owns this slice.
        let index = unsafe {
            source.GetDesc(&mut desc);
            buffer.GetSubresourceIndex().ok()?
        };
        let (w, h) = layout.size;
        let size = (w.next_multiple_of(2), h.next_multiple_of(2));
        if desc.Format != DXGI_FORMAT_NV12
            || desc.Width < size.0
            || desc.Height < size.1
            || desc.MipLevels != 1
            || index >= desc.ArraySize
        {
            return None;
        }
        // SAFETY: a live resource supplies its own device. CopySubresourceRegion
        // requires both textures on the same device, even on a shared adapter.
        if unsafe { source.GetDevice() }.ok()? != self.device.d3d {
            return None;
        }
        let surface = self.take_surface(size)?;
        let lock = surface.lock()?;
        let region = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: size.0,
            bottom: size.1,
            back: 1,
        };
        // SAFETY: both textures are NV12 on the same device, the subresource
        // exists, bounds are even and fit both resources, and the keyed mutex
        // prevents importers from sampling while we issue the producer copy.
        unsafe {
            self.device.context.CopySubresourceRegion(
                &surface.texture,
                0,
                0,
                0,
                0,
                &source,
                index,
                Some(&region),
            );
            self.device.context.Flush();
        }
        drop(lock);
        if !self.alive() {
            return None;
        }
        let device = Arc::clone(&self.device);
        let keep_surface = Arc::clone(&surface);
        let fallback =
            SharedVideoReadback::new(move || device.readback(&keep_surface, layout, pts));
        let shared = SharedTexture {
            handle: SharedHandle::D3d11 {
                handle: surface.handle.0,
            },
            texture_id: surface.id,
            format: SharedFormat::Nv12,
            sync: SharedSync::KeyedMutex {
                acquire: KEY,
                release: KEY,
                timeout_ms: WAIT_MS,
            },
            keep_alive: Some(Arc::new(fallback)),
        };
        VideoFrame::shared(w, h, shared)
            .ok()
            .map(|frame| layout.decorate(frame, pts))
    }

    fn take_surface(&mut self, size: (u32, u32)) -> Option<Arc<Surface>> {
        self.pool.retain(|surface| surface.size == size);
        if let Some(surface) = self
            .pool
            .iter()
            .find(|surface| Arc::strong_count(surface) == 1)
        {
            return Some(Arc::clone(surface));
        }
        if self.pool.len() >= POOL {
            return None;
        }
        let surface = Arc::new(self.device.surface(size).ok()?);
        self.pool.push(Arc::clone(&surface));
        Some(surface)
    }
}

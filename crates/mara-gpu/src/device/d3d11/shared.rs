//! Textures another Direct3D 11 device wrote, such as a hardware decoder's,
//! opened from their NT handles and synchronized around each submission. No
//! copy passes through main memory.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mara_scene::{SharedFormat, SharedHandle, SharedSync, SharedTexture};
use windows::Win32::Foundation::{HANDLE, S_OK};
use windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2D;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_R8_UNORM,
    DXGI_FORMAT_R8G8_UNORM,
};
use windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex;
use windows::core::Interface;

use super::{D3d11Device, Texture};
use crate::device::{Format, TexDesc, TexId};

#[derive(Default)]
pub(super) struct Shared {
    mutexes: HashMap<TexId, IDXGIKeyedMutex>,
    /// Each texture's fence. Never looked up by handle alone: Windows gives a
    /// closed handle's number to the next object, so a new fence would be
    /// taken for the old one and nobody would signal what is waited for.
    fences: HashMap<TexId, Fence>,
    /// Why a texture was left out of the last submission.
    error: Option<String>,
}

#[derive(Clone)]
struct Fence {
    handle: isize,
    fence: ID3D11Fence,
    /// The last value signalled, shared by the planes of one picture.
    signalled: Arc<AtomicU64>,
}

/// What one submission holds until its draws are recorded.
#[derive(Default)]
pub(super) struct Held {
    mutexes: Vec<(IDXGIKeyedMutex, u64)>,
    signals: Vec<(Fence, u64)>,
    /// Textures that could not be had: draws reading them are skipped.
    pub(super) blocked: Vec<TexId>,
}

impl Shared {
    pub(super) fn forget(&mut self, id: TexId) {
        self.mutexes.remove(&id);
        self.fences.remove(&id);
    }

    pub(super) fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }
}

/// `AcquireSync` reports a timeout or an abandoned mutex as success codes,
/// which the safe wrapper would pass as success.
fn acquire(mutex: &IDXGIKeyedMutex, key: u64, timeout_ms: u32) -> bool {
    // SAFETY: the interface is alive and the call takes plain values.
    let result = unsafe {
        (Interface::vtable(mutex).AcquireSync)(Interface::as_raw(mutex), key, timeout_ms)
    };
    result == S_OK
}

impl D3d11Device {
    pub(super) fn open_shared(
        &mut self,
        shared: &SharedTexture,
        (width, height): (u32, u32),
    ) -> Result<[Option<TexId>; 2], String> {
        // Windows has only this kind of handle.
        let SharedHandle::D3d11 { handle } = shared.handle;
        let device: ID3D11Device1 = self
            .device
            .cast()
            .map_err(|e| format!("shared textures need Direct3D 11.1: {e}"))?;
        // SAFETY: a bad handle makes the call fail, it is not dereferenced.
        let texture: ID3D11Texture2D =
            unsafe { device.OpenSharedResource1(HANDLE(handle as *mut c_void)) }
                .map_err(|e| format!("could not open the shared texture: {e}"))?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: a getter into a live local.
        unsafe { texture.GetDesc(&mut desc) };
        let (format, planes): (DXGI_FORMAT, &[(DXGI_FORMAT, Format)]) = match shared.format {
            SharedFormat::Nv12 => (
                DXGI_FORMAT_NV12,
                &[
                    (DXGI_FORMAT_R8_UNORM, Format::R8),
                    (DXGI_FORMAT_R8G8_UNORM, Format::Rg8),
                ],
            ),
            SharedFormat::Bgra8 => (
                DXGI_FORMAT_B8G8R8A8_UNORM,
                &[(DXGI_FORMAT_B8G8R8A8_UNORM, Format::Bgra8)],
            ),
        };
        if desc.Format != format || desc.ArraySize != 1 {
            return Err(format!(
                "the shared texture is format {} with {} slices, expected {} with 1",
                desc.Format.0, desc.ArraySize, format.0
            ));
        }
        if desc.Width < width || desc.Height < height {
            return Err(format!(
                "the shared texture is {}x{}, smaller than the {width}x{height} frame",
                desc.Width, desc.Height
            ));
        }
        if desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 == 0 {
            return Err("the shared texture cannot be read by shaders".to_owned());
        }
        let mut fence = None;
        let mutex = match shared.sync {
            SharedSync::KeyedMutex { .. } => Some(
                texture
                    .cast::<IDXGIKeyedMutex>()
                    .map_err(|e| format!("the shared texture has no keyed mutex: {e}"))?,
            ),
            SharedSync::Fence { handle, .. } => {
                fence = Some(self.open_fence(handle)?);
                None
            }
            SharedSync::None => None,
        };
        // All views before any texture is registered: a failure for the second
        // plane must not leave the first one behind.
        let mut views = [None, None];
        for (slot, &(view_format, plane)) in views.iter_mut().zip(planes) {
            let view = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: view_format,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV {
                        MostDetailedMip: 0,
                        MipLevels: 1,
                    },
                },
            };
            let mut created = None;
            // SAFETY: a valid view description and a live out pointer.
            unsafe {
                self.device
                    .CreateShaderResourceView(&texture, Some(&view), Some(&mut created))
            }
            .map_err(|e| format!("no view of the shared texture: {e}"))?;
            let view = created.ok_or_else(|| "no view of the shared texture".to_owned())?;
            *slot = Some((view, plane));
        }
        Ok(views.map(|view| {
            let (view, format) = view?;
            let id = self.insert(Texture {
                texture: texture.clone(),
                view,
                target: None,
                desc: TexDesc {
                    width: desc.Width,
                    height: desc.Height,
                    format,
                    target: false,
                },
            });
            if let Some(mutex) = &mutex {
                self.shared.mutexes.insert(id, mutex.clone());
            }
            if let Some(fence) = &fence {
                self.shared.fences.insert(id, fence.clone());
            }
            Some(id)
        }))
    }

    fn open_fence(&self, handle: isize) -> Result<Fence, String> {
        let device: ID3D11Device5 = self
            .device
            .cast()
            .map_err(|e| format!("fences need Direct3D 11.4: {e}"))?;
        let mut fence: Option<ID3D11Fence> = None;
        // SAFETY: a bad handle makes the call fail; the out pointer is live.
        unsafe { device.OpenSharedFence(HANDLE(handle as *mut c_void), &mut fence) }
            .map_err(|e| format!("could not open the shared fence: {e}"))?;
        let fence = fence.ok_or_else(|| "could not open the shared fence".to_owned())?;
        Ok(Fence {
            handle,
            fence,
            signalled: Arc::default(),
        })
    }

    /// The fence of a texture, opened again if its frames now name another.
    fn fence_of(&mut self, id: TexId, handle: isize) -> Result<Fence, String> {
        if let Some(fence) = self.shared.fences.get(&id)
            && fence.handle == handle
        {
            return Ok(fence.clone());
        }
        let fence = self.open_fence(handle)?;
        self.shared.fences.insert(id, fence.clone());
        Ok(fence)
    }

    /// Waits for every shared texture a submission reads.
    pub(super) fn acquire_shared(&mut self, shared: &[(TexId, SharedSync)]) -> Held {
        let mut held = Held::default();
        for (id, sync) in shared {
            match *sync {
                SharedSync::None => {}
                SharedSync::KeyedMutex {
                    acquire: key,
                    release,
                    timeout_ms,
                } => {
                    let Some(mutex) = self.shared.mutexes.get(id) else {
                        continue;
                    };
                    if acquire(mutex, key, timeout_ms) {
                        held.mutexes.push((mutex.clone(), release));
                    } else {
                        self.block(&mut held, *id, "the decoder kept the keyed mutex");
                    }
                }
                SharedSync::Fence {
                    handle,
                    wait,
                    signal,
                } => {
                    let waited = self.fence_of(*id, handle).and_then(|fence| {
                        let context: ID3D11DeviceContext4 = self
                            .context
                            .cast()
                            .map_err(|e| format!("fences need Direct3D 11.4: {e}"))?;
                        // SAFETY: the fence belongs to this device.
                        unsafe { context.Wait(&fence.fence, wait) }
                            .map_err(|e| format!("could not wait for the fence: {e}"))?;
                        Ok(fence)
                    });
                    match waited {
                        Ok(fence) => held.signals.extend(signal.map(|value| (fence, value))),
                        Err(error) => self.block(&mut held, *id, &error),
                    }
                }
            }
        }
        held
    }

    fn block(&mut self, held: &mut Held, id: TexId, why: &str) {
        // The other plane of the same picture goes with it.
        let texture = self.texture(id).ok().map(|t| t.texture.as_raw());
        for (index, slot) in self.textures.iter().enumerate() {
            if slot.as_ref().map(|t| t.texture.as_raw()) == texture {
                held.blocked.push(TexId(index as u32));
            }
        }
        self.shared.error = Some(why.to_owned());
    }

    /// Hands the textures back once the draws are recorded.
    pub(super) fn release_shared(&mut self, held: Held) {
        for (mutex, key) in held.mutexes {
            // SAFETY: acquired in `acquire_shared`.
            if let Err(e) = unsafe { mutex.ReleaseSync(key) } {
                self.shared.error = Some(format!("could not release the keyed mutex: {e}"));
            }
        }
        if held.signals.is_empty() {
            return;
        }
        let Ok(context) = self.context.cast::<ID3D11DeviceContext4>() else {
            return;
        };
        for (fence, value) in held.signals {
            if value > fence.signalled.load(Ordering::Relaxed) {
                // SAFETY: the fence belongs to this device.
                if let Err(e) = unsafe { context.Signal(&fence.fence, value) } {
                    self.shared.error = Some(format!("could not signal the fence: {e}"));
                }
                fence.signalled.store(value, Ordering::Relaxed);
            }
        }
        // The producer may be waiting on the fence.
        // SAFETY: the immediate context of this device.
        unsafe { self.context.Flush() };
    }
}

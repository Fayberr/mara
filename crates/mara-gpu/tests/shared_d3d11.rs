//! Shared textures from a second Direct3D 11 device, standing in for a
//! hardware decoder: shown without passing through main memory, synchronized
//! by a keyed mutex or a fence.

#![cfg(windows)]

mod common;

use std::error::Error;
use std::sync::Arc;

use common::*;
use mara_gpu::{Adapter, Canvas, Gpu};
use mara_scene::{
    Damage, Op, Scene, SharedFormat, SharedHandle, SharedSync, SharedTexture, VideoFrame, VideoId,
    VideoOp, VideoPlane,
};
use mara_types::{Color, Rect};
use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIKeyedMutex, IDXGIResource1,
};
use windows::core::{Interface, PCWSTR};

const W: u32 = 64;
const H: u32 = 48;

/// Luma rows followed by interleaved chroma rows, as NV12 lies in memory.
fn picture() -> Vec<u8> {
    let luma = (0..W * H).map(|i| (16 + (i % W) * 3 + (i / W)) as u8);
    let chroma = (0..W * H / 2).map(|i| (40 + (i % W) * 2 + (i / W) * 3) as u8);
    luma.chain(chroma).collect()
}

struct Decoder {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

impl Decoder {
    fn new() -> Result<Self, Box<dyn Error>> {
        let driver = match adapter() {
            Adapter::Hardware => D3D_DRIVER_TYPE_HARDWARE,
            Adapter::Software => D3D_DRIVER_TYPE_WARP,
        };
        let (mut device, mut context) = (None, None);
        // SAFETY: all out pointers are live locals.
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        Ok(Self {
            device: device.ok_or("no device")?,
            context: context.ok_or("no context")?,
        })
    }

    /// An NV12 texture holding `picture`, shared by NT handle.
    fn texture(
        &self,
        misc: D3D11_RESOURCE_MISC_FLAG,
    ) -> Result<(ID3D11Texture2D, HANDLE), Box<dyn Error>> {
        let data = picture();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: W,
            Height: H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: misc.0 as u32,
        };
        let initial = D3D11_SUBRESOURCE_DATA {
            pSysMem: data.as_ptr().cast(),
            SysMemPitch: W,
            SysMemSlicePitch: 0,
        };
        let mut texture = None;
        // SAFETY: the data covers both NV12 planes at the pitch given.
        unsafe {
            self.device
                .CreateTexture2D(&desc, Some(&initial), Some(&mut texture))?;
        }
        let texture = texture.ok_or("no texture")?;
        let resource: IDXGIResource1 = texture.cast()?;
        // SAFETY: the texture was made shareable.
        let handle = unsafe {
            resource.CreateSharedHandle(
                None,
                DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                PCWSTR::null(),
            )?
        };
        // SAFETY: the immediate context of this device.
        unsafe { self.context.Flush() };
        Ok((texture, handle))
    }
}

fn scene(frame: VideoFrame) -> Scene {
    let mut scene = Scene::new((96, 80), Color::WHITE);
    let dest = Rect::new(8.0, 8.0, W as f32 * 1.25, H as f32 * 1.25);
    scene.push(Op::Video(VideoOp::new(
        VideoId(1),
        1,
        Arc::new(frame),
        dest,
    )));
    scene
}

/// The same picture uploaded from memory, drawn by the CPU tier.
fn expected() -> Vec<u32> {
    let data = picture();
    let (luma, chroma) = data.split_at((W * H) as usize);
    let frame = VideoFrame::nv12(
        W,
        H,
        VideoPlane::new(luma.to_vec(), W as usize),
        VideoPlane::new(chroma.to_vec(), W as usize),
    )
    .expect("fits");
    cpu_pixels(&scene(frame))
}

fn shared(handle: HANDLE, id: u64, sync: SharedSync) -> VideoFrame {
    let texture = SharedTexture {
        handle: SharedHandle::D3d11 {
            handle: handle.0 as isize,
        },
        texture_id: id,
        format: SharedFormat::Nv12,
        sync,
        keep_alive: None,
    };
    VideoFrame::shared(W, H, texture).expect("fits")
}

#[test]
fn a_keyed_mutex_texture_shows_without_a_copy() -> Result<(), Box<dyn Error>> {
    let decoder = Decoder::new()?;
    let (texture, handle) = decoder
        .texture(D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX)?;
    let mutex: IDXGIKeyedMutex = texture.cast()?;
    let mut gpu = Gpu::headless(adapter())?;
    let mut canvas = Canvas::default();
    let sync = SharedSync::KeyedMutex {
        acquire: 0,
        release: 0,
        timeout_ms: 100,
    };
    let scene = scene(shared(handle, 1, sync));
    // Twice: a redraw acquires again.
    for round in 0..2 {
        gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
        assert_eq!(gpu.video_error(), None, "round {round}");
        let d = compare(&expected(), &gpu.read(&canvas)?);
        assert!(d.max <= 1, "round {round}: {d:?}");
    }
    // While the decoder holds it, the picture is left out and reported.
    // SAFETY: the mutex of our own texture.
    unsafe { mutex.AcquireSync(0, 100)? };
    gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
    assert!(gpu.video_error().is_some_and(|e| e.contains("keyed mutex")));
    assert!(gpu.read(&canvas)?.iter().all(|&p| p == 0xffff_ffff));
    // SAFETY: acquired just above.
    unsafe { mutex.ReleaseSync(0)? };
    gpu.render(&mut canvas, &scene, &Damage::Full, &mut DemoFont)?;
    assert_eq!(gpu.video_error(), None);
    assert!(compare(&expected(), &gpu.read(&canvas)?).max <= 1);
    assert_eq!(gpu.memory().video_bytes, 0, "nothing was uploaded");
    gpu.release(canvas);
    // SAFETY: our own handle.
    unsafe { CloseHandle(handle)? };
    Ok(())
}

#[test]
fn a_fence_is_waited_for_and_signalled() -> Result<(), Box<dyn Error>> {
    let decoder = Decoder::new()?;
    let (_texture, handle) =
        decoder.texture(D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED)?;
    let device: ID3D11Device5 = decoder.device.cast()?;
    let context: ID3D11DeviceContext4 = decoder.context.cast()?;
    let mut fence: Option<ID3D11Fence> = None;
    // SAFETY: a live out pointer.
    unsafe { device.CreateFence(0, D3D11_FENCE_FLAG_SHARED, &mut fence)? };
    let fence = fence.ok_or("no fence")?;
    // Signalling needs write access, which GENERIC_ALL gives.
    // SAFETY: the fence was made shareable.
    let fence_handle = unsafe { fence.CreateSharedHandle(None, GENERIC_ALL.0, PCWSTR::null())? };
    // SAFETY: the decoder's own fence.
    unsafe {
        context.Signal(&fence, 1)?;
        decoder.context.Flush();
    }
    let mut gpu = Gpu::headless(adapter())?;
    let sync = SharedSync::Fence {
        handle: fence_handle.0 as isize,
        wait: 1,
        signal: Some(2),
    };
    let actual = gpu_pixels(&mut gpu, &scene(shared(handle, 2, sync)))?;
    assert_eq!(gpu.video_error(), None);
    assert!(compare(&expected(), &actual).max <= 1);
    gpu.finish()?;
    // SAFETY: a getter on our fence.
    assert!(unsafe { fence.GetCompletedValue() } >= 2);
    // SAFETY: our own handles.
    unsafe {
        CloseHandle(fence_handle)?;
        CloseHandle(handle)?;
    }
    Ok(())
}

/// A fence of `decoder` at value 1, and a handle that may signal it.
fn fence_at_one(decoder: &Decoder) -> Result<(ID3D11Fence, HANDLE), Box<dyn Error>> {
    let device: ID3D11Device5 = decoder.device.cast()?;
    let context: ID3D11DeviceContext4 = decoder.context.cast()?;
    let mut fence: Option<ID3D11Fence> = None;
    // SAFETY: a live out pointer.
    unsafe { device.CreateFence(0, D3D11_FENCE_FLAG_SHARED, &mut fence)? };
    let fence = fence.ok_or("no fence")?;
    // SAFETY: the fence was made shareable.
    let handle = unsafe { fence.CreateSharedHandle(None, GENERIC_ALL.0, PCWSTR::null())? };
    // SAFETY: the decoder's own fence.
    unsafe {
        context.Signal(&fence, 1)?;
        decoder.context.Flush();
    }
    Ok((fence, handle))
}

#[test]
fn a_new_fence_behind_an_old_handle_number_is_the_one_used() -> Result<(), Box<dyn Error>> {
    let decoder = Decoder::new()?;
    let (_texture, handle) =
        decoder.texture(D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED)?;
    let mut gpu = Gpu::headless(adapter())?;
    let sync = |fence: HANDLE| SharedSync::Fence {
        handle: fence.0 as isize,
        wait: 1,
        signal: Some(2),
    };
    let (first, first_handle) = fence_at_one(&decoder)?;
    gpu_pixels(&mut gpu, &scene(shared(handle, 10, sync(first_handle))))?;
    gpu.finish()?;
    // SAFETY: our own handle, which is ours to close.
    unsafe { CloseHandle(first_handle)? };

    // As a restarted stream would: a new fence, whose handle Windows usually
    // gives the number just freed.
    let mut spares = Vec::new();
    let mut reused = None;
    for _ in 0..64 {
        let (fence, again) = fence_at_one(&decoder)?;
        if again == first_handle {
            reused = Some((fence, again));
            break;
        }
        spares.push((fence, again));
    }
    let (second, second_handle) = reused.ok_or("Windows did not reuse the handle number")?;
    gpu_pixels(&mut gpu, &scene(shared(handle, 11, sync(second_handle))))?;
    assert_eq!(gpu.video_error(), None);
    gpu.finish()?;
    // SAFETY: getters on our fences.
    let (first, second) = unsafe { (first.GetCompletedValue(), second.GetCompletedValue()) };
    assert_eq!((first, second), (2, 2), "the new fence was signalled");
    // SAFETY: our own handles.
    unsafe {
        CloseHandle(second_handle)?;
        CloseHandle(handle)?;
        for (_, spare) in spares {
            CloseHandle(spare)?;
        }
    }
    Ok(())
}

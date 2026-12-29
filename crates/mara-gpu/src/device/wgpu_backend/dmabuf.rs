//! Importing a decoder's dma-buf, each plane as a texture of its own, with no
//! copy through main memory.
//!
//! wgpu can do this much through its Vulkan HAL. It cannot import a
//! multi-planar image as one, wait on a producer's fence (sync_file
//! semaphores) or take ownership from a foreign queue family, so a producer
//! must have finished writing before it pushes the frame.

use std::io::{Seek, SeekFrom};
use std::os::fd::OwnedFd;

use mara_scene::{SharedFormat, SharedHandle, SharedSync, SharedTexture, chroma_size};

use super::WgpuDevice;
use crate::device::{Format, TexDesc, TexId};

impl WgpuDevice {
    pub(super) fn open_shared(
        &mut self,
        shared: &SharedTexture,
        (width, height): (u32, u32),
    ) -> Result<[Option<TexId>; 2], String> {
        let SharedHandle::DmaBuf { planes, modifier } = &shared.handle else {
            return Err("only dma-bufs can be opened on Linux".to_owned());
        };
        if shared.sync != SharedSync::None {
            return Err(
                "explicit synchronization of dma-bufs needs sync_file semaphores, which wgpu \
                 does not expose"
                    .to_owned(),
            );
        }
        let (cw, ch) = chroma_size(width, height);
        let layout: &[(u32, u32, Format)] = match shared.format {
            SharedFormat::Nv12 => &[(width, height, Format::R8), (cw, ch, Format::Rg8)],
            SharedFormat::Bgra8 => &[(width, height, Format::Bgra8)],
        };
        if planes.len() != layout.len() {
            return Err(format!(
                "{:?} needs {} dma-buf planes, got {}",
                shared.format,
                layout.len(),
                planes.len()
            ));
        }
        let mut ids = [None; 2];
        for ((slot, plane), &(width, height, format)) in ids.iter_mut().zip(planes).zip(layout) {
            let desc = TexDesc {
                width,
                height,
                format,
                target: false,
            };
            match self.import_plane(plane, *modifier, desc) {
                Ok(id) => *slot = Some(id),
                Err(error) => {
                    ids.iter().flatten().for_each(|&id| self.remove(id));
                    return Err(error);
                }
            }
        }
        Ok(ids)
    }

    fn import_plane(
        &mut self,
        plane: &mara_scene::DmaBufPlane,
        modifier: u64,
        desc: TexDesc,
    ) -> Result<TexId, String> {
        let size = wgpu::Extent3d {
            width: desc.width,
            height: desc.height,
            depth_or_array_layers: 1,
        };
        let format = super::texture_format(desc.format);
        let fd = plane
            .fd
            .try_clone()
            .map_err(|e| format!("could not duplicate the dma-buf: {e}"))?;
        check_extent(&fd, plane.offset, plane.stride, modifier, desc)?;
        let hal = {
            // SAFETY: the guard is only used to create a texture on this device.
            let device = unsafe { self.device.as_hal::<wgpu::hal::api::Vulkan>() }
                .ok_or_else(|| "the device is not Vulkan".to_owned())?;
            let extensions = device.enabled_device_extensions();
            for needed in [
                c"VK_EXT_external_memory_dma_buf",
                c"VK_EXT_image_drm_format_modifier",
            ] {
                if !extensions.contains(&needed) {
                    return Err(format!("the driver lacks {}", needed.to_string_lossy()));
                }
            }
            let descriptor = wgpu::hal::TextureDescriptor {
                label: Some("mara dma-buf"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::wgt::TextureUses::RESOURCE,
                memory_flags: wgpu::hal::MemoryFlags::empty(),
                texture_binding_view_dimension: None,
                view_formats: Vec::new(),
            };
            // SAFETY: the descriptor matches the plane; the driver rejects a
            // layout or modifier the buffer cannot hold.
            unsafe {
                device.texture_from_dmabuf_fd(fd, &descriptor, modifier, plane.stride, plane.offset)
            }
            .map_err(|e| format!("could not import the dma-buf: {e}"))?
        };
        // SAFETY: the texture was made from this device with this descriptor,
        // and its producer has finished writing it.
        let texture = unsafe {
            self.device
                .create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                    hal,
                    &wgpu::TextureDescriptor {
                        label: None,
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        texture_binding_view_dimension: None,
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    wgpu::wgt::TextureUses::RESOURCE,
                    true,
                )
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(self.insert(super::Texture {
            texture,
            view,
            desc,
        }))
    }
}

/// Drivers differ in what they check, so a plane that does not fit its buffer
/// is refused here, before the GPU is told to read it. `modifier` 0 is linear;
/// a tiled layout is the driver's to judge beyond the offset.
fn check_extent(
    fd: &OwnedFd,
    offset: u64,
    stride: u64,
    modifier: u64,
    desc: TexDesc,
) -> Result<(), String> {
    let row = u64::from(desc.width) * u64::from(desc.format.bytes_per_texel());
    let length = fd
        .try_clone()
        .and_then(|fd| std::fs::File::from(fd).seek(SeekFrom::End(0)))
        .map_err(|e| format!("could not measure the dma-buf: {e}"))?;
    let end = if modifier == 0 {
        if stride < row {
            return Err(format!(
                "dma-buf stride {stride} is below the row of {row} bytes"
            ));
        }
        stride
            .checked_mul(u64::from(desc.height.saturating_sub(1)))
            .and_then(|n| n.checked_add(row))
            .and_then(|n| n.checked_add(offset))
    } else {
        offset.checked_add(1)
    };
    match end {
        Some(end) if end <= length => Ok(()),
        _ => Err(format!(
            "a {}x{} plane at offset {offset} does not fit its dma-buf of {length} bytes",
            desc.width, desc.height
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plane_larger_than_its_buffer_is_refused() {
        let path = std::env::temp_dir().join(format!("mara-dmabuf-{}", std::process::id()));
        std::fs::write(&path, [0; 4096]).expect("write");
        let fd = OwnedFd::from(std::fs::File::open(&path).expect("open"));
        std::fs::remove_file(&path).expect("remove");
        let desc = TexDesc {
            width: 64,
            height: 64,
            format: Format::R8,
            target: false,
        };
        assert!(check_extent(&fd, 0, 64, 0, desc).is_ok());
        assert!(check_extent(&fd, 1, 64, 0, desc).is_err());
        assert!(check_extent(&fd, 0, 63, 0, desc).is_err());
        assert!(check_extent(&fd, 0, u64::MAX, 0, desc).is_err());
        assert!(check_extent(&fd, 4096, 64, 1, desc).is_err());
    }
}

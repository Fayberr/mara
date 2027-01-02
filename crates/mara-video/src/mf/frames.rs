//! Negotiated NV12 layout and read-only sample access.

use std::ptr;
use std::time::Duration;

use mara_scene::{ColorMatrix, ColorRange, VideoColor, VideoFrame, VideoPlane, VideoRotation};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::Interface;

use super::reader::decode_error;
use crate::PlaybackError;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub(super) size: (u32, u32),
    stride: usize,
    color: VideoColor,
    rotation: VideoRotation,
}

impl Layout {
    pub(super) fn from_type(ty: &IMFMediaType) -> windows::core::Result<Self> {
        // SAFETY: the live media type owns these scalar attributes.
        unsafe {
            let size = ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((size >> 32) as u32, size as u32);
            if width == 0 || height == 0 || width > 16384 || height > 16384 {
                return Err(E_INVALIDARG.into());
            }
            let stride = ty
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .unwrap_or(width.next_multiple_of(2));
            let matrix = match ty.GetUINT32(&MF_MT_YUV_MATRIX).ok().map(|n| n as i32) {
                Some(n) if n == MFVideoTransferMatrix_BT601.0 => ColorMatrix::Bt601,
                Some(n) if n == MFVideoTransferMatrix_BT709.0 => ColorMatrix::Bt709,
                _ if height <= 576 => ColorMatrix::Bt601,
                _ => ColorMatrix::Bt709,
            };
            let range = match ty
                .GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE)
                .ok()
                .map(|n| n as i32)
            {
                Some(n) if n == MFNominalRange_0_255.0 => ColorRange::Full,
                _ => ColorRange::Limited,
            };
            let rotation = match ty.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) {
                90 => VideoRotation::Cw90,
                180 => VideoRotation::Cw180,
                270 => VideoRotation::Cw270,
                _ => VideoRotation::None,
            };
            Ok(Self {
                size: (width, height),
                stride: stride as usize,
                color: VideoColor::new(matrix, range),
                rotation,
            })
        }
    }

    pub(super) fn display_size(&self) -> (u32, u32) {
        let (width, height) = self.size;
        match self.rotation {
            VideoRotation::Cw90 | VideoRotation::Cw270 => (height, width),
            _ => self.size,
        }
    }

    pub(super) fn picture(
        &self,
        sample: &IMFSample,
        pts: Duration,
    ) -> Result<VideoFrame, PlaybackError> {
        // SAFETY: the sample is live on the worker. A single-buffer sample
        // returns that buffer from ConvertToContiguousBuffer without a copy.
        let buffer = unsafe { sample.ConvertToContiguousBuffer() }.map_err(decode_error)?;
        let (width, height) = self.size;
        let (y, uv, stride) = if let Ok(two_d) = buffer.cast::<IMF2DBuffer2>() {
            let lock = Locked2d::read(two_d).map_err(decode_error)?;
            let stride = lock.stride;
            let (y, uv) = copy_planes(lock.bytes(), stride, width, height)?;
            (y, uv, stride)
        } else {
            let lock = LockedBuffer::read(buffer).map_err(decode_error)?;
            let (y, uv) = copy_planes(lock.bytes(), self.stride, width, height)?;
            (y, uv, self.stride)
        };
        self.from_planes(y, uv, stride, pts)
    }

    pub(super) fn from_planes(
        self,
        y: Vec<u8>,
        uv: Vec<u8>,
        stride: usize,
        pts: Duration,
    ) -> Result<VideoFrame, PlaybackError> {
        let (width, height) = self.size;
        VideoFrame::nv12(
            width,
            height,
            VideoPlane::new(y, stride),
            VideoPlane::new(uv, stride),
        )
        .map(|frame| {
            frame
                .with_color(self.color)
                .with_rotation(self.rotation)
                .with_timestamp(pts)
        })
        .map_err(decode_error)
    }

    pub(super) fn decorate(self, frame: VideoFrame, pts: Duration) -> VideoFrame {
        frame
            .with_color(self.color)
            .with_rotation(self.rotation)
            .with_timestamp(pts)
    }
}

pub(super) fn copy_planes(
    bytes: &[u8],
    stride: usize,
    width: u32,
    height: u32,
) -> Result<(Vec<u8>, Vec<u8>), PlaybackError> {
    let (width, height) = (width as usize, height as usize);
    let length = |rows: usize, row: usize| (rows - 1).checked_mul(stride)?.checked_add(row);
    let copy = || {
        let uv_row = width.next_multiple_of(2);
        if stride < uv_row {
            return None;
        }
        let y = bytes.get(..length(height, width)?)?;
        let uv_offset = height.checked_mul(stride)?;
        let uv =
            bytes.get(uv_offset..uv_offset.checked_add(length(height.div_ceil(2), uv_row)?)?)?;
        Some((y.to_vec(), uv.to_vec()))
    };
    copy().ok_or_else(|| decode_error("NV12 sample is smaller than its declared plane layout"))
}

struct Locked2d {
    buffer: IMF2DBuffer2,
    start: *const u8,
    len: usize,
    stride: usize,
}

impl Locked2d {
    fn read(buffer: IMF2DBuffer2) -> windows::core::Result<Self> {
        let (mut scan, mut base, mut length, mut pitch) = (ptr::null_mut(), ptr::null_mut(), 0, 0);
        // SAFETY: all four out pointers are live. Read-only permits a one-way GPU readback.
        unsafe {
            buffer.Lock2DSize(
                MF2DBuffer_LockFlags_Read,
                &mut scan,
                &mut pitch,
                &mut base,
                &mut length,
            )?
        };
        let mut locked = Self {
            buffer,
            start: scan,
            len: 0,
            stride: 0,
        };
        let offset = scan.addr().checked_sub(base.addr()).ok_or(E_INVALIDARG)?;
        if scan.is_null() || base.is_null() || pitch <= 0 {
            return Err(E_INVALIDARG.into());
        }
        locked.len = (length as usize).checked_sub(offset).ok_or(E_INVALIDARG)?;
        locked.stride = pitch as usize;
        Ok(locked)
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the lock bounds the memory, which remains readable until Drop.
        unsafe { std::slice::from_raw_parts(self.start, self.len) }
    }
}

impl Drop for Locked2d {
    fn drop(&mut self) {
        // SAFETY: balances Lock2DSize on this buffer in the worker's MTA.
        let _ = unsafe { self.buffer.Unlock2D() };
    }
}

pub(super) struct LockedBuffer {
    buffer: IMFMediaBuffer,
    bytes: *const u8,
    length: usize,
}

impl LockedBuffer {
    pub(super) fn read(buffer: IMFMediaBuffer) -> windows::core::Result<Self> {
        let mut bytes = ptr::null_mut();
        let mut length = 0;
        // SAFETY: the out pointers are live and this guard balances the lock.
        unsafe { buffer.Lock(&mut bytes, None, Some(&mut length))? };
        Ok(Self {
            buffer,
            bytes,
            length: length as usize,
        })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        if self.bytes.is_null() {
            return &[];
        }
        // SAFETY: length is the initialized data length and the lock is live.
        unsafe { std::slice::from_raw_parts(self.bytes, self.length) }
    }
}

impl Drop for LockedBuffer {
    fn drop(&mut self) {
        // SAFETY: balances Lock on this buffer in the worker's MTA.
        let _ = unsafe { self.buffer.Unlock() };
    }
}

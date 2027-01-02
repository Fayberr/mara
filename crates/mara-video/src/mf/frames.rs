//! Negotiated NV12 layout and read-only sample access.

use std::mem::size_of;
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
    pub(super) offset: (u32, u32),
    coded_height: u32,
    stride: usize,
    color: VideoColor,
    rotation: VideoRotation,
}

impl Layout {
    pub(super) fn from_type(ty: &IMFMediaType) -> windows::core::Result<Self> {
        // SAFETY: the live media type owns these scalar attributes.
        unsafe {
            if ty.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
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
            let (offset, size) = aperture(ty, (width, height)).unwrap_or(((0, 0), (width, height)));
            Ok(Self {
                size,
                offset,
                coded_height: height,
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
        let (y, uv, stride) = if let Ok(two_d) = buffer.cast::<IMF2DBuffer2>() {
            let lock = Locked2d::read(two_d).map_err(decode_error)?;
            copy_planes(
                lock.bytes(),
                lock.stride,
                self.coded_height,
                self.offset,
                self.size,
            )?
        } else {
            let lock = LockedBuffer::read(buffer).map_err(decode_error)?;
            copy_planes(
                lock.bytes(),
                self.stride,
                self.coded_height,
                self.offset,
                self.size,
            )?
        };
        self.memory_frame(y, uv, stride, pts)
    }

    pub(super) fn memory_frame(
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

fn aperture(ty: &IMFMediaType, coded: (u32, u32)) -> Option<((u32, u32), (u32, u32))> {
    // MFVideoArea contains only C integer fields. Read the attribute size and
    // bytes before interpreting them. Cropping uses whole luma pixels.
    let mut blob = [0; size_of::<MFVideoArea>()];
    let mut length = 0;
    for key in [MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_GEOMETRIC_APERTURE] {
        // SAFETY: the live media type writes at most the length of the live slice.
        if unsafe { ty.GetBlob(&key, &mut blob, Some(&mut length)) }.is_err()
            || length as usize != blob.len()
        {
            continue;
        }
        // SAFETY: the byte size matches MFVideoArea, which has no invalid bit patterns.
        let area = unsafe { blob.as_ptr().cast::<MFVideoArea>().read_unaligned() };
        let (x, y) = (
            u32::try_from(area.OffsetX.value).ok()?,
            u32::try_from(area.OffsetY.value).ok()?,
        );
        let (w, h) = (
            u32::try_from(area.Area.cx).ok()?,
            u32::try_from(area.Area.cy).ok()?,
        );
        if w != 0 && h != 0 && x.checked_add(w)? <= coded.0 && y.checked_add(h)? <= coded.1 {
            return Some(((x, y), (w, h)));
        }
    }
    None
}

pub(super) fn copy_planes(
    bytes: &[u8],
    source_stride: usize,
    coded_height: u32,
    offset: (u32, u32),
    size: (u32, u32),
) -> Result<(Vec<u8>, Vec<u8>, usize), PlaybackError> {
    let (left, top) = (offset.0 as usize, offset.1 as usize);
    let (width, height) = (size.0 as usize, size.1 as usize);
    let stride = width.next_multiple_of(2);
    let copy = |base: usize, left: usize, top: usize, rows: usize, row: usize| {
        if left.checked_add(row)? > source_stride {
            return None;
        }
        let start = base
            .checked_add(top.checked_mul(source_stride)?)?
            .checked_add(left)?;
        let end = start
            .checked_add((rows - 1).checked_mul(source_stride)?)?
            .checked_add(row)?;
        let source = bytes.get(start..end)?;
        if row == stride && stride == source_stride {
            return Some(source.to_vec());
        }
        let mut plane = vec![0; rows.checked_mul(stride)?];
        for (src, dst) in source
            .chunks(source_stride)
            .zip(plane.chunks_exact_mut(stride))
        {
            dst[..row].copy_from_slice(&src[..row]);
        }
        Some(plane)
    };
    let invalid = || decode_error("NV12 sample is smaller than the declared layout");
    let y = copy(0, left, top, height, width).ok_or_else(invalid)?;
    let uv = copy(
        (coded_height as usize)
            .checked_mul(source_stride)
            .ok_or_else(invalid)?,
        left / 2 * 2,
        top / 2,
        height.div_ceil(2),
        stride,
    )
    .ok_or_else(invalid)?;
    Ok((y, uv, stride))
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

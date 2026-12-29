//! What winit leaves out about a Windows contact: that it is a pen, and how
//! the pen leans. winit reports pens as touches and passes only the pressure.

use mara_types::{Point, PointerEvent, PointerType};
use windows::Win32::UI::Input::Pointer::{GetPointerPenInfo, GetPointerType, POINTER_PEN_INFO};
use windows::Win32::UI::WindowsAndMessaging::{
    PEN_MASK_PRESSURE, PEN_MASK_TILT_X, PEN_MASK_TILT_Y, POINTER_INPUT_TYPE, PT_PEN,
};

/// Marks `event` as a pen's if `pointer` (winit's touch id, which is the
/// Windows pointer id) belongs to one. A contact Windows no longer knows
/// stays a finger.
pub(crate) fn describe(event: &mut PointerEvent, pointer: u64) {
    let Ok(pointer) = u32::try_from(pointer) else {
        return;
    };
    let mut kind = POINTER_INPUT_TYPE::default();
    // SAFETY: the out pointer is valid for the call; an unknown id is an error.
    if unsafe { GetPointerType(pointer, &mut kind) }.is_err() || kind != PT_PEN {
        return;
    }
    event.pointer_type = PointerType::Pen;
    let mut info = POINTER_PEN_INFO::default();
    // SAFETY: as above, `info` is a properly sized and writable structure.
    if unsafe { GetPointerPenInfo(pointer, &mut info) }.is_err() {
        return;
    }
    // Pressure runs from 0 to 1024, tilt from -90 to 90 degrees.
    if info.penMask & PEN_MASK_PRESSURE != 0 {
        event.pressure = Some((info.pressure as f32 / 1024.0).clamp(0.0, 1.0));
    }
    let has = |bit| info.penMask & bit != 0;
    if has(PEN_MASK_TILT_X) || has(PEN_MASK_TILT_Y) {
        let axis = |bit, value: i32| if has(bit) { value as f32 } else { 0.0 };
        event.tilt = Some(Point::new(
            axis(PEN_MASK_TILT_X, info.tiltX),
            axis(PEN_MASK_TILT_Y, info.tiltY),
        ));
    }
}

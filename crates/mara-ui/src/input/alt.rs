//! Telling Alt on its own from Alt used for something else, which is how a
//! tap on it reaches a menu bar.

use mara_types::{Key, KeyEvent, KeyState, PointerEventKind};

#[derive(Default)]
pub(crate) struct AltTap {
    /// Alt is down and nothing else happened since.
    armed: bool,
    /// Mouse buttons that are down, one bit each.
    held: u8,
}

impl AltTap {
    /// Takes every key. True for the release that completes a tap.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let m = key.modifiers;
        // Windows reports AltGr, which types @ and more, as Control with Alt.
        let other = m.control || m.shift || m.super_key;
        if key.key != Key::Alt || other {
            self.armed = false;
            return false;
        }
        match key.state {
            KeyState::Pressed => {
                // A repeat keeps what the first press decided.
                if !key.repeat {
                    self.armed = self.held == 0;
                }
                false
            }
            KeyState::Released => std::mem::take(&mut self.armed),
        }
    }

    /// A press, release or turn of the wheel means Alt was not alone. Moving
    /// the pointer alone does not.
    pub fn pointer(&mut self, kind: PointerEventKind) {
        match kind {
            PointerEventKind::Down(button) => self.held |= bit(button),
            PointerEventKind::Up(button) => self.held &= !bit(button),
            PointerEventKind::Cancel => self.held = 0,
            PointerEventKind::Wheel(_) => {}
            PointerEventKind::Enter | PointerEventKind::Move | PointerEventKind::Leave => return,
        }
        self.armed = false;
    }

    /// Something else happened, such as a modifier or composed text.
    pub fn disarm(&mut self) {
        self.armed = false;
    }

    /// The window lost the keyboard: what was down is no longer known.
    pub fn reset(&mut self) {
        *self = AltTap::default();
    }
}

fn bit(button: mara_types::PointerButton) -> u8 {
    use mara_types::PointerButton as B;
    match button {
        B::Primary => 1,
        B::Secondary => 2,
        B::Middle => 4,
        _ => 8,
    }
}

//! Runtime window capture on the window's UI thread.

use super::{WindowHandle, WindowHost};
use mara_ui::{
    Image,
    export::{Error, Options},
};

pub(super) struct PictureRequest {
    options: Options,
    ready: Box<dyn FnOnce(Result<Image, Error>)>,
}

impl WindowHandle {
    /// Requests an image of the next painted content frame. The callback runs
    /// on the window's UI thread after CPU rendering. Returns false if the
    /// window has already closed. Closing the window cancels pending requests.
    pub fn export_picture(
        &self,
        options: Options,
        ready: impl FnOnce(Result<Image, Error>) + 'static,
    ) -> bool {
        {
            let mut queue = self.state.pictures.borrow_mut();
            let Some(queue) = queue.as_mut() else {
                return false;
            };
            queue.push(PictureRequest {
                options,
                ready: Box::new(ready),
            });
        }
        let wake = self.state.waker.borrow().clone();
        if let Some(wake) = wake {
            wake();
        }
        true
    }
}

impl WindowHost {
    pub(super) fn picture_requested(&self) -> bool {
        self.handle
            .state
            .pictures
            .borrow()
            .as_ref()
            .is_some_and(|queue| !queue.is_empty())
    }

    pub(super) fn export_pictures(&self) {
        let requests = self
            .handle
            .state
            .pictures
            .borrow_mut()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        for PictureRequest { options, ready } in requests {
            ready(self.ui.export_picture(options));
        }
    }
}

impl Drop for WindowHost {
    fn drop(&mut self) {
        let requests = self.handle.state.pictures.borrow_mut().take();
        drop(requests);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        WindowId,
        context::{Opening, use_window},
    };
    use mara_scene::host::{Wakeup, WindowContent};
    use mara_ui::prelude::*;
    use std::{cell::RefCell, rc::Rc, time::Instant};

    #[test]
    fn window_export_schedules_a_frame_and_preserves_window_state() {
        let handle = Rc::new(RefCell::new(None));
        let out = handle.clone();
        let mut host = WindowHost::new(
            WindowId(1),
            mara_ui::UiConfig {
                size: Size::new(64.0, 40.0),
                ..Default::default()
            },
            Opening::default(),
            move |_| {
                *out.borrow_mut() = Some(use_window());
                column().child(row().size(16.0).bg(Color::hex(0x235786)))
            },
        );
        let handle = handle.borrow_mut().take().expect("window handle");
        let now = Instant::now();
        host.frame(now);
        let before = host.ui.stats();
        let saved = Rc::new(RefCell::new(None));
        let out = saved.clone();
        assert!(handle.export_picture(
            Options {
                scale: 1.25,
                clear: Some(Color::TRANSPARENT)
            },
            move |image| *out.borrow_mut() = Some(image.expect("window image")),
        ));
        assert_eq!(host.next_wakeup(), Wakeup::NextFrame);
        let live = host.frame(now);
        assert_eq!(live.scene.size, (64, 40));
        assert_eq!(live.scene.clear, Color::WHITE);
        assert_eq!(host.ui.stats().layout_passes, before.layout_passes);
        assert_eq!(host.ui.stats().paint_passes, before.paint_passes);
        let image = saved.borrow_mut().take().expect("export delivered");
        assert_eq!(image.size, (80, 50));
        assert_eq!(image.pixels[10 * 80 + 10], 0xff235786);
        assert_eq!(image.pixels[10 * 80 + 22], 0);
        assert_eq!(host.next_wakeup(), Wakeup::Idle);
        drop(host);
        assert!(!handle.export_picture(Options::default(), |_| unreachable!()));
    }
}

use super::Sta;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use webview2_com::{BrowserProcessExitedEventHandler, Microsoft::Web::WebView2::Win32::*};
use windows::core::Interface;

pub(super) struct PrivateCleanup {
    environment: ICoreWebView2Environment5,
    token: Rc<Cell<i64>>,
    dir: Rc<RefCell<Option<tempfile::TempDir>>>,
}

impl PrivateCleanup {
    pub fn arm(
        environment: &ICoreWebView2Environment,
        dir: tempfile::TempDir,
        sta: Rc<Sta>,
    ) -> windows::core::Result<Self> {
        let environment = environment.cast::<ICoreWebView2Environment5>()?;
        let token = Rc::new(Cell::new(0));
        let dir = Rc::new(RefCell::new(Some(dir)));
        let handler_dir = dir.clone();
        let handler_token = token.clone();
        let source = environment.clone();
        let callback = BrowserProcessExitedEventHandler::create(Box::new(move |_, _| {
            let _apartment = &sta;
            // SAFETY: this event runs on the creating STA. Keep the environment
            // alive until the runtime has released the profile.
            unsafe {
                let _ = source.remove_BrowserProcessExited(handler_token.get());
            }
            handler_dir.borrow_mut().take();
            Ok(())
        }));
        let mut registered = 0;
        // SAFETY: registration is on the environment's STA and token storage is live.
        unsafe {
            environment.add_BrowserProcessExited(&callback, &mut registered)?;
        }
        token.set(registered);
        Ok(Self {
            environment,
            token,
            dir,
        })
    }

    pub fn start_failed(&self) {
        // SAFETY: only the synchronous start or its completion on this STA calls this.
        unsafe {
            let _ = self
                .environment
                .remove_BrowserProcessExited(self.token.get());
        }
        if let Some(dir) = self.dir.borrow_mut().take() {
            let path = dir.keep();
            if std::fs::remove_dir_all(&path).is_err() {
                // A failed controller can leave files locked briefly without
                // ever raising BrowserProcessExited for this environment.
                let _ = std::thread::Builder::new()
                    .name("mara-webview-cleanup".into())
                    .spawn(move || {
                        for _ in 0..25 {
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            match std::fs::remove_dir_all(&path) {
                                Ok(()) => break,
                                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                                Err(_) => {}
                            }
                        }
                    });
            }
        }
    }
}

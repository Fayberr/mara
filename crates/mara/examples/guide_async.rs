//! Background threads with `Signal::sender()` and UI-thread futures with `cx.spawn`.

use mara::prelude::*;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;

type Slot<T> = Arc<Mutex<(Option<T>, Option<Waker>)>>;

struct OnceChannel<T> {
    state: Slot<T>,
}

impl<T> OnceChannel<T> {
    fn new() -> (Self, Slot<T>) {
        let state = Arc::new(Mutex::new((None, None)));
        (
            Self {
                state: state.clone(),
            },
            state,
        )
    }
}

impl<T> Future for OnceChannel<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let Ok(mut guard) = self.state.lock() else {
            return Poll::Pending;
        };
        if let Some(value) = guard.0.take() {
            Poll::Ready(value)
        } else {
            guard.1 = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

pub fn view(cx: Scope) -> Element {
    let status = cx.signal(String::from("Idle"));
    let async_status = cx.signal(String::from("No task yet"));

    column()
        .padding(24.0)
        .gap(12.0)
        .child(text_rx(status))
        .child(button("Run worker thread").primary().on_click(move || {
            status.set("Working...".into());
            let sender = status.sender();
            thread::spawn(move || {
                let sum: u64 = (1..=100).sum();
                sender.set(format!("Thread result: {sum}"));
            });
        }))
        .child(text_rx(async_status))
        .child(button("Run UI task").on_click(move || {
            async_status.set("Waiting...".into());
            let (rx, slot) = OnceChannel::new();
            thread::spawn(move || {
                let value = 42u32;
                if let Ok(mut guard) = slot.lock() {
                    guard.0 = Some(value);
                    if let Some(waker) = guard.1.take() {
                        waker.wake();
                    }
                }
            });
            cx.spawn(async move {
                let value = rx.await;
                async_status.set(format!("Async result: {value}"));
            });
        }))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Async").size(420.0, 240.0), view)
        .run()
}

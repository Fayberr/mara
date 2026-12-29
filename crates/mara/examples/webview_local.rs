//! Local HTML demonstration. MARA_WEBVIEW_SMOKE writes lifecycle markers in
//! the supplied directory, unmounts the view, and closes the window.

use mara::prelude::*;
use std::path::PathBuf;
use std::time::Duration;

fn page(cx: Scope) -> Element {
    let mounted = cx.signal(true);
    let status = cx.signal(String::from("Starting"));
    let smoke = std::env::var_os("MARA_WEBVIEW_SMOKE").map(PathBuf::from);
    if let Some(dir) = smoke {
        let window = use_window();
        cx.spawn(async move {
            for _ in 0..100 {
                if status.get_untracked() == "Loaded" {
                    break;
                }
                mara::reactive::sleep(Duration::from_millis(100)).await;
            }
            let _ = std::fs::write(dir.join("stage.txt"), status.get_untracked());
            mara::reactive::sleep(Duration::from_secs(4)).await;
            mounted.set(false);
            mara::reactive::sleep(Duration::from_secs(4)).await;
            let _ = std::fs::write(dir.join("stage.txt"), "Unmounted");
            mara::reactive::sleep(Duration::from_secs(4)).await;
            window.close();
        });
    }
    column()
        .padding(18.0)
        .gap(10.0)
        .child(row().gap(8.0)
            .child(button("Before page"))
            .child(text_rx(move || status.get())))
        .child(show(mounted, move |_| {
            webview(Source::html(
                "<!doctype html><meta charset=utf-8><title>Local page</title>\
                 <style>body{background:#e8f4fa;color:#17233c;font:16px sans-serif;padding:18px}</style>\
                 <h1>Local page</h1><label>Focus check <input></label> <button>Continue</button>",
            ))
            .muted(true)
            .height(230.0)
            .radius(14.0)
            .overflow(Overflow::Hidden)
            .on_event(move |event| match event {
                WebViewEvent::NavigationFinished { success: true, .. } => { status.set("Loaded".into()); }
                WebViewEvent::Failed(error) => { status.set(error.to_string()); }
                _ => {}
            })
        }))
        .child(button("After page"))
}

fn main() -> mara::Result<()> {
    App::new()
        .window(Window::new("Mara local web view").size(520.0, 360.0), page)
        .run()
}

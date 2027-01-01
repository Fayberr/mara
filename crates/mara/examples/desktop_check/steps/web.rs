//! A page in the window that the program itself serves: on this computer only, for the time of the
//! step. Messages need an address, which a page given as a string does not have.

use crate::session::*;
use crate::win;
use mara::prelude::*;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const PAGE: &str = r##"<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Small page</title>
<style>
:root{color-scheme:light dark;--line:#8a8f99}
body{font:15px/1.5 "Segoe UI",system-ui,sans-serif;margin:0;padding:20px;
background:light-dark(#fff,#1e1f22);color:light-dark(#1b1c20,#ececee)}
h1{font-size:20px;margin:0 0 8px}
button,input{font:inherit;padding:6px 12px;border:1px solid var(--line);border-radius:6px;
background:light-dark(#f5f5f6,#2a2b30);color:inherit}
p{max-width:60ch}.tall{height:420px;border-left:3px solid var(--line);margin:16px 0;padding-left:12px}
</style>
<h1>A small web page</h1>
<p><button id="hello">Send a greeting to the program</button>
<input id="field" placeholder="Type something" aria-label="Type something"></p>
<p id="answer">The answer of the program appears here.</p>
<div class="tall">Scroll down to the end.</div>
<p>This is the end of the page.</p>
<script>
const host=window.chrome&&window.chrome.webview,send=t=>host&&host.postMessage(t);
hello.onclick=()=>send("hello");
field.oninput=()=>send("typed "+field.value.length);
host&&host.addEventListener("message",e=>{answer.textContent=e.data;send("got it")});
let end=false;
addEventListener("scroll",()=>{const now=innerHeight+scrollY>=document.documentElement.scrollHeight-4;
if(now&&!end){end=true;send("end")}});
const size=()=>send("size "+innerWidth+" "+innerHeight+" "+devicePixelRatio);
let wait;addEventListener("resize",()=>{clearTimeout(wait);wait=setTimeout(size,300)});size();
</script></html>"##;

/// Hands out the page until it is dropped.
struct Server {
    at: SocketAddr,
    over: Arc<AtomicBool>,
}

impl Server {
    fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let at = listener.local_addr()?;
        let over = Arc::new(AtomicBool::new(false));
        let stop = over.clone();
        std::thread::Builder::new()
            .name("small page".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    // A browser that hangs up early is no fault.
                    let _ = stream.and_then(serve);
                }
            })?;
        Ok(Self { at, over })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        // Wakes the thread, which waits for the next visitor.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
    }
}

fn serve(mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut request = [0; 2048];
    let size = stream.read(&mut request)?;
    let (status, body) = match request[..size].starts_with(b"GET / ") {
        true => ("200 OK", PAGE),
        false => ("404 Not Found", ""),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub fn page(cx: Scope, probe: Probe) -> Element {
    if !cfg!(windows) {
        probe.info("web page", "skipped, it exists on Windows only");
        return panel().child(words(
            "Skipped here: web pages in the window exist on Windows only.",
        ));
    }
    for (key, label) in [
        ("load", "The page is there"),
        ("above", "Nothing of this window lies over the page"),
        ("hello", "The page's button reaches the program"),
        ("answer", "The answer of the program reaches the page"),
        ("typed", "Typing in the page works"),
        ("end", "The page scrolls to its end"),
        ("size", "The page follows the size of the window"),
    ] {
        probe.expect(key, label);
    }
    let server = match Server::start() {
        Ok(server) => server,
        Err(error) => {
            let error = format!("The page could not be served: {error}");
            probe.differs("load", error.clone());
            return panel().child(words(error));
        }
    };
    let url = format!("http://{}/", server.at);
    cx.on_cleanup(move || drop(server));
    let problem = cx.signal(None::<String>);
    let place = cx.signal(Size::default());
    let view = webview(url.clone()).muted(true);
    let view = match Origin::parse(&url) {
        Ok(origin) => view.allow_messages_from(origin),
        Err(_) => view,
    };
    let handle = view.handle();
    let window = try_use_window();
    let mut first = None::<(i32, i32)>;
    let hear = move |text: &str| {
        let mut words = text.split(' ');
        let kind = words.next().unwrap_or_default();
        let mut number = || {
            words
                .next()
                .and_then(|w| w.parse::<f32>().ok())
                .unwrap_or(0.0)
        };
        match kind {
            "hello" => {
                probe.ok("hello", "");
                if let Err(error) = handle.post_message("Hello page, this is the program.") {
                    probe.differs("answer", error.to_string());
                }
            }
            "got" => probe.ok("answer", ""),
            "typed" => probe.ok("typed", format!("{} letters", number())),
            "end" => probe.ok("end", ""),
            "size" => {
                let (w, h, scale) = (number(), number(), number());
                let now = place.get_untracked();
                let text = format!(
                    "the page has {w} x {h} at {:.0} %, its place {:.0} x {:.0}",
                    scale * 100.0,
                    now.width,
                    now.height
                );
                // In real pixels: a larger text size of Windows gives the page fewer, larger ones.
                let real = window
                    .as_ref()
                    .map_or(1.0, |w| w.scale_factor().get_untracked());
                let good = (w * scale - now.width * real).abs() <= 2.0 * real
                    && (h * scale - now.height * real).abs() <= 2.0 * real;
                let size = (w as i32, h as i32);
                if !good {
                    probe.differs("size", text);
                } else if *first.get_or_insert(size) != size {
                    probe.ok("size", text);
                }
            }
            _ => {}
        }
    };
    let hear = std::cell::RefCell::new(hear);
    let view = view.on_event(move |event| match event {
        WebViewEvent::NavigationFinished { success, .. } => {
            probe.judge("load", success, "");
            let Some(window) = win::window(TITLE) else {
                return;
            };
            let children = win::children(window);
            // The whole window is drawn into that one, so what is below it cannot be seen.
            let surface = children.iter().position(|c| c == win::SURFACE);
            let good = children.len() > 1 && surface.is_none_or(|at| at + 1 == children.len());
            let order = format!("from the top: {}", children.join(", "));
            probe.judge("above", good || surface.is_none(), order);
        }
        WebViewEvent::Message { text, .. } => hear.borrow_mut()(&text),
        WebViewEvent::Failed(error) => {
            probe.differs("load", error.to_string());
            problem.set(Some(error.to_string()));
        }
        _ => {}
    });
    let edge = tone(|p| p.border_control);
    // Built once, by the first look at the size.
    let view = std::cell::RefCell::new(Some(view));
    column()
        .gap(12.0)
        .child(show(
            move || problem.with(Option::is_some),
            move |_| {
                hint_rx(move || {
                    let error = problem.get().unwrap_or_default();
                    format!("The web page could not start: {error}")
                })
                .color_rx(tone(|p| p.danger_text))
            },
        ))
        .child(
            row()
                .height(300.0)
                .padding(1.0)
                .border_rx(move || (1.0, edge()))
                .child(
                    by_size(move |size| {
                        effect(move || {
                            place.set(size.get());
                        });
                        match view.take() {
                            Some(view) => view.into_element(),
                            None => column(),
                        }
                    })
                    .grow(1.0)
                    .min_width(0.0),
                ),
        )
}

//! A loopback server that stalls, trickles or stops, and playback from it.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mara_video::{MediaInput, PlaybackState};

use crate::support::{Screen, WAIT, color};

const CLIP: &str = "h264_aac.mp4";

pub fn cancel_network_open(dir: &Path, _scratch: &Path) -> String {
    let stalled = Server::new(None, None);
    let screen = Screen::new();
    screen.open(MediaInput::url(stalled.url()));
    let end = Instant::now() + WAIT;
    while !stalled.accepted.load(Ordering::Acquire) && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        stalled.accepted.load(Ordering::Acquire),
        "no HTTP request reached the local server"
    );
    let start = Instant::now();
    screen.clip(dir, CLIP);
    assert_eq!(color(&screen.picture()), "red");
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "replacement waited for the network"
    );
    format!(
        "replaced stalled HTTP open in {:?} without a server response",
        start.elapsed()
    )
}

pub fn slow_network(dir: &Path, _scratch: &Path) -> String {
    let data: Arc<[u8]> = fs::read(dir.join("network.mp4"))
        .expect("progressive MP4 fixture")
        .into();
    let limit = data.len() * 2 / 5;
    let server = Server::new(Some(data), Some(limit));
    let screen = Screen::new();
    screen.open(MediaInput::url(server.url()));
    screen.player.play();
    let deadline = Instant::now() + WAIT;
    let mut held = None;
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if !screen.until(remaining, || {
            matches!(
                screen.state(),
                PlaybackState::Buffering | PlaybackState::Error
            )
        }) {
            break;
        }
        assert_ne!(
            screen.state(),
            PlaybackState::Error,
            "{}",
            screen.describe()
        );
        // A scheme handler can briefly buffer while it fills the first cache.
        // Keep waiting until the cut-off response starves that cache.
        let at = screen.position();
        screen.run_for(Duration::from_millis(250));
        if screen.state() == PlaybackState::Buffering {
            assert_eq!(screen.position(), at);
            held = Some(at);
            break;
        }
    }
    let stalled = held.unwrap_or_else(|| {
        assert_eq!(
            screen.state(),
            PlaybackState::Loading,
            "the incomplete response should leave playback waiting: {}",
            screen.describe()
        );
        screen.position()
    });
    let waiting = screen.state();
    server.release.store(true, Ordering::Release);
    screen.require(
        || {
            screen.state() == PlaybackState::Playing
                && screen.position() > stalled + Duration::from_millis(200)
        },
        "slow HTTP playback did not resume",
    );
    let frame = screen.picture();
    assert!(
        frame.timestamp().expect("PTS").abs_diff(screen.position()) < Duration::from_millis(160)
    );
    format!("waited in {waiting:?} at {stalled:?}, resumed with the correct picture")
}

/// A server that only sends whole files. Seeking and looping work or say why
/// they do not.
pub fn network_without_ranges(dir: &Path, _scratch: &Path) -> String {
    let data: Arc<[u8]> = fs::read(dir.join("h264_aac.mp4")).expect("fixture").into();
    let server = Server::new(Some(data), None);
    server.ranges.store(false, Ordering::Relaxed);
    let screen = Screen::new();
    screen.open(MediaInput::url(server.url()));
    screen.player.play();
    screen.assert_state(PlaybackState::Playing);
    screen.run_for(Duration::from_millis(300));
    screen.player.seek(Duration::from_millis(2500));
    screen.run_for(Duration::from_millis(500));
    let seek = (screen.position(), screen.player.error().get_untracked());
    screen.player.set_looping(true);
    screen.require(
        || {
            let latest = screen.source.latest();
            let pts = latest.and_then(|(_, frame)| frame.timestamp());
            pts.is_some_and(|pts| pts > Duration::from_millis(3800))
                || screen.state() == PlaybackState::Error
        },
        "no end",
    );
    screen.run_for(Duration::from_secs(1));
    let looped = screen.position() < Duration::from_secs(2);
    assert!(
        looped || screen.state() == PlaybackState::Error,
        "{}",
        screen.describe()
    );
    format!("after a seek to 2.5 s: {seek:?}, looped: {looped}")
}

/// A network at about two thirds of the speed the clip needs, with sound on
/// the device. Playback has to stop and go on without losing its place, in
/// pauses a viewer can bear. Closing in such a pause does not wait.
pub fn trickling_network(dir: &Path, _scratch: &Path) -> String {
    let data: Arc<[u8]> = fs::read(dir.join("network.mp4")).expect("fixture").into();
    let needed = data.len() / 1000;
    let server = Server::new(Some(data), None);
    server.pace.store(needed * 2 / 3, Ordering::Relaxed);
    let screen = Screen::new();
    screen.open(MediaInput::url(server.url()));
    screen.player.play();
    let (mut pauses, mut state, mut last) = (0, screen.state(), Duration::ZERO);
    let start = Instant::now();
    screen.until(Duration::from_secs(9), || {
        let (now, position) = (screen.state(), screen.position());
        assert_ne!(now, PlaybackState::Error, "{}", screen.describe());
        assert!(
            last.saturating_sub(position) < Duration::from_millis(400),
            "jumped back from {last:?} to {position:?}"
        );
        assert!(position < start.elapsed() + Duration::from_millis(300));
        last = position;
        pauses += usize::from(now == PlaybackState::Buffering && state != now);
        state = now;
        false
    });
    assert!(last > Duration::from_secs(2), "{}", screen.describe());
    assert!(pauses <= 9, "{pauses} pauses in 9 s");
    let _ = screen.until(Duration::from_secs(3), || {
        screen.state() == PlaybackState::Buffering
    });
    let close = Instant::now();
    screen.clip(dir, CLIP);
    assert_eq!(color(&screen.picture()), "red");
    let replaced = close.elapsed();
    assert!(replaced < Duration::from_secs(3), "{replaced:?}");
    format!("reached {last:?} in 9 s with {pauses} pauses, replaced in {replaced:?}")
}

pub struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    accepted: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    /// Bytes each connection may send in 10 ms. 0 means all.
    pace: Arc<AtomicUsize>,
    /// Whether the server answers requests for a part of the file.
    ranges: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Server {
    /// Serves `data`, and only `through` bytes of it before its release.
    pub fn new(data: Option<Arc<[u8]>>, through: Option<usize>) -> Self {
        let listener =
            TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).expect("loopback server");
        listener.set_nonblocking(true).expect("nonblocking accept");
        let port = listener.local_addr().expect("loopback address").port();
        let stop = Arc::new(AtomicBool::new(false));
        let accepted = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(through.is_none()));
        let release_worker = release.clone();
        let pace = Arc::new(AtomicUsize::new(0));
        let pace_worker = pace.clone();
        let ranges = Arc::new(AtomicBool::new(true));
        let ranges_worker = ranges.clone();
        let stop_worker = stop.clone();
        let accept_worker = accepted.clone();
        let thread = thread::spawn(move || {
            thread::scope(|clients| {
                while !stop_worker.load(Ordering::Acquire) {
                    if let Ok((mut stream, _)) = listener.accept() {
                        accept_worker.store(true, Ordering::Release);
                        let (stop, release, data) = (&stop_worker, &release_worker, &data);
                        let pace = pace_worker.load(Ordering::Relaxed);
                        let ranges = ranges_worker.load(Ordering::Relaxed);
                        clients.spawn(move || {
                            if let Some(data) = data {
                                let _ = respond(
                                    &mut stream,
                                    data,
                                    through,
                                    pace,
                                    ranges,
                                    stop,
                                    release,
                                );
                            } else {
                                while !stop.load(Ordering::Acquire) {
                                    thread::sleep(Duration::from_millis(5));
                                }
                            }
                        });
                    } else {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            });
        });
        Self {
            port,
            stop,
            accepted,
            release,
            pace,
            ranges,
            thread: Some(thread),
        }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/clip.mp4", self.port)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().expect("HTTP server");
        }
    }
}

fn respond(
    stream: &mut TcpStream,
    data: &[u8],
    through: Option<usize>,
    pace: usize,
    ranges: bool,
    stop: &AtomicBool,
    release: &AtomicBool,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(&mut *stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let head = line.starts_with("HEAD ");
    let mut range = None;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        if ranges
            && let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=")
            && let Some((first, last)) = value.trim().split_once('-')
            && let Ok(first) = first.parse::<usize>()
        {
            range = Some((
                first,
                last.parse::<usize>()
                    .unwrap_or(data.len() - 1)
                    .min(data.len() - 1),
            ));
        }
    }
    let (start, end) = range.unwrap_or((0, data.len() - 1));
    if start > end {
        return write!(
            stream,
            "HTTP/1.1 416 Range Not Satisfiable\r\nConnection: close\r\n\r\n"
        );
    }
    if range.is_some() {
        write!(
            stream,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\n",
            data.len()
        )?;
    } else {
        write!(stream, "HTTP/1.1 200 OK\r\n")?;
    }
    write!(
        stream,
        "Content-Type: video/mp4\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n",
        end - start + 1,
        if ranges {
            "Accept-Ranges: bytes\r\n"
        } else {
            ""
        }
    )?;
    if !head && pace > 0 {
        for part in data[start..=end].chunks(pace) {
            if stop.load(Ordering::Acquire) {
                break;
            }
            stream.write_all(part)?;
            thread::sleep(Duration::from_millis(10));
        }
    } else if !head {
        let boundary = through.unwrap_or(end + 1).clamp(start, end + 1);
        stream.write_all(&data[start..boundary])?;
        if boundary <= end {
            while !release.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
            if !stop.load(Ordering::Acquire) {
                stream.write_all(&data[boundary..=end])?;
            }
        }
    }
    Ok(())
}

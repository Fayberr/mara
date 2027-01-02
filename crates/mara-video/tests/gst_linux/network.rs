//! A server slower than the clip, and a live source.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mara_video::{MediaInput, PlaybackState};

use crate::support::{Screen, WAIT, gst_test, pump_for, pump_until};

/// Sends the first part of the file at once, holds the rest back until
/// `go_on`, and then sends it all.
fn answer(mut stream: TcpStream, file: &[u8], first: usize, go_on: &AtomicBool) {
    let mut from = 0;
    let mut lines = BufReader::new(stream.try_clone().expect("stream")).lines();
    while let Some(Ok(line)) = lines.next() {
        if line.is_empty() {
            break;
        }
        let line = line.to_ascii_lowercase();
        if let Some(range) = line.strip_prefix("range: bytes=") {
            from = range
                .split('-')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
        }
    }
    let size = file.len();
    let head = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n\
         Content-Range: bytes {from}-{}/{size}\r\nAccept-Ranges: bytes\r\n\
         Content-Type: video/x-matroska\r\nConnection: close\r\n\r\n",
        size - from,
        size - 1,
    );
    let _ = stream.write_all(head.as_bytes());
    let pause = first.clamp(from, size);
    let _ = stream.write_all(&file[from..pause]);
    while !go_on.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(5));
    }
    let _ = stream.write_all(&file[pause..]);
}

gst_test!(a_slow_server_pauses_playback_until_data_arrives, |dir| {
    let file: Arc<[u8]> = fs::read(dir.join("network.mkv")).expect("clip").into();
    let listener = TcpListener::bind("127.0.0.1:0").expect("server");
    let url = format!(
        "http://{}/clip.mkv",
        listener.local_addr().expect("address")
    );
    let go_on = Arc::new(AtomicBool::new(false));
    let first = file.len() * 2 / 5;
    let (served, open_gate) = (file.clone(), go_on.clone());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (file, go_on) = (served.clone(), open_gate.clone());
            thread::spawn(move || answer(stream, &file, first, &go_on));
        }
    });

    let screen = Screen::new();
    screen.player.open(MediaInput::url(url)).expect("open");
    screen.player.play();
    screen.expect_state(PlaybackState::Playing);
    screen.expect_state(PlaybackState::Buffering);
    assert!(screen.player.buffering().get_untracked());
    let stalled = screen.position();
    pump_for(Duration::from_millis(1500));
    // Nothing moves while the player waits, or the picture would be wrong afterwards.
    assert_eq!(screen.state(), PlaybackState::Buffering);
    assert_eq!(screen.position(), stalled);
    eprintln!("waited at {stalled:?}");

    go_on.store(true, Ordering::SeqCst);
    screen.expect_state(PlaybackState::Playing);
    pump_for(Duration::from_millis(500));
    let shown = screen
        .picture()
        .and_then(|f| f.timestamp())
        .expect("picture");
    let position = screen.position();
    assert!(position > stalled, "{position:?}");
    assert!(
        shown.abs_diff(position) < Duration::from_millis(150),
        "{shown:?} {position:?}"
    );
    assert_eq!(screen.player.error().get_untracked(), None);
});

gst_test!(a_live_source_plays, |dir| {
    let file = fs::read(dir.join("live.ts")).expect("clip");
    let port = UdpSocket::bind("127.0.0.1:0").expect("port");
    let address = port.local_addr().expect("address");
    drop(port);
    let screen = Screen::new();
    let url = MediaInput::url(format!("udp://{address}"));
    screen.player.open(url).expect("open");
    screen.player.play();
    let stop = Arc::new(AtomicBool::new(false));
    let sender = thread::spawn({
        let stop = stop.clone();
        move || {
            let socket = UdpSocket::bind("127.0.0.1:0").expect("sender");
            let start = Instant::now();
            let packets = file.len() / 1316;
            for (i, packet) in file.chunks(1316).enumerate() {
                let due = Duration::from_secs(10).mul_f64(i as f64 / packets as f64);
                thread::sleep(due.saturating_sub(start.elapsed()));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let _ = socket.send_to(packet, address);
            }
        }
    });
    screen.expect_state(PlaybackState::Playing);
    let source = screen.player.source();
    let plays = pump_until(WAIT, || source.stats().pushed >= 25);
    pump_for(Duration::from_millis(300));
    stop.store(true, Ordering::SeqCst);
    sender.join().expect("sender");
    assert!(plays, "{}", screen.describe());
    assert_eq!(screen.player.video_size().get_untracked(), Some((640, 360)));
    assert!(screen.player.has_audio().get_untracked());
    assert_eq!(screen.player.error().get_untracked(), None);
});

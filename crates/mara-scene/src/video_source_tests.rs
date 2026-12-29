use super::*;
use crate::VideoPlane;
use std::sync::atomic::AtomicUsize;

fn frame(ms: Option<u64>) -> VideoFrame {
    let frame = VideoFrame::bgra(1, 1, VideoPlane::new(vec![0; 4], 4)).unwrap();
    match ms {
        Some(ms) => frame.with_timestamp(Duration::from_millis(ms)),
        None => frame,
    }
}

fn counting(source: &VideoSource) -> (Arc<VideoWatch>, Arc<AtomicUsize>) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&wakes);
    let watch = source.watch(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    (watch, wakes)
}

#[test]
fn an_unseen_watcher_is_never_woken_and_nothing_counts_as_dropped() {
    let source = VideoSource::new();
    let (watch, wakes) = counting(&source);
    for _ in 0..10 {
        source.push(frame(None));
    }
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert_eq!(source.stats().dropped, 0);
    assert!(!source.is_visible());
    watch.set_visible(true);
    assert!(source.is_visible());
    source.push(frame(None));
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    watch.set_visible(false);
    watch.rearm();
    source.push(frame(None));
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
}

#[test]
fn a_watcher_is_woken_once_until_it_has_looked() {
    let source = VideoSource::new();
    let (watch, wakes) = counting(&source);
    watch.set_visible(true);
    for _ in 0..5 {
        source.push(frame(None));
    }
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    // Four of the five were replaced before anything painted them.
    assert_eq!(source.stats().dropped, 4);
    watch.rearm();
    source.push(frame(None));
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
}

#[test]
fn painted_frames_are_not_counted_as_dropped() {
    let source = VideoSource::new();
    let (watch, _) = counting(&source);
    watch.set_visible(true);
    for _ in 0..3 {
        source.push(frame(None));
        source.show_latest().unwrap();
        // Painting the same picture again is not another frame.
        source.show_latest().unwrap();
    }
    let stats = source.stats();
    assert_eq!((stats.pushed, stats.shown, stats.dropped), (3, 3, 0));
}

#[test]
fn late_frames_are_refused_but_a_big_step_back_restarts_the_stream() {
    let source = VideoSource::new();
    assert!(source.push(frame(Some(5000))));
    let newest = source.latest().unwrap().0;
    assert!(!source.push(frame(Some(4990))));
    assert!(!source.push(frame(Some(4000))));
    assert_eq!(source.latest().unwrap().0, newest);
    assert_eq!(source.stats().late, 2);
    // More than a second back: a clip that looped.
    assert!(source.push(frame(Some(0))));
    assert!(source.push(frame(Some(33))));
    // Short clips restart explicitly.
    source.rewind();
    assert!(source.push(frame(Some(0))));
}

#[test]
fn clear_removes_the_picture_and_wakes() {
    let source = VideoSource::new();
    let (watch, wakes) = counting(&source);
    source.push(frame(Some(10)));
    watch.set_visible(true);
    let before = source.revision();
    source.clear();
    assert!(source.latest().is_none());
    assert_ne!(source.revision(), before);
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    // The timeline starts over.
    assert!(source.push(frame(Some(0))));
}

#[test]
fn a_dropped_watcher_is_forgotten() {
    let source = VideoSource::new();
    let (watch, wakes) = counting(&source);
    watch.set_visible(true);
    drop(watch);
    source.push(frame(None));
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert!(!source.is_visible());
}

#[test]
fn the_replaced_frame_is_released() {
    let source = VideoSource::new();
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(vec![0_u8; 4]);
    let first = VideoFrame::bgra(1, 1, VideoPlane::shared(Arc::clone(&data), 4)).unwrap();
    source.push(first);
    assert_eq!(Arc::strong_count(&data), 2);
    source.push(frame(None));
    assert_eq!(Arc::strong_count(&data), 1);
}

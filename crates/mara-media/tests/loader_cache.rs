mod common;

use common::encode_png;
use mara_media::{
    DEFAULT_CACHE_BYTES, DecodeLimits, DecodeOptions, ImageCache, ImageFormat, ImageKey,
    ImageLoader, decode_bytes,
};
use mara_scene::{Damage, DamageTracker, Image, ImageId, ImageOp, Op, Scene};
use mara_types::{Color, Rect};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

fn tiny_png(r: u8, g: u8, b: u8) -> Vec<u8> {
    encode_png(
        2,
        2,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[r, g, b].repeat(4),
        None,
    )
}

#[test]
fn cache_defaults_to_32mb_and_evicts_lru() {
    assert_eq!(ImageCache::default().capacity_bytes(), DEFAULT_CACHE_BYTES);
    assert_eq!(DEFAULT_CACHE_BYTES, 32 * 1024 * 1024);

    // Each 2x2 image is 16 bytes. Limit 32 bytes -> fits 2 images.
    let mut cache = ImageCache::new(32);
    let k1 = ImageKey::named("one", None);
    let k2 = ImageKey::named("two", None);
    let k3 = ImageKey::named("three", None);

    let img1 = decode_bytes(&tiny_png(1, 0, 0), &DecodeOptions::default()).unwrap();
    let img2 = decode_bytes(&tiny_png(2, 0, 0), &DecodeOptions::default()).unwrap();
    let img3 = decode_bytes(&tiny_png(3, 0, 0), &DecodeOptions::default()).unwrap();

    cache.insert(k1.clone(), img1);
    cache.insert(k2.clone(), img2);
    assert_eq!(cache.bytes_used(), 32);

    // Touch k1 so k2 becomes least recently used.
    assert!(cache.get(&k1).is_some());
    cache.insert(k3.clone(), img3);

    assert_eq!(cache.len(), 2);
    assert!(cache.get(&k1).is_some());
    assert!(cache.get(&k2).is_none());
    assert!(cache.get(&k3).is_some());

    // Oversized entry is ignored without evicting existing items.
    let big_png = encode_png(
        4,
        4,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[0; 48],
        None,
    );
    let big = decode_bytes(&big_png, &DecodeOptions::default()).unwrap();
    cache.insert(ImageKey::named("big", None), big);
    assert_eq!(cache.len(), 2);
    assert!(cache.get(&k1).is_some());
    assert!(cache.get(&k3).is_some());
}

#[test]
fn loader_lazy_starts_caps_threads_and_shuts_down_when_idle() {
    let loader = ImageLoader::with_config(8, Duration::from_millis(120));
    assert_eq!(loader.active_threads(), 0);

    let (tx, rx) = mpsc::channel();
    for i in 0..8u8 {
        let tx = tx.clone();
        let data = tiny_png(i * 20, 10, 20);
        loader.load_bytes(data, None, DecodeLimits::default(), move |res| {
            tx.send(res.map(|img| img.image.pixels[0])).unwrap();
        });
        assert!(loader.active_threads() <= 2);
    }
    drop(tx);

    let mut received = 0usize;
    while rx.recv_timeout(Duration::from_secs(5)).is_ok() {
        received += 1;
    }
    assert_eq!(received, 8);

    // Wait past idle timeout and confirm threads exited.
    std::thread::sleep(Duration::from_millis(260));
    assert_eq!(loader.active_threads(), 0);
}

#[test]
fn loader_deduplicates_and_supports_cancellation() {
    let loader = ImageLoader::with_config(1, Duration::from_millis(200));
    let blocker = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let blocker_worker = Arc::clone(&blocker);

    // Hold the single worker busy with job 0 so subsequent jobs stay queued.
    let (done0_tx, done0_rx) = mpsc::channel();
    loader.load_bytes(
        tiny_png(1, 2, 3),
        None,
        DecodeLimits::default(),
        move |_| {
            let (lock, cvar) = &*blocker_worker;
            let mut ready = lock.lock().unwrap();
            while !*ready {
                ready = cvar.wait(ready).unwrap();
            }
            let _ = done0_tx.send(());
        },
    );

    // Job 1: cancelled before worker reaches it.
    let cancelled_called = Arc::new(AtomicUsize::new(0));
    let cc = Arc::clone(&cancelled_called);
    let h1 = loader.load_bytes(
        tiny_png(9, 9, 9),
        None,
        DecodeLimits::default(),
        move |_| {
            cc.fetch_add(1, Ordering::Relaxed);
        },
    );
    h1.cancel();

    // Job 2: two identical requests; cancel first subscriber, second still succeeds.
    let dup = Arc::<[u8]>::from(tiny_png(40, 50, 60));
    let sub1_called = Arc::new(AtomicUsize::new(0));
    let sc1 = Arc::clone(&sub1_called);
    let h2a = loader.load_bytes(Arc::clone(&dup), None, DecodeLimits::default(), move |_| {
        sc1.fetch_add(1, Ordering::Relaxed);
    });
    h2a.cancel();

    let (tx, rx) = mpsc::channel();
    loader.load_bytes(dup, None, DecodeLimits::default(), move |res| {
        tx.send(res).unwrap();
    });

    // Release blocker.
    {
        let (lock, cvar) = &*blocker;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
    done0_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let res = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(res.format, ImageFormat::Png);

    // Ensure worker drains cleanly.
    std::thread::sleep(Duration::from_millis(260));
    assert_eq!(cancelled_called.load(Ordering::Relaxed), 0);
    assert_eq!(sub1_called.load(Ordering::Relaxed), 0);
    assert_eq!(loader.active_threads(), 0);
}

#[test]
fn two_loaders_and_app_images_do_not_collide_and_cache_keeps_id() {
    let loader1 = ImageLoader::new();
    let loader2 = ImageLoader::new();
    let (tx1, rx1) = mpsc::channel();
    let (tx2, rx2) = mpsc::channel();

    loader1.load_bytes(
        tiny_png(255, 0, 0),
        None,
        DecodeLimits::default(),
        move |res| tx1.send(res.unwrap()).unwrap(),
    );
    loader2.load_bytes(
        tiny_png(0, 255, 0),
        None,
        DecodeLimits::default(),
        move |res| tx2.send(res.unwrap()).unwrap(),
    );

    let img1 = rx1.recv_timeout(Duration::from_secs(5)).unwrap();
    let img2 = rx2.recv_timeout(Duration::from_secs(5)).unwrap();
    let app = Image::new(ImageId(1), (2, 2), 1, [0xff00_00ff; 4]).with_opaque(true);

    // Distinct images must not share (id, revision, size), otherwise caches and
    // DamageTracker treat them as identical and show stale pixels.
    assert_ne!(img1.image.id, img2.image.id);
    assert_ne!(img1.image.id, app.id);
    assert_ne!(img2.image.id, app.id);

    let scene_with = |img: Image| {
        let mut scene = Scene::new((16, 16), Color::WHITE);
        scene.push(Op::Image(ImageOp::new(img, Rect::new(0.0, 0.0, 8.0, 8.0))));
        scene
    };
    let mut tracker = DamageTracker::new();
    assert!(matches!(tracker.update(&scene_with(app)), Damage::Full));
    assert!(
        !matches!(
            tracker.update(&scene_with(img1.image.clone())),
            Damage::None
        ),
        "replacing app ImageId(1) with loader1 image must repaint"
    );
    assert!(
        !matches!(
            tracker.update(&scene_with(img2.image.clone())),
            Damage::None
        ),
        "replacing loader1 image with loader2 image must repaint"
    );

    let mut cache = ImageCache::default();
    let key = ImageKey::named("loaded", None);
    let expected_id = img1.image.id;
    cache.insert(key.clone(), img1);
    assert_eq!(cache.get(&key).unwrap().image.id, expected_id);
}

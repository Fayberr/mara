//! Losing the sound device or the graphics device, which no test can cause from outside.

use std::path::PathBuf;

use mara_reactive::{Receiver, channel};
use mara_scene::VideoSource;
use windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED;

use super::*;
use crate::backend::{FrameSlot, UiMsg};

struct Bench {
    session: Session,
    api: Api,
    _apartment: Apartment,
    work: Work,
    slot: Arc<FrameSlot>,
    messages: Receiver<UiMsg>,
}

impl Bench {
    /// Plays a clip on this thread. Nothing when the machine has no clips.
    fn new(clip: &str) -> Option<Self> {
        let Some(media) = std::env::var_os("MARA_VIDEO_TEST_MEDIA").map(PathBuf::from) else {
            eprintln!("skipped: set MARA_VIDEO_TEST_MEDIA to the generated clips");
            return None;
        };
        let (sender, messages) = channel();
        let slot = Arc::new(FrameSlot::default());
        let opening = Opening {
            input: MediaInput::path(media.join(clip)),
            generation: 1,
            source: VideoSource::new(),
            events: EventSender::new(sender, slot.clone()),
            speed: 1.0,
            volume: 0.0,
            muted: true,
        };
        let _apartment = Apartment::enter().expect("COM");
        let api = Api::load().expect("Media Foundation");
        let work = Work::new().expect("event");
        let mut session = Session::open(&api, opening, &work, true).expect("open");
        session.command(Command::Play).expect("play");
        Some(Self {
            session,
            api,
            _apartment,
            work,
            slot,
            messages,
        })
    }

    /// Runs until `done`, and returns the last picture of that time.
    fn run(&mut self, mut done: impl FnMut(&mut Session) -> bool) -> Option<VideoPixels> {
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut shown = None;
        while !done(&mut self.session) {
            assert!(Instant::now() < deadline, "the session hangs");
            let delay = self.session.run().expect("session");
            let delay = delay.unwrap_or(STALL).min(STALL);
            self.work.wake.wait(Some(delay), None);
            if let Some((_, _, frame)) = self.slot.take() {
                shown = Some(frame.pixels().clone());
            }
            self.work.retire.reclaim();
        }
        shown
    }

    fn sound_warnings(&mut self) -> usize {
        let mut count = 0;
        while let Some(message) = self.messages.try_recv() {
            count += usize::from(matches!(
                message,
                UiMsg::Event(BackendEvent::AudioUnavailable { .. })
            ));
        }
        count
    }
}

#[test]
fn a_lost_sound_device_is_replaced_once_and_then_silent() {
    let Some(mut bench) = Bench::new("h264_aac.mp4") else {
        return;
    };
    if !bench
        .session
        .audio
        .as_ref()
        .is_some_and(Audio::output_clock)
    {
        eprintln!("skipped: no sound device");
        return;
    }
    let at = Duration::from_millis(1100);
    bench.run(|session| session.position() > at);
    let before = bench.session.position();
    bench
        .session
        .audio_failure(AUDCLNT_E_DEVICE_INVALIDATED.into());
    assert!(
        bench
            .session
            .audio
            .as_ref()
            .is_some_and(Audio::output_clock)
    );
    assert_eq!(bench.sound_warnings(), 0);
    assert!(bench.session.position() >= before);
    bench.run(|session| session.position() > before + Duration::from_millis(500));
    // The second loss follows at once: no loop of new devices.
    bench
        .session
        .audio_failure(AUDCLNT_E_DEVICE_INVALIDATED.into());
    assert!(
        !bench
            .session
            .audio
            .as_ref()
            .is_some_and(Audio::output_clock)
    );
    assert_eq!(bench.sound_warnings(), 1);
    bench.run(|session| session.ended);
}

#[test]
fn a_lost_graphics_device_goes_on_in_memory() {
    let Some(mut bench) = Bench::new("h264_aac.mp4") else {
        return;
    };
    bench.run(|session| session.position() > Duration::from_millis(600));
    let before = bench.session.position();
    let resume = bench.session.resume();
    bench.session = Session::recover(&bench.api, &bench.work, resume).expect("recover");
    let after = bench.run(|session| session.position() > before + Duration::from_millis(400));
    assert!(matches!(after, Some(VideoPixels::Nv12 { .. })), "{after:?}");
    bench.run(|session| session.ended);
}

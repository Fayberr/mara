//! A messenger in a test: the app, its client and a service stepped by hand.

use crate::server::{Config, LocalLink};
use crate::store::Client;
use crate::{fonts, ui};
use mara_testing::TestApp;
use std::cell::RefCell;
use std::rc::Rc;

pub struct Alder {
    pub app: TestApp,
    pub client: Client,
    pub link: Rc<LocalLink>,
}

pub fn quiet() -> Config {
    Config {
        traffic: false,
        drops: false,
        latency: (10, 40),
        fail: 0,
        ..Config::default()
    }
}

impl Alder {
    pub fn start(width: f32, height: f32, scale: f32, dark: bool, config: Config) -> Alder {
        let mut alder = Alder::mount(width, height, scale, dark, config);
        alder.pass(200);
        alder.pass(200);
        alder
    }

    /// The first frame, before the service has answered.
    pub fn mount(width: f32, height: f32, scale: f32, dark: bool, config: Config) -> Alder {
        let link = Rc::new(LocalLink::new(config));
        let state = RefCell::new(None);
        // Pictures look better with a full emoji font, where there is one.
        let extra = std::env::var_os("MARA_SHOTS")
            .and_then(|_| std::fs::read("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf").ok());
        let builder = extra.into_iter().chain(fonts()).fold(
            TestApp::builder()
                .size(width, height)
                .scale(scale)
                .verify_damage(false),
            |b, f| b.font(f),
        );
        let service = link.clone();
        let app = builder.build(|cx| {
            let client = Client::new(cx.child_scope(), service, dark);
            state.replace(Some(client));
            ui::root(cx, client, width)
        });
        let client = state.into_inner().expect("the app was mounted");
        Alder { app, client, link }
    }

    /// Lets time pass for the service and the app.
    pub fn pass(&mut self, ms: u64) {
        let mut left = ms;
        loop {
            let step = left.min(50);
            let events = self.link.pass(step);
            self.client.apply(events);
            self.app.advance(step);
            left -= step;
            if left == 0 {
                break;
            }
        }
        // Requests made while applying need one more round.
        let events = self.link.pass(100);
        self.client.apply(events);
        self.app.advance(100);
    }

    /// No complaints from the framework.
    pub fn healthy(&mut self) {
        assert!(
            self.app.diagnostics().is_empty(),
            "{:?}",
            self.app.diagnostics()
        );
    }
}

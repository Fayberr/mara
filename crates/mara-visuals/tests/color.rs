//! Color behavior that follows the system.

use mara_testing::TestApp;
use mara_types::WindowEvent;
use mara_visuals::cases;

#[test]
fn a_view_follows_the_high_contrast_setting_both_ways() {
    let case = cases::all()
        .expect("valid cases")
        .into_iter()
        .find(|case| case.id == "color-high-contrast")
        .expect("case exists");
    let mut app: TestApp = case.mount();
    assert!(app.find("High contrast").is_some());
    app.window_event(WindowEvent::HighContrastChanged(false));
    app.settle();
    assert!(app.find("Usual contrast").is_some());
}

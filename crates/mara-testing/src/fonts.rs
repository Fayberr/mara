//! Embedded OFL test fonts so headless tests never depend on system fonts.

/// Inter variable font (Latin subset, sans-serif default).
pub const INTER_VARIABLE: &[u8] = include_bytes!("../../../assets/test-fonts/InterVariable.ttf");

/// JetBrains Mono regular font (Latin subset).
pub const JETBRAINS_MONO: &[u8] =
    include_bytes!("../../../assets/test-fonts/JetBrainsMono-Regular.ttf");

/// Noto Sans Arabic regular font (basic Arabic subset).
pub const NOTO_SANS_ARABIC: &[u8] =
    include_bytes!("../../../assets/test-fonts/NotoSansArabic-Regular.ttf");

/// Noto Sans Hebrew regular font (Hebrew subset).
pub const NOTO_SANS_HEBREW: &[u8] =
    include_bytes!("../../../assets/test-fonts/NotoSansHebrew-Regular.ttf");

/// Noto Color Emoji COLRv1 subset.
pub const NOTO_COLOR_EMOJI: &[u8] =
    include_bytes!("../../../assets/test-fonts/NotoColorEmoji-COLRv1.ttf");

/// Default test font bundle. Inter is first so it serves as `sans-serif` and `system-ui`.
pub fn default_fonts() -> Vec<Vec<u8>> {
    vec![
        INTER_VARIABLE.to_vec(),
        JETBRAINS_MONO.to_vec(),
        NOTO_SANS_ARABIC.to_vec(),
        NOTO_SANS_HEBREW.to_vec(),
        NOTO_COLOR_EMOJI.to_vec(),
    ]
}

//! Cheap OS preference queries (no DBus/portal connections). The runner also
//! follows changes while the app runs.

#[cfg(any(windows, test))]
use mara_types::Color;
use mara_types::ColorScheme;

/// Returns `true` if the user asked the OS for reduced motion / fewer animations.
///
/// - Windows: queries `SPI_GETCLIENTAREAANIMATION`.
/// - Linux: checks `gtk-enable-animations` in GTK 3/4 `settings.ini` (skips the XDG portal).
/// - Other platforms: returns `false`.
pub fn prefers_reduced_motion() -> bool {
    platform_prefers_reduced_motion()
}

#[cfg(windows)]
fn platform_prefers_reduced_motion() -> bool {
    use std::ffi::c_void;
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    use windows::core::BOOL;

    let mut animations_enabled = BOOL::from(true);
    // SAFETY: `animations_enabled` is a live stack `BOOL` matching `SPI_GETCLIENTAREAANIMATION`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animations_enabled as *mut BOOL).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && !animations_enabled.as_bool()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_prefers_reduced_motion() -> bool {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    let Some(base) = config_dir else {
        return false;
    };
    for rel in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        if let Ok(content) = std::fs::read_to_string(base.join(rel))
            && let Some(val) = parse_gtk_enable_animations(&content)
        {
            return !val;
        }
    }
    false
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn parse_gtk_enable_animations(ini: &str) -> Option<bool> {
    for line in ini.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        if k.trim() == "gtk-enable-animations" {
            return match v.trim().to_ascii_lowercase().as_str() {
                "0" | "false" | "no" => Some(false),
                "1" | "true" | "yes" => Some(true),
                _ => None,
            };
        }
    }
    None
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_prefers_reduced_motion() -> bool {
    false
}

/// Returns `true` if the system's high contrast mode is on.
///
/// - Windows: queries `SPI_GETHIGHCONTRAST`.
/// - Linux: a `HighContrast` GTK theme name in GTK 3/4 `settings.ini`. The
///   desktop portal's contrast setting arrives as a change once an app runs.
/// - Other platforms: returns `false`.
pub fn prefers_high_contrast() -> bool {
    platform_prefers_high_contrast()
}

#[cfg(windows)]
fn platform_prefers_high_contrast() -> bool {
    use std::ffi::c_void;
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let size = std::mem::size_of::<HIGHCONTRASTW>() as u32;
    let mut contrast = HIGHCONTRASTW {
        cbSize: size,
        ..Default::default()
    };
    // SAFETY: `contrast` is a live `HIGHCONTRASTW` with its size set.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&mut contrast as *mut HIGHCONTRASTW).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_prefers_high_contrast() -> bool {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    let Some(base) = config_dir else {
        return false;
    };
    ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"]
        .iter()
        .filter_map(|rel| std::fs::read_to_string(base.join(rel)).ok())
        .any(|content| gtk_theme_is_high_contrast(&content))
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn gtk_theme_is_high_contrast(ini: &str) -> bool {
    ini.lines().any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            key.trim() == "gtk-theme-name"
                && value
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("highcontrast")
        })
    })
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_prefers_high_contrast() -> bool {
    false
}

/// Returns the OS color scheme preference when cheaply readable without blocking IPC.
///
/// - Windows: reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`.
/// - Linux: checks GTK 4/3 `settings.ini` (`gtk-application-prefer-dark-theme` or dark `gtk-theme-name`).
/// - Other platforms: returns `None`.
pub fn system_color_scheme() -> Option<ColorScheme> {
    platform_system_color_scheme()
}

#[cfg(windows)]
fn platform_system_color_scheme() -> Option<ColorScheme> {
    use windows::core::w;
    let light = registry_number(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
    )?;
    Some(if light == 0 {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_system_color_scheme() -> Option<ColorScheme> {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    for rel in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        if let Ok(content) = std::fs::read_to_string(config_dir.join(rel))
            && let Some(scheme) = parse_gtk_color_scheme(&content)
        {
            return Some(scheme);
        }
    }
    None
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn parse_gtk_color_scheme(ini: &str) -> Option<ColorScheme> {
    let mut theme_name: Option<String> = None;
    for line in ini.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key == "gtk-application-prefer-dark-theme" {
            match val.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" => return Some(ColorScheme::Dark),
                "0" | "false" | "no" => return Some(ColorScheme::Light),
                _ => {}
            }
        } else if key == "gtk-theme-name" {
            theme_name = Some(val.to_ascii_lowercase());
        }
    }
    theme_name.map(|name| {
        if name.ends_with("-dark") || name.ends_with(":dark") || name == "dark" {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        }
    })
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn platform_system_color_scheme() -> Option<ColorScheme> {
    None
}

/// What [`HostRequest::FollowSystemLook`](mara_scene::host::HostRequest) asks for, where it
/// can be read at once.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub accent: Option<Color>,
    pub text_scale: f32,
    pub less_transparency: bool,
}

/// Three values of the registry. They are what the settings app writes, and reading them needs
/// neither COM nor another process.
#[cfg(windows)]
pub(crate) fn look() -> Look {
    use windows::core::w;
    Look {
        accent: registry_number(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"))
            .map(accent_from_registry)
            .or_else(frame_color),
        text_scale: registry_number(
            w!("Software\\Microsoft\\Accessibility"),
            w!("TextScaleFactor"),
        )
        .map_or(1.0, text_scale_from_percent),
        less_transparency: registry_number(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
        ) == Some(0),
    }
}

/// The color of window frames, which is the accent color unless the user separated them.
#[cfg(windows)]
fn frame_color() -> Option<Color> {
    use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
    let mut argb = 0;
    let mut opaque = windows::core::BOOL::default();
    // SAFETY: both point to live stack storage of the right type.
    unsafe { DwmGetColorizationColor(&mut argb, &mut opaque) }.ok()?;
    Some(Color::hex(argb & 0x00ff_ffff))
}

/// A number of the current user's registry, if it is there.
#[cfg(windows)]
fn registry_number(key: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let mut value = 0_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` and `size` are live stack storage matching `RRF_RT_REG_DWORD`, and both
    // strings are literals that end in zero.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

/// The registry keeps the color as `0xAABBGGRR`.
#[cfg(any(windows, test))]
fn accent_from_registry(abgr: u32) -> Color {
    let [r, g, b, _] = abgr.to_le_bytes();
    Color::rgb8(r, g, b)
}

/// The slider of the settings goes from 100 to 225.
#[cfg(any(windows, test))]
fn text_scale_from_percent(percent: u32) -> f32 {
    percent.clamp(100, 225) as f32 / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gtk_animation_preference() {
        assert_eq!(
            parse_gtk_enable_animations("[Settings]\ngtk-enable-animations = false\n"),
            Some(false)
        );
        assert_eq!(
            parse_gtk_enable_animations("[Settings]\ngtk-enable-animations=0\n"),
            Some(false)
        );
        assert_eq!(
            parse_gtk_enable_animations("[Settings]\ngtk-enable-animations = 1\n"),
            Some(true)
        );
        assert_eq!(
            parse_gtk_enable_animations("# gtk-enable-animations=0\n[Settings]\n"),
            None
        );
    }

    #[test]
    fn parses_gtk_high_contrast_theme() {
        assert!(gtk_theme_is_high_contrast(
            "[Settings]\ngtk-theme-name = HighContrastInverse\n"
        ));
        assert!(!gtk_theme_is_high_contrast(
            "[Settings]\ngtk-theme-name=Adwaita\n# gtk-theme-name=HighContrast\n"
        ));
    }

    #[test]
    fn parses_gtk_color_scheme() {
        assert_eq!(
            parse_gtk_color_scheme("[Settings]\ngtk-application-prefer-dark-theme = true\n"),
            Some(ColorScheme::Dark)
        );
        assert_eq!(
            parse_gtk_color_scheme("[Settings]\ngtk-application-prefer-dark-theme=0\n"),
            Some(ColorScheme::Light)
        );
        assert_eq!(
            parse_gtk_color_scheme("[Settings]\ngtk-theme-name=Adwaita-dark\n"),
            Some(ColorScheme::Dark)
        );
        assert_eq!(
            parse_gtk_color_scheme("[Settings]\ngtk-theme-name=Adwaita\n"),
            Some(ColorScheme::Light)
        );
        assert_eq!(parse_gtk_color_scheme("[Settings]\n"), None);
    }

    #[test]
    fn the_registry_values_are_understood() {
        // Windows' standard blue, 0078d4, as the registry has it.
        assert_eq!(accent_from_registry(0xffd4_7800), Color::hex(0x0078d4));
        assert_eq!(text_scale_from_percent(100), 1.0);
        assert_eq!(text_scale_from_percent(150), 1.5);
        assert_eq!(text_scale_from_percent(0), 1.0);
        assert_eq!(text_scale_from_percent(9000), 2.25);
    }
}

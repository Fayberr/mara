//! Cheap OS preference queries (no DBus/portal connections). The runner also
//! follows changes while the app runs.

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
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;

    let mut value: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` and `size` are live stack storage matching `RRF_RT_REG_DWORD`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(if value == 0 {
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
}

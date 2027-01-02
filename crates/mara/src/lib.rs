//! Mara facade: `App`, `Window`, `prelude`, and re-exports of the sub-crates.

// Naming the library makes rustc take Mara's crates from it instead of linking them again.
#[cfg(feature = "dynamic")]
#[allow(unused_imports)]
use mara_dylib as _;

// The shared library and the shared standard library it brings are not something to ship.
#[cfg(all(feature = "dynamic", not(debug_assertions)))]
compile_error!(
    "the `dynamic` feature of `mara` is for debug builds, leave it out of release builds"
);

mod app;
mod context;
#[cfg(feature = "dev")]
#[doc(hidden)]
pub mod dev;
#[cfg(feature = "headless")]
mod headless_bridge;
pub mod keep;
mod live;
mod window;

pub use keep::{Keep, KeepExt};
pub use live::live;

pub use app::{App, Result, close_window, open_window};
pub use context::{
    CloseDecision, WindowHandle, click_region, titlebar_drag, titlebar_interactive,
    titlebar_maximize, try_use_window, use_window,
};
pub use window::Window;

pub use mara_platform::{
    Decorations, FileDialog, FileFilter, FramePresented, PlatformError, PresentBackend, RenderMode,
    WindowIcon, WindowId, WindowOptions, pick_screen_color,
};
pub use mara_types::{
    Anchor, Attention, ClickThrough, ClipboardImage, DataDropEvent, DragData, DragRequest,
    DragResult, EdgeReserve, FileDropEvent, FocusPolicy, MonitorId, MonitorInfo, MonitorPlacement,
    ScreenEdge, Support, WindowBounds, WindowCapabilities, WindowLayer, WindowSetting,
};

#[cfg(feature = "3d")]
pub use mara_3d as space;
#[cfg(feature = "desktop")]
pub use mara_desktop as desktop;
#[cfg(feature = "headless")]
pub use mara_headless as headless;
#[cfg(feature = "lottie")]
pub use mara_lottie as lottie;
#[cfg(feature = "media")]
pub use mara_picture as picture;
pub use mara_platform as platform;
pub use mara_reactive as reactive;
pub use mara_scene as scene;
pub use mara_types as types;
pub use mara_ui as ui;
#[cfg(feature = "export")]
pub use mara_ui::export;
#[cfg(feature = "pdf")]
pub use mara_ui::pdf;
#[cfg(feature = "video")]
pub use mara_video as video;
#[cfg(feature = "webview")]
pub use mara_webview as webview;
pub use mara_widgets as widgets;

/// Everything an application author typically imports.
pub mod prelude {
    pub use crate::{
        Anchor, App, Attention, ClickThrough, ClipboardImage, CloseDecision, DataDropEvent,
        Decorations, DragData, DragRequest, DragResult, EdgeReserve, FileDialog, FileDropEvent,
        FileFilter, FocusPolicy, FramePresented, KeepExt, MonitorId, MonitorInfo, MonitorPlacement,
        PresentBackend, RenderMode, ScreenEdge, Support, Window, WindowBounds, WindowCapabilities,
        WindowHandle, WindowLayer, WindowSetting, click_region, open_window, titlebar_drag,
        titlebar_interactive, titlebar_maximize, try_use_window, use_window,
    };
    #[cfg(feature = "media")]
    pub use mara_picture::prelude::*;
    pub use mara_ui::prelude::*;
    #[cfg(feature = "webview")]
    pub use mara_webview::prelude::*;
    // Named one by one so that the themed `divider` takes the place of the
    // plain one.
    pub use mara_widgets::{
        ButtonVariant, Caret, CaretShape, Combobox, Confirm, ContextMenu, ControlSize, Dialog,
        Document, EmptyState, ListItem, Menu, MenuItem, MenuItems, Move, Popover, Reorder, Select,
        SpellCheck, Suggestion, Suggestions, TextHandle, TextHandleExt, TextObject, Theme, Toast,
        ToastId, Toasts, Tone, avatar, badge, button, card, checkbox, combobox, confirm,
        context_menu, dialog, divider, empty_state, icon_button, icons, kbd, label, link,
        list_item, menu, menu_item, menu_items, popover, progress, provide_theme, radio_group,
        rich_text_area, segmented, select, sidebar_item, slider, spinner, switch, tabs, text_area,
        text_input, themed, toast, toaster, tooltip, tooltip_with_keys, use_theme,
    };
}

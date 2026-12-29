//! Headless app driver, element queries, readable tree dumps, damage checks,
//! and PNG snapshot assertions for Mara.

mod app;
mod builder;
pub mod fonts;
pub mod keys;
pub mod lint;
pub mod popups;
pub mod query;
mod snapshot;
mod touch;
pub mod tree;

pub use app::TestApp;
pub use builder::TestAppBuilder;
pub use lint::{
    AllowedFinding, LintBuilder, LintConfig, LintElement, LintFinding, LintReport, LintRule,
};
pub use mara_cpu::MemoryStats;
pub use mara_scene::{
    Damage,
    host::{HostRequest, Popup, PopupKind, Wakeup},
};
pub use mara_types::{Color, Point, Rect, Size};
pub use mara_ui::{NodeId, Role};
pub use query::{Query, ScrollDelta, Target, role, role_name, test_id, text_contains};
pub use snapshot::{PixelDiff, Pixels};

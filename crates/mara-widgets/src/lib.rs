//! Mara's themed widgets.
//!
//! Every widget is a builder that takes [`Styled`](mara_ui::Styled) calls, works
//! by keyboard and reads its colors from the [`Theme`] in context, so switching
//! the theme restyles it in place.

mod accent;
mod button;
mod color;
mod cursor;
mod date;
mod dialog;
mod display;
mod field;
pub mod icons;
mod items;
mod menu;
mod number;
mod part;
mod popover;
mod reorder;
mod section;
mod select;
mod slider;
mod split;
mod style;
mod surface;
mod table;
mod tabs;
mod theme;
mod time;
mod toast;
mod toggle;
mod tooltip;
mod tree;
mod watch;

pub use button::{
    Button, ButtonState, ButtonVariant, ControlSize, button, custom_button, icon_button,
};
pub use color::{
    ColorFieldState, ColorNames, ColorPicker, PickerPart, SwatchState, ThumbState, TrackState,
    color_picker,
};
pub use date::{
    Calendar, CalendarNames, CalendarTitle, Date, DateField, DateFieldState, DateOrder, DateRange,
    DayState, NavState, Weekday, calendar, calendar_range, date_field, date_range,
};
pub use dialog::{Confirm, Dialog, confirm, dialog};
pub use display::{
    Avatar, Badge, Card, Link, Spinner, Tone, avatar, badge, card, divider, label, link, progress,
    spinner,
};
pub use field::{
    AreaResize, Caret, CaretShape, Insertion, SpellCheck, Suggestion, SuggestionReply, Suggestions,
    TextArea, TextHandle, TextHandleExt, TextInput, rich_text_area, text_area, text_input,
};
pub use items::{EmptyState, ListItem, empty_state, kbd, list_item, sidebar_item};
/// The content of a [`rich_text_area`].
pub use mara_text::{Document, OBJECT, Piece, TextObject};
/// What [`TextArea::highlight`] returns.
pub use mara_text::{Span, SpanStyle};
pub use menu::{
    ContextMenu, Menu, MenuBar, MenuItem, MenuItems, MenuRow, MenuTitle, context_menu, menu,
    menu_bar, menu_item, menu_items,
};
pub use number::{NumberField, NumberState, StepButton, Steppers, number_field};
pub use popover::{Popover, popover};
pub use reorder::{Move, Reorder};
pub use section::{Section, SectionHeader, section};
pub use select::{Combobox, ComboboxState, Select, SelectButton, SelectOption, combobox, select};
pub use slider::{RangeSlider, Slider, SliderMark, SliderState, range_slider, slider};
pub use split::{Pane, PaneSize, Split, SplitAxis, SplitDivider, pane, split_column, split_row};
pub use table::{
    Column, ColumnWidth, SelectMode, SortDirection, Table, TableGrip, TableHeader, TableRow, table,
    table_column,
};
pub use tabs::{IndicatorState, PanelState, Segmented, TabState, Tabs, segmented, tabs};
pub use theme::{
    ControlHeights, Motion, Palette, Radii, Spacing, Theme, TypeScale, provide_theme, themed,
    use_theme,
};
pub use time::{Time, TimeField, TimeFieldState, TimeFormat, TimeOption, time_field};
pub use toast::{Toast, ToastId, ToastState, Toaster, Toasts, toast, toast_layer, toaster};
pub use toggle::{Checkbox, RadioGroup, Switch, ToggleState, checkbox, radio_group, switch};
pub use tooltip::{TooltipState, tooltip, tooltip_view, tooltip_view_with_keys, tooltip_with_keys};
pub use tree::{DropPlace, Tree, TreeData, TreeRow, tree, tree_data};

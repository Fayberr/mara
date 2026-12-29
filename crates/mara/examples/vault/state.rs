//! Reactive application state for Keywell.

use crate::model::{
    Category, Filter, GeneratorOptions, SidebarCounts, VaultItem, generate_entries,
    generate_password,
};
use crate::theme;
use mara::prelude::*;
use std::time::Duration;

/// What the right-hand pane displays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailMode {
    View,
    Edit(u64),
    Create,
    Generator,
}

/// Which field most recently copied to clipboard (for brief inline confirmation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopiedField {
    Username,
    Password,
    Website,
    Totp,
    Generated,
    History(usize),
}

/// Preset auto-lock durations in seconds (0 disables auto-lock).
pub const AUTO_LOCK_PRESETS: [(u64, &str); 4] =
    [(60, "1 min"), (300, "5 min"), (900, "15 min"), (0, "Never")];

/// All reactive signals and memos shared by Keywell views.
#[derive(Clone, Copy)]
pub struct VaultState {
    pub theme: Signal<Theme>,
    pub unlocked: Signal<bool>,
    pub master_input: Signal<String>,
    pub unlock_error: Signal<Option<&'static str>>,

    pub items: Signal<Vec<VaultItem>>,
    pub next_id: Signal<u64>,
    pub filter: Signal<Filter>,
    pub search: Signal<String>,
    pub selected_id: Signal<Option<u64>>,
    pub reveal_password: Signal<bool>,
    pub reveal_history: Signal<Option<usize>>,
    pub confirm_delete: Signal<bool>,
    pub mode: Signal<DetailMode>,

    pub copied: Signal<Option<(CopiedField, u64)>>,
    pub copied_rev: Signal<u64>,
    pub auto_lock_secs: Signal<u64>,
    pub activity_rev: Signal<u64>,

    pub gen_length: Signal<f32>,
    pub gen_upper: Signal<bool>,
    pub gen_lower: Signal<bool>,
    pub gen_digits: Signal<bool>,
    pub gen_symbols: Signal<bool>,
    pub gen_avoid_ambiguous: Signal<bool>,
    pub gen_seed: Signal<u64>,

    pub search_focus: FocusHandle,
    pub master_focus: FocusHandle,
    pub list_scroll: ScrollHandle,

    pub counts: Memo<SidebarCounts>,
    pub filtered: Memo<Vec<VaultItem>>,
    pub selected_item: Memo<Option<VaultItem>>,
    pub generated_password: Memo<String>,
}

impl VaultState {
    pub fn new(cx: Scope, start_dark: bool, start_unlocked: bool) -> Self {
        let initial_items = generate_entries();
        let next_id = initial_items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let first_id = initial_items.first().map(|i| i.id);
        let initial_theme = if start_dark {
            theme::dark()
        } else {
            theme::light()
        };
        let theme = cx.signal(initial_theme);
        cx.provide_context(theme);

        let items = cx.signal(initial_items);
        let filter = cx.signal(Filter::All);
        let search = cx.signal(String::new());
        let selected_id = cx.signal(first_id);

        let gen_length = cx.signal(22.0_f32);
        let gen_upper = cx.signal(true);
        let gen_lower = cx.signal(true);
        let gen_digits = cx.signal(true);
        let gen_symbols = cx.signal(true);
        let gen_avoid_ambiguous = cx.signal(true);
        let gen_seed = cx.signal(0x4b65_7977_656c_6c01_u64);

        let counts = cx.memo(move || items.with(|list| SidebarCounts::compute(list)));
        let filtered = cx.memo(move || {
            let filter = filter.get();
            let query = search.get();
            items.with(|list| {
                list.iter()
                    .filter(|item| match &filter {
                        Filter::All => true,
                        Filter::Favorites => item.favorite,
                        Filter::Category(cat) => item.category == *cat,
                        Filter::Tag(tag) => item.tags.iter().any(|t| t == tag),
                    })
                    .filter(|item| item.matches_search(&query))
                    .cloned()
                    .collect()
            })
        });
        let selected_item = cx.memo(move || {
            let id = selected_id.get()?;
            items.with(|list| list.iter().find(|it| it.id == id).cloned())
        });
        let generated_password = cx.memo(move || {
            generate_password(GeneratorOptions {
                length: gen_length.get().round().clamp(8.0, 64.0) as usize,
                uppercase: gen_upper.get(),
                lowercase: gen_lower.get(),
                digits: gen_digits.get(),
                symbols: gen_symbols.get(),
                avoid_ambiguous: gen_avoid_ambiguous.get(),
                seed: gen_seed.get(),
            })
        });

        let state = Self {
            theme,
            unlocked: cx.signal(start_unlocked),
            master_input: cx.signal(String::new()),
            unlock_error: cx.signal(None),
            items,
            next_id: cx.signal(next_id),
            filter,
            search,
            selected_id,
            reveal_password: cx.signal(false),
            reveal_history: cx.signal(None),
            confirm_delete: cx.signal(false),
            mode: cx.signal(DetailMode::View),
            copied: cx.signal(None),
            copied_rev: cx.signal(0),
            auto_lock_secs: cx.signal(300),
            activity_rev: cx.signal(0),
            gen_length,
            gen_upper,
            gen_lower,
            gen_digits,
            gen_symbols,
            gen_avoid_ambiguous,
            gen_seed,
            search_focus: cx.focus_handle(),
            master_focus: cx.focus_handle(),
            list_scroll: cx.scroll_handle(),
            counts,
            filtered,
            selected_item,
            generated_password,
        };
        let mut auto_lock: Option<TimerHandle> = None;
        cx.effect(move || {
            if let Some(old) = auto_lock.take() {
                old.cancel();
            }
            let unlocked = state.unlocked.get();
            let secs = state.auto_lock_secs.get();
            let _ = state.activity_rev.get();
            if unlocked && secs > 0 {
                auto_lock = Some(cx.timeout(Duration::from_secs(secs), move || {
                    state.lock();
                }));
            }
        });
        let mut copy_clear: Option<TimerHandle> = None;
        cx.effect(move || {
            if let Some(old) = copy_clear.take() {
                old.cancel();
            }
            let _ = state.copied_rev.get();
            if state.copied.with_untracked(Option::is_some) {
                copy_clear = Some(cx.timeout(Duration::from_secs(2), move || {
                    state.copied.set(None);
                }));
            }
        });
        state
    }

    pub fn touch(self) {
        self.activity_rev.update(|r| *r = r.wrapping_add(1));
    }

    pub fn toggle_theme(self) {
        let dark = self.theme.with_untracked(|t| t.dark);
        self.theme
            .set(if dark { theme::light() } else { theme::dark() });
        self.touch();
    }

    pub fn unlock(self) {
        let empty = self.master_input.with_untracked(|s| s.trim().is_empty());
        if empty {
            self.unlock_error
                .set(Some("Enter your master password to unlock this vault."));
            return;
        }
        self.unlock_error.set(None);
        self.master_input.set(String::new());
        self.reveal_password.set(false);
        self.reveal_history.set(None);
        self.confirm_delete.set(false);
        self.copied.set(None);
        self.touch();
        self.unlocked.set(true);
    }

    pub fn lock(self) {
        self.reveal_password.set(false);
        self.reveal_history.set(None);
        self.confirm_delete.set(false);
        self.copied.set(None);
        self.master_input.set(String::new());
        self.unlock_error.set(None);
        self.mode.set(DetailMode::View);
        self.unlocked.set(false);
    }

    pub fn select(self, id: u64) {
        self.selected_id.set(Some(id));
        self.reveal_password.set(false);
        self.reveal_history.set(None);
        self.confirm_delete.set(false);
        self.mode.set(DetailMode::View);
        self.touch();
    }

    pub fn set_filter(self, filter: Filter) {
        self.filter.set(filter);
        self.list_scroll.jump_to_start();
        let current = self.selected_id.get_untracked();
        let still_visible = self
            .filtered
            .with_untracked(|list| current.is_some_and(|id| list.iter().any(|i| i.id == id)));
        if !still_visible {
            let first = self
                .filtered
                .with_untracked(|list| list.first().map(|i| i.id));
            self.selected_id.set(first);
            self.reveal_password.set(false);
            self.reveal_history.set(None);
            self.confirm_delete.set(false);
        }
        self.touch();
    }

    pub fn move_selection(self, delta: isize) {
        let next = self.filtered.with_untracked(|list| {
            if list.is_empty() {
                return None;
            }
            let current = self
                .selected_id
                .get_untracked()
                .and_then(|id| list.iter().position(|it| it.id == id));
            let idx = match current {
                Some(i) => {
                    let target = i as isize + delta;
                    target.clamp(0, list.len() as isize - 1) as usize
                }
                None => 0,
            };
            Some((idx, list[idx].id))
        });
        if let Some((idx, id)) = next {
            self.select(id);
            self.list_scroll.scroll_to_index(idx);
        }
    }

    pub fn toggle_favorite(self, id: u64) {
        self.items.update(|list| {
            if let Some(it) = list.iter_mut().find(|it| it.id == id) {
                it.favorite = !it.favorite;
            }
        });
        self.touch();
    }

    pub fn delete_item(self, id: u64) {
        let next_sel = self.filtered.with_untracked(|list| {
            let pos = list.iter().position(|i| i.id == id)?;
            list.get(pos + 1)
                .or_else(|| pos.checked_sub(1).and_then(|p| list.get(p)))
                .map(|i| i.id)
        });
        self.items.update(|list| list.retain(|it| it.id != id));
        self.selected_id.set(next_sel);
        self.reveal_password.set(false);
        self.reveal_history.set(None);
        self.confirm_delete.set(false);
        self.mode.set(DetailMode::View);
        self.touch();
    }

    pub fn copy(self, event: &mut Event, field: CopiedField, text: impl Into<SharedStr>) {
        event.copy_to_clipboard(text);
        let rev = self.copied_rev.get_untracked().wrapping_add(1);
        self.copied_rev.set(rev);
        self.copied.set(Some((field, rev)));
        self.touch();
    }

    pub fn cycle_auto_lock(self) {
        let current = self.auto_lock_secs.get_untracked();
        let idx = AUTO_LOCK_PRESETS
            .iter()
            .position(|&(s, _)| s == current)
            .unwrap_or(1);
        let next = AUTO_LOCK_PRESETS[(idx + 1) % AUTO_LOCK_PRESETS.len()].0;
        self.auto_lock_secs.set(next);
        self.touch();
    }

    pub fn regenerate(self) {
        self.gen_seed
            .update(|s| *s = s.wrapping_mul(6364136223846793005).wrapping_add(1));
        self.touch();
    }

    pub fn category_icon(cat: Category) -> &'static str {
        match cat {
            Category::Login => crate::icons::GLOBE,
            Category::Card => crate::icons::CARD,
            Category::Note => crate::icons::NOTE,
            Category::Key => crate::icons::TERMINAL,
        }
    }
}

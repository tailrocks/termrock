use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use termrock::core::{
    event::{Key, Outcome},
    id::WidgetId,
    keymap::NavKeys,
    list::{Cursor, KeyStep},
    pointer::{MouseTarget, PointerEvent},
};
use termrock::theme::Tone;
use termrock::ui::{ctx::RenderCtx, text};
use termrock::widgets::{
    button::{Button, ButtonRow, RowOverflow},
    grouped_table::{GroupedRow, GroupedTable},
    list::{ListBox, ListItem, SelectMode},
    panel::Panel,
};

use super::{ID, RowKey};
use crate::usage_connections::{BoardMetric, UsageBoard, UsageEntry, product_label};

pub(super) const ROWS: WidgetId = ID.sub("row");
pub(super) const LOCAL_ROWS: WidgetId = ID.sub("local_row");

pub(super) struct Entry {
    key: RowKey,
    pub(super) label: String,
    pub(super) provider: String,
    account_text: String,
    reading_text: String,
    value_text: String,
    value_tone: Tone,
    pub(super) indices: Vec<usize>,
    pub(super) ranked: Vec<usize>,
    pub(super) account: Option<UsageEntry>,
    member_ids: Vec<String>,
}

#[derive(Clone, Copy)]
pub(super) enum Status<'a> {
    Loading,
    Updating,
    Error(&'a str),
    Ready,
}

impl<'a> Status<'a> {
    fn line(self) -> Option<(&'a str, Tone)> {
        match self {
            Self::Loading => Some(("Loading usage…", Tone::Secondary)),
            Self::Updating => Some(("Updating usage…", Tone::Secondary)),
            Self::Error(error) => Some((error, Tone::Error)),
            Self::Ready => None,
        }
    }
}

pub(super) struct Dashboard {
    pub(super) entries: Vec<Entry>,
    pub(super) list: ListBox,
    pub(super) buttons: Vec<(&'static str, Button)>,
    pub(super) table: GroupedTable,
    /// Which ROWS widget the last render actually drew: the grouped table
    /// or the compact/priority `ListBox`. Pointer and keyboard routing
    /// must follow the rendered widget, not the tab alone, because the
    /// compact fallback renders the list even in All Usage.
    pub(super) table_rendered: bool,
    col_width: u16,
    list_labels: Vec<String>,
}

impl Default for Dashboard {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            list: ListBox::new(ROWS, Vec::new(), SelectMode::Single)
                .type_ahead(false)
                .empty_text("No readings"),
            buttons: Vec::new(),
            table: GroupedTable::new(
                ROWS,
                vec!["Account".into(), "Reading".into(), "Value".into()],
            ),
            table_rendered: false,
            col_width: 80,
            list_labels: Vec::new(),
        }
    }
}

impl Dashboard {
    fn value_max_width(&self) -> usize {
        let floor = usize::from(self.col_width).saturating_sub(19);
        (usize::from(self.col_width) * 48 / 100)
            .clamp(28, 54)
            .min(floor)
    }

    fn sync_value_widths(&mut self) {
        let max_w = self.value_max_width();
        self.list.items = self
            .entries
            .iter()
            .zip(self.list_labels.iter())
            .map(|(entry, label)| {
                ListItem::new(label)
                    .meta(&text::truncate(&entry.value_text, max_w))
                    .meta_tone(entry.value_tone)
            })
            .collect();
        self.table.set_rows(
            self.entries
                .iter()
                .map(|entry| {
                    GroupedRow::new(
                        entry.provider.clone(),
                        vec![entry.account_text.clone(), entry.reading_text.clone()],
                        text::truncate(&entry.value_text, max_w),
                        entry.value_tone,
                    )
                })
                .collect(),
        );
    }
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn cursor(&self) -> usize {
        self.list.cursor
    }

    pub(super) fn primary(&self) -> WidgetId {
        if self.entries.is_empty() {
            ID.sub("switch")
        } else {
            ROWS
        }
    }

    pub(super) fn replace(&mut self, data: &UsageBoard) {
        let previous = self.entries.get(self.cursor()).map(|entry| &entry.key);
        let mut groups: HashMap<_, usize> = HashMap::new();
        let mut entries: Vec<Entry> = Vec::new();
        let accounts: HashMap<_, _> = data
            .providers
            .iter()
            .flat_map(|provider| {
                provider.accounts.iter().map(move |a| {
                    (
                        (provider.id.as_str(), a.id.as_str()),
                        (provider.name.as_str(), a),
                    )
                })
            })
            .collect();
        let provider_names: HashMap<_, _> = data
            .providers
            .iter()
            .map(|provider| (provider.id.as_str(), provider.name.as_str()))
            .collect();
        for (i, row) in data.rows.iter().enumerate() {
            if !data.priority
                && let Some(id) = &row.account
            {
                let key = (row.provider.as_str(), id.as_str());
                if let Some(&index) = groups.get(&key) {
                    entries[index].indices.push(i);
                    continue;
                }
                groups.insert(key, entries.len());
                let (provider, account) = accounts
                    .get(&key)
                    .copied()
                    .map_or((row.group.as_str(), None), |(provider, a)| {
                        (provider, Some(a))
                    });
                entries.push(Entry {
                    key: RowKey::Account(row.provider.clone(), id.clone()),
                    label: account.map_or_else(|| row.title.clone(), |a| a.label.clone()),
                    account_text: String::new(),
                    reading_text: String::new(),
                    value_text: String::new(),
                    value_tone: Tone::Muted,
                    provider: short_provider(&row.provider, provider).into(),
                    indices: vec![i],
                    ranked: Vec::new(),
                    account: account.cloned(),
                    member_ids: Vec::new(),
                });
            } else {
                entries.push(Entry {
                    key: super::Board::metric_key(row),
                    label: row.title.clone(),
                    account_text: String::new(),
                    reading_text: String::new(),
                    value_text: String::new(),
                    value_tone: Tone::Muted,
                    provider: short_provider(
                        &row.provider,
                        provider_names
                            .get(row.provider.as_str())
                            .copied()
                            .unwrap_or(&row.group),
                    )
                    .into(),
                    indices: vec![i],
                    ranked: Vec::new(),
                    account: None,
                    member_ids: row.members.iter().map(|m| m.id.clone()).collect(),
                });
            }
        }
        if !data.priority {
            let unified_members: HashSet<_> = data
                .rows
                .iter()
                .flat_map(|row| &row.members)
                .map(|account| (account.provider.as_str(), account.id.as_str()))
                .collect();
            for provider in &data.providers {
                for account in &provider.accounts {
                    let key = (provider.id.as_str(), account.id.as_str());
                    if !groups.contains_key(&key) && !unified_members.contains(&key) {
                        entries.push(Entry {
                            key: RowKey::Account(provider.id.clone(), account.id.clone()),
                            label: account.label.clone(),
                            account_text: String::new(),
                            reading_text: String::new(),
                            value_text: String::new(),
                            value_tone: Tone::Muted,
                            provider: short_provider(&provider.id, &provider.name).into(),
                            indices: Vec::new(),
                            ranked: Vec::new(),
                            account: Some(account.clone()),
                            member_ids: Vec::new(),
                        });
                    }
                }
            }
        }
        let cursor = previous
            .and_then(|key| entries.iter().position(|entry| &entry.key == key))
            .unwrap_or_else(|| self.cursor().min(entries.len().saturating_sub(1)));

        for entry in &mut entries {
            entry.ranked.clone_from(&entry.indices);
            entry.ranked.sort_by_key(|&index| {
                let row = &data.rows[index];
                Reverse((urgency(row.severity), row.bounded))
            });
        }
        if !data.priority {
            let mut rank: HashMap<String, usize> = HashMap::new();
            for entry in &entries {
                let next = rank.len();
                rank.entry(entry.provider.clone()).or_insert(next);
            }
            entries.sort_by_key(|entry| rank[entry.provider.as_str()]);
        }
        let cursor = if !data.priority {
            previous
                .and_then(|key| entries.iter().position(|entry| &entry.key == key))
                .unwrap_or_else(|| self.cursor().min(entries.len().saturating_sub(1)))
        } else {
            cursor
        };
        let mut labels = HashMap::new();
        let mut provider_labels = HashMap::new();
        for entry in &entries {
            *labels.entry(entry.label.as_str()).or_insert(0) += 1;
            *provider_labels
                .entry((entry.provider.as_str(), entry.label.as_str()))
                .or_insert(0) += 1;
        }
        self.list_labels = entries
            .iter()
            .map(|entry| {
                let reading = entry.ranked.first().map(|&index| &data.rows[index]);
                let duplicate = labels
                    .get(entry.label.as_str())
                    .is_some_and(|&count| count > 1);
                let has_provider =
                    !entry.provider.is_empty() && entry.label.contains(&entry.provider);
                let base = if duplicate && !has_provider {
                    format!("{} · {}", entry.provider, entry.label)
                } else {
                    entry.label.clone()
                };
                let mut label = account_display_label(
                    &base,
                    &entry.provider,
                    &entry.label,
                    entry.account.as_ref(),
                    &provider_labels,
                );
                if !data.priority && entry.account.is_some() {
                    if let Some(reading) = reading {
                        label = format!("{label} · {}", reading.label);
                    }
                } else if !duplicate && !has_provider {
                    label = format!("{label} · {}", entry.provider);
                }
                label
            })
            .collect();
        let account_texts: Vec<String> = entries
            .iter()
            .map(|entry| {
                account_display_label(
                    &entry.label,
                    &entry.provider,
                    &entry.label,
                    entry.account.as_ref(),
                    &provider_labels,
                )
            })
            .collect();
        for (entry, account_text) in entries.iter_mut().zip(account_texts) {
            entry.account_text = account_text;
            let reading = entry.ranked.first().map(|&index| &data.rows[index]);
            entry.reading_text = reading.map(|row| row.label.clone()).unwrap_or_default();
            let (value, tone) = reading.map_or(("No visible readings", Tone::Muted), |row| {
                (row.value.as_str(), row.severity)
            });
            entry.value_text = value.to_string();
            entry.value_tone = tone;
        }
        self.entries = entries;
        self.sync_value_widths();
        self.list.cursor = cursor;
        self.list.core.scroll.set_content(self.entries.len());
        self.list.core.scroll.ensure_visible(cursor);
    }

    /// Route ROWS pointer input to the widget the last render drew.
    /// Wheel events go only to that widget: it owns the scroll state the
    /// renderer reads. Table clicks sync the cursor into the list that
    /// owns keyboard navigation, then keep list click bookkeeping.
    pub(super) fn rows_pointer(&mut self, ev: &PointerEvent) -> Outcome {
        if self.table_rendered {
            let response = self.table.pointer(ev);
            self.list.cursor = self.table.cursor;
            if ev.wheel().is_some() {
                return response.outcome();
            }
            return self.list.pointer(ev).outcome();
        }
        self.list.pointer(ev).outcome()
    }

    pub(super) fn button_pointer(&mut self, ev: &PointerEvent) -> Option<&'static str> {
        button_pointer(&mut self.buttons, ev)
    }

    pub(super) fn select_account(&mut self, account_id: &str) -> bool {
        let pos = self
            .entries
            .iter()
            .position(|entry| {
                entry.account.as_ref().is_some_and(|a| a.id == account_id)
                    || matches!(&entry.key, RowKey::Account(_, id) if id == account_id)
            })
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|entry| entry.member_ids.iter().any(|id| id == account_id))
            });
        if let Some(pos) = pos {
            self.list.cursor = pos;
            self.table.cursor = pos;
            self.list.core.scroll.ensure_visible(pos);
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(super) fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        ctx: &mut RenderCtx,
        priority: bool,
        data: Option<&UsageBoard>,
        status: Status<'_>,
    ) {
        let theme = ctx.theme;
        let title = if priority { "Priority" } else { "All Accounts" };
        let meta = data.map_or_else(String::new, |data| {
            if !priority && data.rows.iter().all(|row| row.account.is_some()) {
                text::plural(self.entries.len(), "account", "accounts")
            } else {
                text::plural(data.rows.len(), "reading", "readings")
            }
        });
        let inner = Panel::framed(Some(title))
            .meta(&meta)
            .render(area, buf, theme);
        self.render_content(inner, buf, ctx, priority, data, status);
    }

    pub(super) fn render_content(
        &mut self,
        inner: Rect,
        buf: &mut Buffer,
        ctx: &mut RenderCtx,
        priority: bool,
        data: Option<&UsageBoard>,
        status: Status<'_>,
    ) {
        self.table_rendered = false;
        let theme = ctx.theme;
        if inner.is_empty() {
            return;
        }

        let scope = if priority { "All Accounts" } else { "Priority" };
        let mut buttons = vec![
            ("switch", Button::secondary(ID.sub("switch"), scope)),
            ("add", Button::secondary(ID.sub("add"), "Connect…")),
        ];
        if let Some(data) = data {
            if !data.providers.is_empty() {
                buttons.push((
                    "providers",
                    Button::secondary(ID.sub("providers"), "Providers"),
                ));
            }
            buttons.push(("reload", Button::secondary(ID.sub("reload"), "Refresh")));
            buttons.push((
                "more",
                Button::secondary(
                    ID.sub("more"),
                    if data.attention.is_empty() {
                        "Actions…"
                    } else {
                        "Attention…"
                    },
                ),
            ));
            if let Some(entry) = self.entries.get(self.cursor()) {
                if !priority && entry.account.is_some() {
                    buttons.push(("manage", Button::secondary(ID.sub("manage"), "Manage")));
                }
                let label = if entry.indices.len() > 1 {
                    "Readings"
                } else {
                    "Details"
                };
                buttons.push(("save", Button::primary(ID.sub("save"), label)));
            }
        } else if matches!(status, Status::Error(_)) {
            buttons.push(("save", Button::primary(ID.sub("save"), "Retry")));
        }
        let (body, rendered_buttons) =
            render_toolbar_and_status(buttons, 2, inner, buf, ctx, status);
        self.buttons = rendered_buttons;
        let Some(data) = data else { return };
        if self.entries.is_empty() {
            if priority && !data.empty {
                render_all_clear(data, body, buf, theme);
                return;
            }
            let message = if matches!(
                data.summary.as_str(),
                "Priority" | "All Usage" | "All Accounts"
            ) {
                "No usage readings available."
            } else {
                &data.summary
            };
            for (i, part) in text::wrap(message, body.width as usize)
                .iter()
                .take(body.height as usize)
                .enumerate()
            {
                line(
                    body,
                    i as u16,
                    buf,
                    part,
                    theme.secondary().bg(theme.canvas),
                );
            }
            return;
        }
        self.list.chosen = Some(self.cursor());
        if body.height < 5 || body.width < 40 {
            if body.width != self.col_width {
                self.col_width = body.width;
                self.sync_value_widths();
            }
            self.list.render(body, buf, ctx, theme.canvas);
            return;
        }
        let (list, preview) = split_list_preview(inner.width, body, 54, 5);
        if list.width != self.col_width {
            self.col_width = list.width;
            self.sync_value_widths();
        }
        let label = if priority {
            "Reading"
        } else {
            "Account / reading"
        };
        let bare_percent = data
            .rows
            .iter()
            .any(|row| row.bounded && row.value.trim().ends_with('%'));
        let remaining = data
            .settings
            .flags
            .iter()
            .find(|(key, _, _)| *key == "remaining")
            .is_none_or(|(_, _, on)| *on);
        let heading = match (bare_percent, remaining) {
            (true, true) => "Value (% left)",
            (true, false) => "Value (% used)",
            (false, _) => "Value",
        };
        if priority {
            line(list, 0, buf, label, theme.secondary().bg(theme.canvas));
            let width = text::width(heading) as u16;
            let x = list.right().saturating_sub(width + 3);
            buf.set_string(x, list.y, heading, theme.secondary().bg(theme.canvas));
            self.list.render(
                Rect::new(list.x, list.y + 1, list.width, list.height - 1),
                buf,
                ctx,
                theme.canvas,
            );
        } else {
            self.render_usage_table(list, buf, ctx, data, heading);
        }
        if let Some(entry) = self.entries.get(self.cursor()) {
            render_preview(entry, data, preview, buf, ctx);
        }
    }

    fn render_usage_table(
        &mut self,
        list: Rect,
        buf: &mut Buffer,
        ctx: &mut RenderCtx,
        _data: &UsageBoard,
        heading: &str,
    ) {
        self.table_rendered = true;
        self.table.headings = vec!["Account".into(), "Reading".into(), heading.into()];
        self.table.cursor = self.cursor();
        self.table.render(list, buf, ctx, ctx.theme.canvas);
        // The grouped layout is the navigation viewport when the table is
        // rendered: the hidden ListBox never renders in this mode, so its
        // viewport would stay zero (or stale from Priority) and
        // PageUp/PageDown would move a single entry. Feed it the number
        // of entries the table viewport actually shows.
        if self.table.page_len > 0 {
            self.list.core.scroll.set_viewport(self.table.page_len);
        }
        // Pointer clicks on the table move its cursor; mirror into the list
        // that owns keyboard navigation so both read one selection.
        if self.table.cursor != self.cursor() {
            self.list.cursor = self.table.cursor;
        }
    }
}

fn line(area: Rect, i: u16, buf: &mut Buffer, value: &str, style: Style) {
    if i < area.height && area.width > 0 {
        buf.set_string(
            area.x,
            area.y + i,
            text::truncate(value, area.width as usize),
            style,
        );
    }
}

fn render_preview(entry: &Entry, data: &UsageBoard, area: Rect, buf: &mut Buffer, ctx: &RenderCtx) {
    let theme = ctx.theme;
    let pace = entry.ranked.iter().any(|&index| {
        data.rows[index]
            .bounded_bar()
            .is_some_and(|(_, pace)| pace.is_some())
    });
    let meta = if pace {
        format!("{} · │ pace", entry.provider)
    } else {
        entry.provider.clone()
    };
    let inner = Panel::card(Some(&entry.label))
        .meta(&meta)
        .render(area, buf, theme);
    if entry.indices.is_empty() {
        line(
            inner,
            0,
            buf,
            "No visible readings",
            theme.muted().bg(theme.surface),
        );
        if let Some(account) = &entry.account {
            let mut y = 1u16;
            for item in account.summary.iter() {
                if y >= inner.height {
                    break;
                }
                line(inner, y, buf, item, theme.secondary().bg(theme.surface));
                y += 1;
            }
            push_linked_profiles(inner, &mut y, buf, theme, Some(account));
        }
        return;
    }
    let indices = &entry.ranked;
    let value_width = indices
        .iter()
        .take(inner.height as usize)
        .map(|&index| text::width(&data.rows[index].value) as u16)
        .max()
        .unwrap_or(0)
        .max(inner.width / 3)
        .min(inner.width.saturating_sub(14).max(inner.width / 2));
    for (i, &index) in indices.iter().take(inner.height as usize).enumerate() {
        let BoardMetric {
            label,
            value,
            severity,
            ..
        } = &data.rows[index];
        let bar_width = if inner.width.saturating_sub(value_width) >= 32 {
            12
        } else {
            0
        };
        let label_width = inner
            .width
            .saturating_sub(value_width + if bar_width > 0 { bar_width + 4 } else { 2 });
        let row_area = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
        let (label_area, value_area) = if label_width == 0 {
            (Rect::ZERO, row_area)
        } else {
            (
                Rect::new(row_area.x, row_area.y, label_width, 1),
                Rect::new(row_area.right() - value_width, row_area.y, value_width, 1),
            )
        };
        let label_style = theme.primary().bg(theme.surface);
        let value_style = Style::new().fg(theme.tone(*severity)).bg(theme.surface);
        line(label_area, 0, buf, label, label_style);
        line(value_area, 0, buf, value, value_style);
        if bar_width > 0
            && let Some((amount, pace)) = data.rows[index].bounded_bar()
        {
            let bar_x = value_area.x.saturating_sub(bar_width + 2);
            let glyphs = theme.glyphs;
            for (cell, segment) in quota_bar(amount, pace, bar_width).enumerate() {
                let (glyph, style) = match segment {
                    BarSegment::Pace => ("│", theme.primary().bg(theme.surface)),
                    BarSegment::Fill => (glyphs.bar_fill, value_style),
                    BarSegment::Track => (glyphs.bar_empty, theme.faint().bg(theme.surface)),
                };
                buf.set_string(bar_x + cell as u16, row_area.y, glyph, style);
            }
        }
    }
    let mut y = indices.len().min(inner.height as usize) as u16;
    if indices.len() == 1 {
        y = 1;
        let row = &data.rows[indices[0]];
        let mut seen: Vec<&str> = vec![row.label.trim(), row.value.trim()];
        if let Some(reset_text) = &row.reset
            && !reset_text.trim().is_empty()
            && y < inner.height
        {
            push_wrapped(
                inner,
                &mut y,
                buf,
                reset_text,
                theme.secondary().bg(theme.surface),
            );
            seen.push(reset_text.trim());
        }
        for detail in row.inspector.iter().chain(row.details.iter()) {
            let trimmed = detail.trim();
            if trimmed.is_empty()
                || seen
                    .iter()
                    .any(|s| *s == trimmed || (!s.is_empty() && s.contains(trimmed)))
            {
                continue;
            }
            seen.push(trimmed);
            push_wrapped(inner, &mut y, buf, detail, theme.muted().bg(theme.surface));
        }
    }
    push_linked_profiles(inner, &mut y, buf, theme, entry.account.as_ref());
}

pub(super) struct LocalProfilesDashboard {
    pub(super) table: GroupedTable,
    pub(super) buttons: Vec<(&'static str, Button)>,
    pub(super) ids: Vec<String>,
}

impl Default for LocalProfilesDashboard {
    fn default() -> Self {
        Self {
            table: GroupedTable::new(
                LOCAL_ROWS,
                vec!["Profile".into(), "Routing / Link".into(), "Activity".into()],
            ),
            buttons: Vec::new(),
            ids: Vec::new(),
        }
    }
}

impl LocalProfilesDashboard {
    pub(super) fn primary(&self) -> WidgetId {
        if self.ids.is_empty() {
            ID.sub("local_reload")
        } else {
            LOCAL_ROWS
        }
    }

    pub(super) fn replace(&mut self, data: &UsageBoard) {
        let previous = self.ids.get(self.table.cursor).cloned();
        self.ids = data.local_profiles.iter().map(|p| p.id.clone()).collect();
        self.table.set_rows(
            data.local_profiles
                .iter()
                .map(|profile| {
                    let profile_col = if profile.aliases.is_empty() {
                        profile.path.clone()
                    } else {
                        format!("{} · {}", profile.path, profile.aliases.join(", "))
                    };
                    let routing_col = profile
                        .linked_label
                        .as_deref()
                        .unwrap_or(&profile.routing)
                        .to_string();
                    GroupedRow::new(
                        profile.tool.clone(),
                        vec![profile_col, routing_col],
                        profile.value.clone(),
                        profile.tone,
                    )
                })
                .collect(),
        );
        self.table.cursor = previous
            .and_then(|id| self.ids.iter().position(|x| x == &id))
            .unwrap_or_else(|| self.table.cursor.min(self.ids.len().saturating_sub(1)));
    }

    pub(super) fn selected<'a>(
        &self,
        data: &'a UsageBoard,
    ) -> Option<&'a crate::usage_connections::LocalProfileRow> {
        data.local_profiles.get(self.table.cursor)
    }

    pub(super) fn on_key(&mut self, key: &Key) -> Outcome {
        if !key.plain() || self.ids.is_empty() {
            return Outcome::Ignored;
        }
        let Some(KeyStep::Nav(nav)) = KeyStep::of(key, &NavKeys::VIM, false) else {
            return Outcome::Ignored;
        };
        let mut cursor = Cursor::new(self.table.cursor);
        let moved = cursor.apply(nav, self.ids.as_slice(), self.table.page_len);
        if let Some(next) = moved.index() {
            self.table.cursor = next;
        }
        moved.outcome()
    }

    pub(super) fn button_pointer(&mut self, ev: &PointerEvent) -> Option<&'static str> {
        button_pointer(&mut self.buttons, ev)
    }

    pub(super) fn render(
        &mut self,
        inner: Rect,
        buf: &mut Buffer,
        ctx: &mut RenderCtx,
        data: Option<&UsageBoard>,
        status: Status<'_>,
    ) {
        let theme = ctx.theme;
        if inner.is_empty() {
            return;
        }
        let mut buttons = vec![
            (
                "reload",
                Button::secondary(ID.sub("local_reload"), "Refresh"),
            ),
            ("add", Button::secondary(ID.sub("local_add"), "Connect…")),
        ];
        if let Some(data) = data
            && let Some(profile) = self.selected(data)
            && profile.linked_account.is_some()
        {
            buttons.push((
                "open_linked",
                Button::primary(ID.sub("local_open"), "Open account"),
            ));
        }
        let (body, rendered_buttons) =
            render_toolbar_and_status(buttons, 0, inner, buf, ctx, status);
        self.buttons = rendered_buttons;
        let Some(data) = data else { return };
        if data.local_profiles.is_empty() {
            line(
                body,
                0,
                buf,
                "No local CLI profiles discovered.",
                theme.secondary().bg(theme.canvas),
            );
            line(
                body,
                1,
                buf,
                "Discovers ~/.claude*, ~/.codex*, ~/.omp/profiles/*, ~/.pi*, OpenCode, Grok, Cursor.",
                theme.muted().bg(theme.canvas),
            );
            return;
        }
        if body.height < 5 || body.width < 40 {
            self.table.render(body, buf, ctx, theme.canvas);
            return;
        }
        let (left, right) = split_list_preview(inner.width, body, 52, 6);
        self.table.render(left, buf, ctx, theme.canvas);
        if let Some(profile) = self.selected(data) {
            render_local_profile_preview(profile, data, right, buf, theme);
        }
    }
}

pub(super) fn button_pointer(
    buttons: &mut [(&'static str, Button)],
    ev: &PointerEvent,
) -> Option<&'static str> {
    buttons
        .iter_mut()
        .find(|(_, button)| button.id == ev.id)
        .and_then(|(action, button)| button.pointer(ev).has_actions().then_some(*action))
}

pub(super) fn button_key(
    buttons: &mut [(&'static str, Button)],
    key: &Key,
    focus: Option<WidgetId>,
) -> Option<(Outcome, Option<&'static str>)> {
    let focus = focus?;
    let (action, button) = buttons.iter_mut().find(|(_, button)| button.id == focus)?;
    let (outcome, activate) = button.on_key(key);
    Some((outcome, activate.then_some(*action)))
}

fn account_display_label(
    base: &str,
    provider: &str,
    raw_label: &str,
    account: Option<&UsageEntry>,
    provider_labels: &HashMap<(&str, &str), usize>,
) -> String {
    if let Some(account) = account
        && provider_labels
            .get(&(provider, raw_label))
            .is_some_and(|&count| count > 1)
    {
        let tail: Vec<_> = account.id.chars().rev().take(8).collect();
        let discriminator: String = tail.into_iter().rev().collect();
        format!("{base} ({discriminator})")
    } else {
        base.to_string()
    }
}

fn render_toolbar_and_status(
    buttons_spec: Vec<(&'static str, Button)>,
    disable_from: usize,
    inner: Rect,
    buf: &mut Buffer,
    ctx: &mut RenderCtx,
    status: Status<'_>,
) -> (Rect, Vec<(&'static str, Button)>) {
    let theme = ctx.theme;
    let (keys, mut buttons): (Vec<_>, Vec<_>) = buttons_spec.into_iter().unzip();
    if matches!(status, Status::Loading | Status::Updating) {
        for button in buttons.iter_mut().skip(disable_from) {
            button.disabled = true;
        }
    }
    let toolbar = ButtonRow::new().overflow(RowOverflow::Wrap);
    let toolbar_h = toolbar.rows(inner.width, &buttons, theme).min(inner.height);
    let toolbar_area = Rect::new(inner.x, inner.y, inner.width, toolbar_h);
    toolbar.render(ID, toolbar_area, &mut buttons, buf, ctx, theme.canvas);
    let mut body = Rect::new(
        inner.x,
        toolbar_area.bottom(),
        inner.width,
        inner.height.saturating_sub(toolbar_h),
    );
    if let Some((message, tone)) = status.line() {
        line(
            body,
            0,
            buf,
            message,
            Style::new().fg(theme.tone(tone)).bg(theme.canvas),
        );
        body = Rect::new(
            body.x,
            body.y.saturating_add(1),
            body.width,
            body.height.saturating_sub(1),
        );
    }
    (body, keys.into_iter().zip(buttons).collect())
}

fn split_list_preview(
    inner_width: u16,
    body: Rect,
    wide_pct: u16,
    narrow_preview_h: u16,
) -> (Rect, Rect) {
    if inner_width >= 96 {
        let list_w = body.width * wide_pct / 100;
        (
            Rect::new(body.x, body.y, list_w, body.height),
            Rect::new(
                body.x + list_w + 2,
                body.y,
                body.width.saturating_sub(list_w + 2),
                body.height,
            ),
        )
    } else {
        let preview_h = narrow_preview_h.min(body.height / 2);
        (
            Rect::new(body.x, body.y, body.width, body.height - preview_h),
            Rect::new(body.x, body.bottom() - preview_h, body.width, preview_h),
        )
    }
}

fn push_wrapped(inner: Rect, y: &mut u16, buf: &mut Buffer, text: &str, style: Style) {
    if text.trim().is_empty() {
        return;
    }
    for part in text::wrap(text, inner.width as usize) {
        if *y >= inner.height {
            break;
        }
        line(inner, *y, buf, &part, style);
        *y += 1;
    }
}

fn push_linked_profiles(
    inner: Rect,
    y: &mut u16,
    buf: &mut Buffer,
    theme: &termrock::theme::Theme,
    account: Option<&UsageEntry>,
) {
    if let Some(account) = account
        && !account.linked_profiles.is_empty()
        && *y < inner.height
    {
        let text = format!("Local profiles: {}", account.linked_profiles.join(", "));
        push_wrapped(inner, y, buf, &text, theme.secondary().bg(theme.surface));
    }
}

fn render_local_profile_preview(
    profile: &crate::usage_connections::LocalProfileRow,
    data: &UsageBoard,
    area: Rect,
    buf: &mut Buffer,
    theme: &termrock::theme::Theme,
) {
    let meta = if profile.active {
        format!("{} · active in env", profile.tool)
    } else {
        profile.tool.clone()
    };
    let inner = Panel::card(Some(&profile.name))
        .meta(&meta)
        .render(area, buf, theme);
    let mut y = 0u16;
    push_wrapped(
        inner,
        &mut y,
        buf,
        &format!("Path: {}", profile.path),
        theme.primary().bg(theme.surface),
    );
    if !profile.aliases.is_empty() {
        push_wrapped(
            inner,
            &mut y,
            buf,
            &format!("Aliases: {}", profile.aliases.join(", ")),
            theme.secondary().bg(theme.surface),
        );
    }
    if !profile.routing.is_empty() {
        push_wrapped(
            inner,
            &mut y,
            buf,
            &format!("Routing: {}", profile.routing),
            theme.secondary().bg(theme.surface),
        );
    }
    if let Some(linked) = &profile.linked_label {
        push_wrapped(
            inner,
            &mut y,
            buf,
            &format!("Linked: {linked}"),
            theme.primary().bg(theme.surface),
        );
    }
    if let Some(account_id) = &profile.linked_account
        && let Some(account) = data
            .providers
            .iter()
            .flat_map(|p| p.accounts.iter())
            .find(|a| &a.id == account_id)
    {
        for summary_line in account.summary.iter().take(2) {
            push_wrapped(
                inner,
                &mut y,
                buf,
                summary_line,
                theme.muted().bg(theme.surface),
            );
        }
    }
    if !profile.value.is_empty() {
        push_wrapped(
            inner,
            &mut y,
            buf,
            &profile.value,
            Style::new().fg(theme.tone(profile.tone)).bg(theme.surface),
        );
    }
    for detail in &profile.details {
        push_wrapped(inner, &mut y, buf, detail, theme.muted().bg(theme.surface));
    }
}

fn render_all_clear(
    data: &UsageBoard,
    body: Rect,
    buf: &mut Buffer,
    theme: &termrock::theme::Theme,
) {
    let connected_accounts: usize = data.providers.iter().map(|p| p.accounts.len()).sum();
    let active_providers = data
        .providers
        .iter()
        .filter(|p| !p.accounts.is_empty())
        .count();
    let local_total = data.local_profiles.len();
    let local_active = data.local_profiles.iter().filter(|p| p.active).count();

    if body.width >= 72 && body.height >= 6 {
        let left_w = body.width / 2;
        let left = Rect::new(body.x, body.y, left_w.saturating_sub(1), body.height);
        let right = Rect::new(
            body.x + left_w + 1,
            body.y,
            body.width.saturating_sub(left_w + 1),
            body.height,
        );
        let left_inner = Panel::card(Some("Summary")).render(left, buf, theme);
        line(
            left_inner,
            0,
            buf,
            &format!(
                "Connected: {} across {}",
                text::plural(connected_accounts, "account", "accounts"),
                text::plural(active_providers, "provider", "providers")
            ),
            theme.primary().bg(theme.surface),
        );
        if local_total > 0 {
            line(
                left_inner,
                1,
                buf,
                &format!("Local profiles: {local_total} discovered · {local_active} active"),
                theme.secondary().bg(theme.surface),
            );
        } else {
            line(
                left_inner,
                1,
                buf,
                "All connected quotas are healthy.",
                theme.secondary().bg(theme.surface),
            );
        }
        let right_inner = Panel::card(Some("All clear")).render(right, buf, theme);
        let status_text = if matches!(
            data.summary.as_str(),
            "Priority" | "All Usage" | "All Accounts"
        ) {
            "No expiring credits or quota warnings."
        } else {
            &data.summary
        };
        line(
            right_inner,
            0,
            buf,
            status_text,
            theme.secondary().bg(theme.surface),
        );
        line(
            right_inner,
            1,
            buf,
            "Open All Accounts (a), Local Profiles (l), or Connect… (n).",
            theme.muted().bg(theme.surface),
        );
    } else {
        line(
            body,
            0,
            buf,
            "All clear — no priority readings. Open All Accounts (a) to browse.",
            theme.secondary().bg(theme.canvas),
        );
    }
}

fn urgency(tone: Tone) -> u8 {
    match tone {
        Tone::Danger | Tone::Error => 2,
        Tone::Warning => 1,
        _ => 0,
    }
}

fn short_provider<'a>(id: &'a str, name: &'a str) -> &'a str {
    if id == "antigravity" {
        "Antigravity"
    } else if name.is_empty() || name == id {
        product_label(id)
    } else {
        name
    }
}

pub(super) enum BarSegment {
    Pace,
    Fill,
    Track,
}

pub(super) fn quota_bar(
    amount: u8,
    pace: Option<u8>,
    width: u16,
) -> impl Iterator<Item = BarSegment> {
    let filled = (u16::from(amount.min(100)) * width).div_ceil(100);
    let tick = pace.map(|value| (u16::from(value) * width / 100).min(width.saturating_sub(1)));
    (0..width).map(move |i| {
        if tick == Some(i) {
            BarSegment::Pace
        } else if i < filled {
            BarSegment::Fill
        } else {
            BarSegment::Track
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage_connections::BoardSettings;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::layout::Position;
    use termrock::core::event::Key;
    use termrock::core::focus::FocusRing;
    use termrock::core::hit::{Axis, HitRegistry};
    use termrock::core::pointer::PointerEvent;
    use termrock::theme::{ColorLevel, Theme};
    use termrock::ui::ctx::{Interaction, RenderCtx};

    fn metric(i: usize) -> BoardMetric {
        BoardMetric {
            member_preferences: Vec::new(),
            account: Some(format!("a{i}")),
            members: Vec::new(),
            provider: "p".into(),
            metric: format!("m{i}"),
            title: format!("acct{i}"),
            label: "Session".into(),
            bounded: false,
            value: "1%".into(),
            exact_value: String::new(),
            group: "P".into(),
            bar: None,
            severity: Tone::Normal,
            reset: None,
            inspector: Vec::new(),
            details: Vec::new(),
            pinned: false,
        }
    }

    fn board_data(n: usize) -> UsageBoard {
        UsageBoard {
            providers: Vec::new(),
            priority: false,
            summary: "All Usage".into(),
            notices: Vec::new(),
            attention: Vec::new(),
            empty: false,
            alerts: Vec::new(),
            rows: (0..n).map(metric).collect(),
            share: String::new(),
            settings: BoardSettings {
                flags: Vec::new(),
                warning: 80,
                critical: 95,
                hidden: Vec::new(),
                proxy: false,
            },
            local_profiles: Vec::new(),
        }
    }

    fn render(dashboard: &mut Dashboard, data: &UsageBoard, area: Rect) -> (Buffer, HitRegistry) {
        let theme = Theme::for_level(ColorLevel::TrueColor);
        let mut buf = Buffer::empty(area);
        let mut hits = HitRegistry::default();
        let mut ring = FocusRing::default();
        {
            let mut ctx = RenderCtx::new(&theme, Interaction::default(), &mut hits, &mut ring);
            dashboard.render(area, &mut buf, &mut ctx, false, Some(data), Status::Ready);
        }
        (buf, hits)
    }

    #[test]
    fn compact_layout_wheel_scrolls_the_rendered_list_not_the_table() {
        // Width < 40 renders the plain ListBox even in All Usage, so the
        // wheel must move the list scroll the renderer reads, not the
        // hidden grouped table's scroll.
        let data = board_data(20);
        let mut dashboard = Dashboard::default();
        dashboard.replace(&data);
        let (_, hits) = render(&mut dashboard, &data, Rect::new(0, 0, 30, 12));
        assert!(!dashboard.table_rendered);
        let ev = PointerEvent::wheel_on(
            &hits,
            ROWS,
            Axis::Vertical,
            3,
            Position::new(5, 5),
            KeyModifiers::NONE,
        );
        let _ = dashboard.rows_pointer(&ev);
        assert!(
            dashboard.list.core.scroll.offset > 0,
            "wheel must scroll the visible list"
        );
        assert_eq!(dashboard.table.scroll.offset, 0);
    }

    #[test]
    fn grouped_layout_feeds_its_viewport_to_keyboard_paging() {
        // The hidden ListBox never renders in the grouped layout; without
        // feeding it the table's entry page size, PageDown moves one row.
        let data = board_data(20);
        let mut dashboard = Dashboard::default();
        dashboard.replace(&data);
        let _ = render(&mut dashboard, &data, Rect::new(0, 0, 80, 14));
        assert!(dashboard.table_rendered);
        let page = dashboard.table.page_len;
        assert!(page > 1 && page < 20, "page size from layout: {page}");
        assert_eq!(dashboard.list.core.scroll.viewport_len, page);
        let _ = dashboard.list.on_key(&Key {
            code: KeyCode::PageDown,
            mods: KeyModifiers::NONE,
        });
        assert_eq!(dashboard.cursor(), page);
    }

    #[test]
    fn grouped_layout_wheel_scrolls_the_rendered_table() {
        let data = board_data(20);
        let mut dashboard = Dashboard::default();
        dashboard.replace(&data);
        let (_, hits) = render(&mut dashboard, &data, Rect::new(0, 0, 80, 14));
        assert!(dashboard.table_rendered);
        let ev = PointerEvent::wheel_on(
            &hits,
            ROWS,
            Axis::Vertical,
            3,
            Position::new(5, 5),
            KeyModifiers::NONE,
        );
        let _ = dashboard.rows_pointer(&ev);
        assert!(
            dashboard.table.scroll.offset > 0,
            "wheel must scroll the visible table"
        );
    }

    #[test]
    fn local_profiles_on_key_delegates_to_core_cursor_navigation() {
        use crate::usage_connections::LocalProfileRow;
        let mut data = board_data(0);
        data.local_profiles = (0..6)
            .map(|i| LocalProfileRow {
                id: format!("p{i}"),
                tool: "Claude Code".into(),
                name: format!("p{i}"),
                path: format!("~/.claude{i}"),
                ..Default::default()
            })
            .collect();
        let mut local = LocalProfilesDashboard::default();
        local.replace(&data);
        local.table.page_len = 2;

        let plain = |code| Key {
            code,
            mods: KeyModifiers::NONE,
        };
        assert_eq!(local.on_key(&plain(KeyCode::Char('j'))), Outcome::Changed);
        assert_eq!(local.table.cursor, 1);
        assert_eq!(local.on_key(&plain(KeyCode::PageDown)), Outcome::Changed);
        assert_eq!(local.table.cursor, 3);
        assert_eq!(local.on_key(&plain(KeyCode::End)), Outcome::Changed);
        assert_eq!(local.table.cursor, 5);
        assert_eq!(local.on_key(&plain(KeyCode::Down)), Outcome::Consumed);
        assert_eq!(local.on_key(&plain(KeyCode::Home)), Outcome::Changed);
        assert_eq!(local.table.cursor, 0);
        assert_eq!(local.on_key(&plain(KeyCode::Char('l'))), Outcome::Ignored);
        assert_eq!(
            local.on_key(&Key {
                code: KeyCode::Down,
                mods: KeyModifiers::CONTROL,
            }),
            Outcome::Ignored
        );
    }
}

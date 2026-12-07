use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use termrock_core::id::{ItemKey, Part, PartRef, WidgetId};
use termrock_core::intent::Phase;
use termrock_core::pointer::{PointerEvent, scroll_input};
use termrock_core::response::Response;
use termrock_core::scroll::{ScrollPane, Scrollable};
use termrock_runtime::ctx::RenderCtx;
use termrock_text::cells as text;
use termrock_theme::Tone;

#[derive(Debug, Clone, PartialEq)]
pub struct GroupedRow {
    pub group: String,
    pub cells: Vec<String>,
    pub value: String,
    pub value_tone: Tone,
}

impl GroupedRow {
    pub fn new(
        group: impl Into<String>,
        cells: Vec<String>,
        value: impl Into<String>,
        value_tone: Tone,
    ) -> Self {
        Self {
            group: group.into(),
            cells,
            value: value.into(),
            value_tone,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GroupedTable {
    pub id: WidgetId,
    pub cursor: usize,
    pub scroll: ScrollPane,
    pub headings: Vec<String>,
    pub rows: Vec<GroupedRow>,
    /// Entries intersecting the viewport on the last render; used as the
    /// keyboard page size by owners that navigate entries, not lines.
    pub page_len: usize,
    revealed_key: Option<(usize, usize, u64)>,
}

impl GroupedTable {
    pub fn new(id: WidgetId, headings: Vec<String>) -> Self {
        Self {
            id,
            cursor: 0,
            scroll: ScrollPane::default(),
            headings,
            rows: Vec::new(),
            page_len: 0,
            revealed_key: None,
        }
    }

    pub fn set_rows(&mut self, rows: Vec<GroupedRow>) {
        self.rows = rows;
        if self.cursor >= self.rows.len() {
            self.cursor = self.rows.len().saturating_sub(1);
        }
        self.revealed_key = None;
    }

    pub fn pointer(&mut self, ev: &PointerEvent) -> Response<()> {
        if let Some(r) = scroll_input(self, ev) {
            return r;
        }
        if ev.is(Phase::Click)
            && let Some(index) = ev.index_of(Part::ROW)
            && index < self.rows.len()
        {
            self.cursor = index;
            return Response::changed();
        }
        Response::ignored()
    }

    fn layout(&self, total: usize) -> (Vec<usize>, usize) {
        let wrap_cols = self.headings.len().saturating_sub(1);
        let value_heading = self.headings.last().map_or("", String::as_str);
        let value_nat = self
            .rows
            .iter()
            .map(|r| text::width(&r.value))
            .max()
            .unwrap_or(0)
            .max(text::width(value_heading))
            .max(1);
        // Reserve at least one cell per wrapping column plus the gaps so
        // the value column can never push the wrapping columns past
        // `total`; in a very narrow area every column shrinks below the
        // former four-cell floor instead of overflowing the render area.
        let gaps_total = 2 * wrap_cols;
        let value_w = value_nat
            .min(total.saturating_sub(wrap_cols + gaps_total).max(1))
            .max(1);
        if wrap_cols == 0 {
            return (Vec::new(), value_w.min(total.max(1)));
        }
        let left_w = total.saturating_sub(value_w + 2);
        let nats: Vec<usize> = (0..wrap_cols)
            .map(|col| {
                let heading_w = text::width(&self.headings[col]);
                self.rows
                    .iter()
                    .map(|r| r.cells.get(col).map_or(0, |c| text::width(c)))
                    .max()
                    .unwrap_or(1)
                    .max(heading_w)
                    .max(1)
            })
            .collect();
        let gaps = 2 * wrap_cols.saturating_sub(1);
        let widths = if nats.iter().sum::<usize>() + gaps <= left_w {
            nats
        } else {
            // Columns may shrink to a single cell (never below it while
            // any width remains) so widths + gaps always fit `left_w`.
            let avail = left_w.saturating_sub(gaps);
            let sum: usize = nats.iter().sum();
            let mut out: Vec<usize> = if avail == 0 {
                vec![0; wrap_cols]
            } else {
                nats.iter()
                    .map(|n| (avail * n / sum.max(1)).clamp(1, avail))
                    .collect()
            };
            // Keep the sum within avail by trimming the widest column.
            while out.iter().sum::<usize>() > avail {
                let Some((i, _)) = out.iter().enumerate().max_by_key(|(_, w)| **w) else {
                    break;
                };
                if out[i] <= 1 {
                    // All columns are at the one-cell floor and still do
                    // not fit (more columns than cells): drop trailing
                    // columns to zero rather than overflowing.
                    if let Some(last) = out.iter_mut().rev().find(|w| **w > 0) {
                        *last = 0;
                        continue;
                    }
                    break;
                }
                out[i] -= 1;
            }
            out
        };
        (widths, value_w)
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &mut RenderCtx, bg: Color) {
        let theme = ctx.theme;
        if area.is_empty() || self.headings.is_empty() {
            return;
        }
        let total = area.width.saturating_sub(3) as usize;
        if total == 0 {
            return;
        }
        let (widths, value_w) = self.layout(total);
        let wrap_cols = widths.len();
        let mut xs: Vec<u16> = Vec::new();
        let mut x = area.x + 3;
        for w in &widths {
            xs.push(x);
            x += *w as u16 + 2;
        }
        let value_x = x;
        let head_style = theme.secondary().bg(bg);
        for (col, w) in widths.iter().enumerate() {
            // Clip to the render area as well as the column width: in a
            // shared buffer, `set_string` would otherwise paint into the
            // neighbouring widget when a column starts near the edge.
            let remaining = area.right().saturating_sub(xs[col]) as usize;
            if remaining == 0 {
                continue;
            }
            let clipped = text::truncate(&self.headings[col], (*w).min(remaining));
            buf.set_string(xs[col], area.y, &clipped, head_style);
        }
        let value_heading = self.headings.last().cloned().unwrap_or_default();
        let remaining = (area.right().saturating_sub(value_x)) as usize;
        let clipped = text::truncate(&value_heading, value_w.min(remaining));
        buf.set_string(value_x, area.y, &clipped, head_style);

        enum Row {
            Header(String),
            Entry(usize, Vec<Vec<String>>),
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut last_group: Option<&str> = None;
        for (index, entry) in self.rows.iter().enumerate() {
            if last_group != Some(entry.group.as_str()) {
                rows.push(Row::Header(entry.group.clone()));
                last_group = Some(entry.group.as_str());
            }
            let lines: Vec<Vec<String>> = (0..wrap_cols)
                .map(|col| {
                    let raw = entry.cells.get(col).map_or("", String::as_str);
                    let mut v = text::wrap(raw, widths[col]);
                    if v.is_empty() {
                        v.push(String::new());
                    }
                    v
                })
                .collect();
            rows.push(Row::Entry(index, lines));
        }
        let heights: Vec<usize> = rows
            .iter()
            .map(|r| match r {
                Row::Header(_) => 1,
                Row::Entry(_, lines) => lines.iter().map(Vec::len).max().unwrap_or(1).max(1),
            })
            .collect();
        let starts: Vec<usize> = heights
            .iter()
            .scan(0usize, |acc, h| {
                let s = *acc;
                *acc += h;
                Some(s)
            })
            .collect();
        let total_lines: usize = heights.iter().sum();
        let viewport = area.height.saturating_sub(1) as usize;
        let body = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );
        self.scroll.set_content(total_lines);
        self.scroll.set_viewport(viewport);
        // Reveal again when the cursor moves OR the layout changes under
        // it (viewport resize, narrower columns wrapping rows taller):
        // the selected span is recomputed from `starts`/`heights`, so a
        // layout fingerprint must invalidate the cached reveal, otherwise
        // a shrink can leave the selection below the retained offset.
        let mut layout_hash: u64 = 0xcbf2_9ce4_8422_2325;
        for w in &widths {
            layout_hash = (layout_hash ^ *w as u64).wrapping_mul(0x100_0000_01b3);
        }
        for h in &heights {
            layout_hash = (layout_hash ^ *h as u64).wrapping_mul(0x100_0000_01b3);
        }
        let reveal_key = (self.cursor, viewport, layout_hash);
        if viewport > 0 && self.revealed_key != Some(reveal_key) {
            if let Some(pos) = rows
                .iter()
                .position(|r| matches!(r, Row::Entry(i, _) if *i == self.cursor))
            {
                self.scroll.reveal_span(starts[pos], heights[pos]);
            }
            self.revealed_key = Some(reveal_key);
        }
        self.page_len = if viewport == 0 {
            0
        } else {
            let offset = self.scroll.offset;
            rows.iter()
                .enumerate()
                .filter(|(pos, r)| {
                    matches!(r, Row::Entry(..))
                        && starts[*pos] < offset + viewport
                        && starts[*pos] + heights[*pos] > offset
                })
                .count()
                .max(1)
        };
        ctx.control(self.id, body, false);
        ctx.scrollable(self.id, body);
        let focused = ctx.interaction.focused(self.id);
        let offset = self.scroll.offset;
        for (pos, row) in rows.iter().enumerate() {
            let start = starts[pos];
            let height = heights[pos];
            let end = start + height;
            if end <= offset {
                continue;
            }
            if start >= offset + viewport.max(1) {
                break;
            }
            let skip = offset.saturating_sub(start);
            let y = body.y + (start.max(offset) - offset) as u16;
            match row {
                Row::Header(provider) => {
                    if skip == 0 && y < body.bottom() {
                        let clipped = text::truncate(
                            provider,
                            (area
                                .right()
                                .saturating_sub(xs.first().copied().unwrap_or(area.x)))
                                as usize,
                        );
                        buf.set_string(
                            xs.first().copied().unwrap_or(area.x),
                            y,
                            &clipped,
                            head_style,
                        );
                    }
                }
                Row::Entry(index, lines) => {
                    let entry = &self.rows[*index];
                    let visible_h = (end.min(offset + viewport) - start.max(offset)) as u16;
                    let row_rect = Rect::new(area.x, y, area.width, visible_h);
                    let rid = self
                        .id
                        .part(PartRef::item(Part::ROW, ItemKey::index(*index)));
                    let mut state = ctx.child_state(self.id, rid, *index == self.cursor);
                    state.selected = *index == self.cursor;
                    state.focused = focused && *index == self.cursor;
                    let style = theme.row(state, bg);
                    for line_no in 0..visible_h {
                        let ly = y + line_no;
                        if ly >= body.bottom() {
                            break;
                        }
                        buf.set_style(Rect::new(area.x, ly, area.width, 1), style);
                    }
                    // The gutter marks the first *visible* line, so a
                    // partially scrolled-off selected row (skip > 0)
                    // still shows the single focus indicator.
                    if state.focused && y < body.bottom() {
                        buf.set_string(
                            area.x + 1,
                            y,
                            theme.gutter_symbol(state),
                            theme.gutter(state, bg, false),
                        );
                    }
                    for (col, col_lines) in lines.iter().enumerate() {
                        for (line_no, line) in col_lines.iter().enumerate().skip(skip) {
                            let ly = y + (line_no - skip) as u16;
                            if ly >= body.bottom() {
                                break;
                            }
                            let remaining = area.right().saturating_sub(xs[col]) as usize;
                            if remaining == 0 {
                                break;
                            }
                            let clipped = text::truncate(line, remaining);
                            buf.set_string(xs[col], ly, &clipped, style);
                        }
                    }
                    if skip == 0 && y < body.bottom() {
                        let avail = (area.right().saturating_sub(value_x) as usize).min(value_w);
                        let value = text::truncate(&entry.value, avail);
                        let row_bg = style.bg.unwrap_or(bg);
                        let value_style = Style::new()
                            .fg(theme.tone_on(entry.value_tone, row_bg))
                            .bg(row_bg);
                        buf.set_string(value_x, y, &value, value_style);
                    }
                    ctx.register_part(
                        self.id,
                        PartRef::item(Part::ROW, ItemKey::index(*index)),
                        row_rect,
                    );
                }
            }
        }
    }
}

impl Scrollable for GroupedTable {
    fn pane(&mut self) -> &mut ScrollPane {
        &mut self.scroll
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;
    use ratatui::layout::Position;
    use termrock_core::focus::FocusRing;
    use termrock_core::hit::{Axis, HitRegistry};
    use termrock_runtime::ctx::Interaction;
    use termrock_theme::{ColorLevel, Theme};

    fn render(table: &mut GroupedTable, area: Rect) -> (Buffer, HitRegistry, Theme) {
        let theme = Theme::for_level(ColorLevel::TrueColor);
        let mut buf = Buffer::empty(area);
        let mut hits = HitRegistry::default();
        let mut ring = FocusRing::default();
        {
            let mut ctx = RenderCtx::new(&theme, Interaction::default(), &mut hits, &mut ring);
            let bg = theme.canvas;
            table.render(area, &mut buf, &mut ctx, bg);
        }
        (buf, hits, theme)
    }

    fn render_focused(table: &mut GroupedTable, area: Rect) -> (Buffer, HitRegistry, Theme) {
        let theme = Theme::for_level(ColorLevel::TrueColor);
        let mut buf = Buffer::empty(area);
        let mut hits = HitRegistry::default();
        let mut ring = FocusRing::default();
        {
            let interaction = Interaction {
                focus: Some(table.id),
                ..Default::default()
            };
            let mut ctx = RenderCtx::new(&theme, interaction, &mut hits, &mut ring);
            let bg = theme.canvas;
            table.render(area, &mut buf, &mut ctx, bg);
        }
        (buf, hits, theme)
    }

    fn text(buf: &Buffer, y: u16) -> String {
        (0..buf.area().width)
            .map(|x| buf[(x, y)].symbol().to_owned())
            .collect()
    }

    fn table(rows: Vec<GroupedRow>) -> GroupedTable {
        let mut t = GroupedTable::new(
            WidgetId::of("grouped_table.test"),
            vec!["Account".into(), "Reading".into(), "Value".into()],
        );
        t.set_rows(rows);
        t
    }

    #[test]
    fn partially_visible_wrapped_row_is_clipped_before_offset() {
        // Provider header (1) + two 3-line entries in a 4-line viewport:
        // selecting the second entry scrolls to offset 3, leaving the
        // first entry starting at 1 partially visible. It must clip, not
        // underflow (debug panic on broken code).
        let mut t = table(vec![
            GroupedRow::new(
                "P",
                vec!["aa bb cc dd ee ff gg hh".into(), "r".into()],
                "1",
                Tone::Normal,
            ),
            GroupedRow::new(
                "P",
                vec!["gg hh ii jj kk ll mm nn".into(), "r".into()],
                "2",
                Tone::Normal,
            ),
        ]);
        t.cursor = 1;
        let area = Rect::new(0, 0, 24, 5);
        let (buf, _, _) = render(&mut t, area);
        assert_eq!(t.scroll.offset, 3, "scroll inside first wrapped entry");
        // Only the first entry's last wrapped line shows at the body top.
        let top = text(&buf, 1);
        assert!(!top.contains("aa"), "clipped lines must not draw: {top:?}");
        let all: String = (0..5).map(|y| text(&buf, y)).collect::<Vec<_>>().join("\n");
        assert!(all.contains("mm"), "second entry visible:\n{all}");
    }

    #[test]
    fn headings_are_included_in_minimum_column_widths() {
        let mut t = table(vec![GroupedRow::new(
            "P",
            vec!["Work".into(), "Session".into()],
            "9%",
            Tone::Normal,
        )]);
        let (buf, _, _) = render(&mut t, Rect::new(0, 0, 60, 4));
        let head = text(&buf, 0);
        assert!(head.contains("Account"), "heading intact: {head:?}");
        assert!(head.contains("Reading"), "heading intact: {head:?}");
        assert!(
            !head.contains("AccounReading"),
            "headings must not overlap: {head:?}"
        );
    }

    #[test]
    fn value_is_clipped_to_available_table_width() {
        let long = "12345678901234567890123456789012";
        let mut t = table(vec![GroupedRow::new(
            "P",
            vec!["aaaaaaaaaaaaaaaaaaaa".into(), "bbbbbbbbbb".into()],
            long,
            Tone::Normal,
        )]);
        let (buf, _, _) = render(&mut t, Rect::new(0, 0, 40, 4));
        for y in 0..4 {
            assert!(text(&buf, y).chars().count() <= 40);
        }
        let all: String = (0..4).map(|y| text(&buf, y)).collect::<Vec<_>>().join("\n");
        assert!(
            !all.contains(long),
            "full 32-cell value must be clipped:\n{all}"
        );
    }

    #[test]
    fn selected_value_uses_contrast_corrected_tone() {
        let mut t = table(vec![GroupedRow::new(
            "P",
            vec!["Work".into(), "Session".into()],
            "99%",
            Tone::Error,
        )]);
        t.cursor = 0;
        let (buf, _, theme) = render(&mut t, Rect::new(0, 0, 60, 4));
        // Find the value cell on the entry row (y=2: heading 0, group 1).
        let mut found = None;
        for x in 0..60 {
            if buf[(x, 2)].symbol() == "9" {
                found = Some(buf[(x, 2)].fg);
                break;
            }
        }
        let fg = found.expect("value drawn");
        let row_bg = buf[(0, 2)].bg;
        assert_eq!(fg, theme.tone_on(Tone::Error, row_bg));
    }

    #[test]
    fn shrinking_the_viewport_reveals_the_selected_row_again() {
        // Ten one-line entries, cursor 4: fully visible at height 12 with
        // offset 0. Shrinking to height 4 keeps the cursor index, so only
        // a layout-aware reveal cache moves the offset to show it again.
        let rows: Vec<_> = (0..10)
            .map(|i| {
                GroupedRow::new(
                    "P",
                    vec![format!("acct{i}"), "Session".into()],
                    "1%",
                    Tone::Normal,
                )
            })
            .collect();
        let mut t = table(rows);
        t.cursor = 4;
        let (_, _, _) = render(&mut t, Rect::new(0, 0, 40, 12));
        assert_eq!(t.scroll.offset, 0);
        let (buf, _, _) = render(&mut t, Rect::new(0, 0, 40, 4));
        // Selected entry starts at line 5 (group header + 4 entries) and
        // must land inside the 3-line viewport.
        assert!(
            t.scroll.offset <= 5 && 5 < t.scroll.offset + 3,
            "selection re-revealed after shrink, offset={}",
            t.scroll.offset
        );
        let all: String = (0..4).map(|y| text(&buf, y)).collect::<Vec<_>>().join("\n");
        assert!(all.contains("acct4"), "selected row drawn:\n{all}");
    }

    #[test]
    fn narrower_columns_rewrap_and_reveal_the_selected_row_again() {
        // Long account cells wrap taller when columns narrow, pushing the
        // selected entry below the retained offset without any cursor or
        // row change; the wrapping fingerprint must re-trigger reveal.
        let rows: Vec<_> = (0..6)
            .map(|i| {
                GroupedRow::new(
                    "P",
                    vec![
                        format!("account number {i} with several words"),
                        "Session".into(),
                    ],
                    "1%",
                    Tone::Normal,
                )
            })
            .collect();
        let mut t = table(rows);
        t.cursor = 5;
        let (_, _, _) = render(&mut t, Rect::new(0, 0, 80, 8));
        let wide_offset = t.scroll.offset;
        let (buf, _, _) = render(&mut t, Rect::new(0, 0, 30, 8));
        assert!(
            t.scroll.offset != wide_offset || t.scroll.offset > 0,
            "narrower layout must re-reveal, offset={}",
            t.scroll.offset
        );
        let all: String = (0..8).map(|y| text(&buf, y)).collect::<Vec<_>>().join("\n");
        assert!(all.contains("5 with several"), "selected row drawn:\n{all}");
    }

    #[test]
    fn page_len_counts_the_entries_in_the_viewport() {
        let rows: Vec<_> = (0..10)
            .map(|i| {
                GroupedRow::new(
                    "P",
                    vec![format!("acct{i}"), "Session".into()],
                    "1%",
                    Tone::Normal,
                )
            })
            .collect();
        let mut t = table(rows);
        // Height 6: heading + 5 body lines = group header + 4 entries.
        let (_, _, _) = render(&mut t, Rect::new(0, 0, 40, 6));
        assert_eq!(t.page_len, 4);
    }

    #[test]
    fn narrow_area_columns_fit_within_the_render_area() {
        let mut t = table(vec![GroupedRow::new(
            "P",
            vec!["alpha beta".into(), "gamma delta".into()],
            "9%",
            Tone::Normal,
        )]);
        // Width 10 is the review example: the old four-cell floor gave
        // widths [4, 4], starting the second column at x=9 and painting
        // through x=12.
        let (widths, value_w) = t.layout(7);
        let gaps = 2 * widths.len().saturating_sub(1);
        assert!(
            widths.iter().sum::<usize>() + gaps + 2 + value_w <= 7,
            "columns must fit total=7: widths={widths:?} value_w={value_w}"
        );
        // Render into a wider shared buffer and prove nothing is painted
        // at or beyond the sub-area's right edge (x=10).
        let theme = Theme::for_level(ColorLevel::TrueColor);
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 4));
        let mut hits = HitRegistry::default();
        let mut ring = FocusRing::default();
        {
            let mut ctx = RenderCtx::new(&theme, Interaction::default(), &mut hits, &mut ring);
            t.render(Rect::new(0, 0, 10, 4), &mut buf, &mut ctx, theme.canvas);
        }
        for y in 0..4 {
            for x in 10..20 {
                assert_eq!(
                    buf[(x, y)].symbol(),
                    " ",
                    "paint outside render area at ({x},{y})"
                );
            }
        }
    }

    #[test]
    fn gutter_stays_on_partially_visible_selected_row() {
        let mut t = table(vec![GroupedRow::new(
            "P",
            vec![
                "one two three four five six seven eight nine ten eleven twelve".into(),
                "r".into(),
            ],
            "1",
            Tone::Normal,
        )]);
        t.cursor = 0;
        let area = Rect::new(0, 0, 24, 4);
        let (buf, _, _) = render_focused(&mut t, area);
        let gutters = |b: &Buffer| {
            (0..area.height)
                .filter(|y| b[(1, *y)].symbol() == "▎")
                .count()
        };
        assert_eq!(gutters(&buf), 1, "focused row shows one gutter");
        // Wheel-scroll past the entry's first line (entry starts at
        // line 1, after the group header): skip > 0 but the row remains
        // visible, so the gutter must move to its first visible line,
        // not disappear.
        t.scroll.offset = 2;
        let offset = t.scroll.offset;
        let (buf, _, _) = render_focused(&mut t, area);
        assert_eq!(t.scroll.offset, offset, "manual scroll retained");
        assert_eq!(
            gutters(&buf),
            1,
            "partially visible selected row keeps exactly one gutter:\n{}",
            (0..4).map(|y| text(&buf, y)).collect::<Vec<_>>().join("\n")
        );
    }

    #[test]
    fn wheel_moves_the_same_scroll_the_renderer_reads() {
        let rows: Vec<_> = (0..10)
            .map(|i| {
                GroupedRow::new(
                    "P",
                    vec![format!("acct{i}"), "Session".into()],
                    "1%",
                    Tone::Normal,
                )
            })
            .collect();
        let mut t = table(rows);
        let area = Rect::new(0, 0, 40, 5);
        let (_, hits, _) = render(&mut t, area);
        assert_eq!(t.scroll.offset, 0);
        let ev = PointerEvent::wheel_on(
            &hits,
            t.id,
            Axis::Vertical,
            3,
            Position::new(5, 2),
            KeyModifiers::NONE,
        );
        let _ = t.pointer(&ev);
        assert!(t.scroll.offset > 0, "wheel must move rendered scroll");
        let (buf, _, _) = render(&mut t, area);
        let all: String = (0..5).map(|y| text(&buf, y)).collect::<Vec<_>>().join("\n");
        assert!(!all.contains("acct0"), "first row scrolled off:\n{all}");
    }
}

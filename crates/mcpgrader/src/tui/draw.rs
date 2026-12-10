//! Drawing the interactive view with ratatui.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, HighlightSpacing, List, ListItem, Paragraph};
use unicode_width::UnicodeWidthChar;

use super::model::{Kind, RowsView, Seg, Tone, Tree};
use crate::render::Glyphs;

/// Columns taken by the selection marker in front of every row.
const MARKER_WIDTH: usize = 2;
/// Share of the screen height the header may take, in percent.
const HEADER_PERCENT: u16 = 55;

const HELP: &[(&str, &str)] = &[
    ("Up / Down, k / j", "move"),
    ("Enter, Space", "expand or collapse"),
    ("Right, l", "expand, or go to the first child"),
    ("Left, h", "collapse, or go to the parent"),
    ("e", "expand all"),
    ("c", "collapse all"),
    ("f", "filter (errors and warnings, or failures)"),
    ("s", "save a report card PNG in the current directory"),
    ("/", "search (Enter keeps it, Esc clears it)"),
    ("PgUp, PgDn, Home, End", "jump"),
    ("?", "this help"),
    ("q, Esc, Ctrl-C", "quit"),
];

/// Added to the help while mouse capture is on.
const HELP_MOUSE: &[(&str, &str)] = &[
    ("Click", "select a row and expand or collapse it"),
    ("Wheel", "move the selection by 3 rows"),
];
const HELP_MOUSE_NOTES: &[&str] = &[
    "Shift-drag selects text (Option-drag in macOS Terminal and iTerm2).",
    "--no-mouse turns mouse capture off.",
];

/// The key line, longest first. The first that fits is drawn.
const HINTS: &[&str] = &[
    "↑↓ move  Enter/Space toggle  ←→ collapse/expand  e/c all  f filter  / search  s save  ? help  q quit",
    "↑↓ move  Enter/Space toggle  e/c all  f filter  / search  s save  ? help  q quit",
    "Enter/Space toggle  f filter  / search  ? help  q quit",
    "Enter/Space toggle  ? help  q quit",
];

fn style(tone: Tone) -> Style {
    match tone {
        Tone::Plain => Style::new(),
        Tone::Bold => Style::new().add_modifier(Modifier::BOLD),
        Tone::Dim => Style::new().add_modifier(Modifier::DIM),
        Tone::Good => Style::new().fg(Color::Green),
        Tone::Warn => Style::new().fg(Color::Yellow),
        Tone::Bad => Style::new().fg(Color::Red),
        Tone::BadBold => Style::new().fg(Color::Red).add_modifier(Modifier::BOLD),
        Tone::Info => Style::new().fg(Color::Cyan),
    }
}

fn width_of(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// `segs` as one line of at most `width` columns, ending in `…` when cut.
fn fit(segs: &[Seg], width: usize) -> Vec<Span<'static>> {
    let total: usize = segs.iter().map(|seg| width_of(&seg.text)).sum();
    let mut left = if total <= width {
        width
    } else {
        width.saturating_sub(1)
    };
    let mut spans = Vec::new();
    for seg in segs {
        let mut text = String::new();
        for c in seg.text.chars() {
            let w = c.width().unwrap_or(0);
            if w > left {
                break;
            }
            left -= w;
            text.push(c);
        }
        let cut = text.chars().count() < seg.text.chars().count();
        spans.push(Span::styled(text, style(seg.tone)));
        if cut {
            if total > width {
                spans.push(Span::styled("…", style(Tone::Dim)));
            }
            break;
        }
    }
    spans
}

/// `text` broken into lines of at most `width` columns, at spaces where it can.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let mut word = word.to_string();
        while width_of(&word) > width {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let mut head = String::new();
            let mut used = 0;
            for c in word.chars() {
                let w = c.width().unwrap_or(0);
                if used + w > width {
                    break;
                }
                used += w;
                head.push(c);
            }
            word = word[head.len()..].to_string();
            lines.push(head);
        }
        let joined = if line.is_empty() { 0 } else { 1 };
        if !line.is_empty() && width_of(&line) + joined + width_of(&word) > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

fn row_item(tree: &Tree, index: usize, width: usize) -> ListItem<'static> {
    let node = tree.node(index);
    let indent = "  ".repeat(node.depth);
    let mut lines: Vec<Line> = Vec::new();
    if !node.segs.is_empty() {
        let unicode = tree.glyphs.full == Glyphs::UNICODE.full;
        let marker = match (tree.has_children(index), tree.is_expanded(index), unicode) {
            (false, _, _) => "  ",
            (true, true, true) => "▾ ",
            (true, false, true) => "▸ ",
            (true, true, false) => "v ",
            (true, false, false) => "+ ",
        };
        let mut segs = vec![Seg::new(format!("{indent}{marker}"), Tone::Plain)];
        for (i, seg) in node.segs.iter().enumerate() {
            let mut seg = seg.clone();
            if matches!(node.kind, Kind::Server { .. }) && i == 2 {
                let pad = tree.name_width.saturating_sub(width_of(&seg.text));
                seg.text.push_str(&" ".repeat(pad));
            }
            segs.push(seg);
        }
        lines.push(Line::from(fit(&segs, width)));
    }
    let body_indent = format!("{indent}    ");
    let room = width.saturating_sub(body_indent.chars().count());
    for seg in &node.body {
        for part in wrap(&seg.text, room) {
            lines.push(Line::from(vec![
                Span::raw(body_indent.clone()),
                Span::styled(part, style(seg.tone)),
            ]));
        }
    }
    ListItem::new(lines)
}

fn header_lines(header: &[Vec<Seg>], width: usize) -> Vec<Line<'static>> {
    header
        .iter()
        .map(|segs| Line::from(fit(segs, width)))
        .collect()
}

fn footer(tree: &Tree, extra: &str, width: usize) -> Line<'static> {
    if tree.typing {
        return Line::from(vec![
            Span::styled("/", style(Tone::Bold)),
            Span::raw(tree.search.clone()),
            Span::styled("█", style(Tone::Dim)),
            Span::styled("   Enter keep  Esc clear", style(Tone::Dim)),
        ]);
    }
    if let Some(notice) = &tree.notice {
        return Line::from(fit(std::slice::from_ref(&notice.seg), width));
    }
    let mut tags = Vec::new();
    if tree.filter_on {
        tags.push(Span::styled(
            format!("   [filter: {}]", tree.filter_kind.label()),
            style(Tone::Warn),
        ));
    }
    if tree.searching() {
        tags.push(Span::styled(
            format!("   [search: {}]", tree.search),
            style(Tone::Warn),
        ));
    }
    if !extra.is_empty() {
        tags.push(Span::styled(format!("   {extra}"), style(Tone::Dim)));
    }
    let tags_width: usize = tags.iter().map(Span::width).sum();
    let room = width.saturating_sub(tags_width);
    let hint = HINTS
        .iter()
        .find(|hint| width_of(hint) <= room)
        .unwrap_or(&HINTS[HINTS.len() - 1]);
    let mut spans = vec![Span::styled(*hint, style(Tone::Dim))];
    spans.extend(tags);
    Line::from(spans)
}

fn help_overlay(frame: &mut Frame, area: Rect, mouse: bool) {
    let mut lines = vec![
        Line::from(Span::styled("Keys", style(Tone::Bold))),
        Line::raw(""),
    ];
    let mouse_rows = if mouse { HELP_MOUSE } else { &[] };
    let key_width = HELP
        .iter()
        .chain(mouse_rows)
        .map(|(key, _)| key.len())
        .max()
        .unwrap_or(0);
    for (key, action) in HELP.iter().chain(mouse_rows) {
        lines.push(Line::from(vec![
            Span::styled(format!("{key:<key_width$}"), style(Tone::Bold)),
            Span::raw(format!("  {action}")),
        ]));
    }
    lines.push(Line::raw(""));
    if mouse {
        for note in HELP_MOUSE_NOTES {
            lines.push(Line::from(Span::styled(*note, style(Tone::Dim))));
        }
        lines.push(Line::raw(""));
    }
    lines.push(Line::from(Span::styled(
        "Press any key to close.",
        style(Tone::Dim),
    )));
    let wanted_width = lines
        .iter()
        .map(Line::width)
        .max()
        .unwrap_or(0)
        .saturating_add(4);
    let width = u16::try_from(wanted_width)
        .unwrap_or(u16::MAX)
        .min(area.width);
    let height = u16::try_from(lines.len() + 2)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let popup = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" Help ")),
        popup,
    );
}

/// What a screen shows above and around its tree.
pub struct Screen<'a> {
    /// Lines above the tree.
    pub header: &'a [Vec<Seg>],
    /// Title of the tree pane.
    pub title: &'a str,
    /// Shown when no row is on screen.
    pub empty: &'a str,
    /// Extra text at the end of the key line.
    pub status: &'a str,
}

/// Where the screen puts its header, tree pane and key line.
struct Panes {
    header: Rect,
    body: Rect,
    keys: Rect,
}

fn panes(area: Rect, header_len: usize) -> Panes {
    let header_height = u16::try_from(header_len).unwrap_or(u16::MAX).min(
        u16::try_from(u32::from(area.height) * u32::from(HEADER_PERCENT) / 100).unwrap_or(u16::MAX),
    );
    let [header, body, keys] = Layout::vertical([
        Constraint::Length(header_height),
        Constraint::Min(2),
        Constraint::Length(1),
    ])
    .areas(area);
    Panes { header, body, keys }
}

/// The tree pane: a top border carrying the title.
fn body_block(title: &str) -> Block<'static> {
    Block::new()
        .borders(Borders::TOP)
        .title(format!(" {title} "))
        .border_style(style(Tone::Dim))
}

/// Draw the header, the tree, the key line and, when asked for, the help. The
/// area and heights the rows were drawn in are kept on the tree for mouse clicks.
pub fn render(frame: &mut Frame, screen: &Screen, tree: &mut Tree) {
    let area = frame.area();
    let Panes { header, body, keys } = panes(area, screen.header.len());
    let width = usize::from(area.width);
    frame.render_widget(Paragraph::new(header_lines(screen.header, width)), header);

    let block = body_block(screen.title);
    let inner = block.inner(body);
    let rows = tree.visible();
    if rows.is_empty() {
        tree.rows = RowsView::default();
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", screen.empty),
                style(Tone::Dim),
            )))
            .block(block),
            body,
        );
    } else {
        let room = usize::from(inner.width).saturating_sub(MARKER_WIDTH);
        let items: Vec<ListItem> = rows.iter().map(|&row| row_item(tree, row, room)).collect();
        tree.rows = RowsView {
            area: inner,
            heights: items.iter().map(ListItem::height).collect(),
        };
        let selected = tree.selected();
        tree.list_state.select(selected);
        let list = List::new(items)
            .block(block)
            .highlight_symbol("> ")
            .highlight_spacing(HighlightSpacing::Always)
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
        frame.render_stateful_widget(list, body, &mut tree.list_state);
    }
    frame.render_widget(Paragraph::new(footer(tree, screen.status, width)), keys);
    if tree.help {
        help_overlay(frame, area, tree.mouse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_breaks_at_spaces_and_cuts_long_words() {
        assert_eq!(wrap("aaa bbb ccc", 7), vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap("abcdefghijkl", 8), vec!["abcdefgh", "ijkl"]);
        assert_eq!(wrap("", 8), vec![""]);
    }

    #[test]
    fn a_long_row_is_cut_with_an_ellipsis() {
        let spans = fit(&[Seg::new("abcdefghij", Tone::Plain)], 6);
        let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
        assert_eq!(text, "abcde…");
    }
}

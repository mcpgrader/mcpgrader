//! The collapsible tree behind the interactive view, and its key handling.
//!
//! A [`Tree`] is a flat list of nodes in depth-first order. A single-server view
//! has categories at depth 0, then rules, then findings. A scan view has the
//! servers at depth 0 and the same tree one level down. Every string that comes
//! from a server is cleaned and cut here, when the node is built.

use std::time::{Duration, Instant};

use mcpgrader_core::{Era, Finding, Severity, clean, excerpt, redact_text};
use mcpgrader_probe::DETAIL_CHARS;
use mcpgrader_report::{Bucket, Report};
use ratatui::crossterm::event::{
    Event as Input, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use ratatui::widgets::ListState;
use serde_json::Value;

use crate::batch::{NAME_WIDTH, Status, row_text, truncate};
use crate::render::{Glyphs, count_noun, group_by_rule, id_label, rule_cost};

/// Characters of a tool name in a finding row.
const TOOL_CHARS: usize = 60;
/// Characters of a finding message or fix.
const MESSAGE_CHARS: usize = 240;
/// Tools named on a finding that is about several.
const NAMED_TOOLS: usize = 3;
/// Rows a page key moves.
const PAGE: usize = 10;
/// Rows a turn of the mouse wheel moves.
const WHEEL: usize = 3;

/// How long a message about a saved card stays in the key line.
const NOTICE_FOR: Duration = Duration::from_secs(4);

/// How a piece of text is styled. Mapped to colours when drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Bold,
    Dim,
    Good,
    Warn,
    Bad,
    BadBold,
    Info,
}

impl Tone {
    /// Green from 90, yellow from 70, red below: the colours of the score bars.
    pub fn of_score(score: u32) -> Self {
        match score {
            90.. => Self::Good,
            70..=89 => Self::Warn,
            _ => Self::Bad,
        }
    }

    pub(super) fn of_severity(severity: Severity) -> Self {
        match severity {
            Severity::Error => Self::Bad,
            Severity::Warn => Self::Warn,
            Severity::Info => Self::Info,
        }
    }
}

/// A run of text in one tone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seg {
    pub text: String,
    pub tone: Tone,
}

impl Seg {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// A message that replaces the key line for a few seconds.
#[derive(Debug, Clone)]
pub struct Notice {
    pub seg: Seg,
    until: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A server of a scan; `failed` is whether its row is a failure.
    Server {
        failed: bool,
    },
    Category,
    Rule,
    Finding,
    /// A probed command of a CLI report, listed with its cost. Never filtered in.
    Command,
    /// Error text or a note. Only its body lines are shown.
    Detail,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub depth: usize,
    pub kind: Kind,
    /// The row itself.
    pub segs: Vec<Seg>,
    /// Lines under the row, wrapped when drawn.
    pub body: Vec<Seg>,
    /// The worst severity of a rule or finding, for the filter and its colour.
    pub severity: Option<Severity>,
    /// Lower case text the search looks in.
    pub(super) search: String,
}

impl Node {
    pub(super) fn new(depth: usize, kind: Kind, segs: Vec<Seg>, body: Vec<Seg>) -> Self {
        let search = segs
            .iter()
            .chain(&body)
            .map(|seg| seg.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        Self {
            depth,
            kind,
            segs,
            body,
            severity: None,
            search,
        }
    }
}

/// What `f` narrows the tree to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// Rules and findings that are errors or warnings.
    ErrorsAndWarnings,
    /// Servers that failed.
    Failures,
}

impl FilterKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ErrorsAndWarnings => "errors+warnings",
            Self::Failures => "failures",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// The input may have changed what is drawn.
    Continue,
    /// The input was ignored: nothing to redraw.
    Idle,
    Quit,
}

/// Where the last frame drew the rows, so a click can be mapped back to one.
#[derive(Debug, Clone, Default)]
pub struct RowsView {
    /// The area the list items were drawn in: inside the pane's border and title.
    pub area: Rect,
    /// Lines of each row on screen, in order. A row with a body takes several.
    pub heights: Vec<usize>,
}

pub struct Tree {
    nodes: Vec<Node>,
    expanded: Vec<bool>,
    /// Index into `nodes` of the selected row.
    cursor: usize,
    pub filter_kind: FilterKind,
    pub filter_on: bool,
    pub search: String,
    /// Whether keys are being typed into the search.
    pub typing: bool,
    pub help: bool,
    pub list_state: ListState,
    pub rows: RowsView,
    /// Whether mouse capture is on, for the help.
    pub mouse: bool,
    /// Width the server names of a scan are padded to.
    pub name_width: usize,
    pub glyphs: Glyphs,
    /// `s` was pressed and the view has not saved a card for it yet.
    save_requested: bool,
    pub notice: Option<Notice>,
}

impl Tree {
    pub fn new(filter_kind: FilterKind, glyphs: Glyphs) -> Self {
        Self {
            nodes: Vec::new(),
            expanded: Vec::new(),
            cursor: 0,
            filter_kind,
            filter_on: false,
            search: String::new(),
            typing: false,
            help: false,
            list_state: ListState::default(),
            rows: RowsView::default(),
            mouse: true,
            name_width: 0,
            glyphs,
            save_requested: false,
            notice: None,
        }
    }

    /// The tree of one server: its categories, collapsed.
    pub fn for_report(report: &Report, glyphs: Glyphs) -> Self {
        let mut tree = Self::new(FilterKind::ErrorsAndWarnings, glyphs);
        tree.extend(category_nodes(report, 0, glyphs));
        tree
    }

    pub(super) fn extend(&mut self, nodes: Vec<Node>) {
        self.expanded.extend(nodes.iter().map(|_| false));
        self.nodes.extend(nodes);
    }

    /// Add a server of a scan with the nodes below it. Returns the index of its row.
    pub fn push_server(&mut self, server: Vec<Node>) -> usize {
        let index = self.nodes.len();
        if let Some(node) = server.first() {
            let name = node.segs.get(2).map_or(0, |seg| seg.text.chars().count());
            self.name_width = self.name_width.max(name);
        }
        self.extend(server);
        index
    }

    /// The index of the top-level row the selection is on or under, such as the server of a scan.
    pub fn selected_root(&mut self) -> Option<usize> {
        self.selected()?;
        Some(self.root_of(self.cursor))
    }

    /// Whether `s` was pressed since the last call. The view saves the card, then calls
    /// [`Tree::notify`] with the outcome.
    pub fn take_save_request(&mut self) -> bool {
        std::mem::take(&mut self.save_requested)
    }

    /// Show `seg` in place of the key line for a few seconds.
    pub fn notify(&mut self, seg: Seg) {
        self.notify_until(seg, Instant::now() + NOTICE_FOR);
    }

    fn notify_until(&mut self, seg: Seg, until: Instant) {
        self.notice = Some(Notice { seg, until });
    }

    /// Drop the message once its time is up. Returns whether the screen has to be drawn again.
    pub fn expire_notice(&mut self, now: Instant) -> bool {
        match &self.notice {
            Some(notice) if now >= notice.until => {
                self.notice = None;
                true
            }
            _ => false,
        }
    }

    pub fn node(&self, index: usize) -> &Node {
        &self.nodes[index]
    }

    pub fn is_expanded(&self, index: usize) -> bool {
        self.expanded[index]
    }

    pub fn has_children(&self, index: usize) -> bool {
        match (
            self.nodes.get(index),
            self.nodes.get(index.saturating_add(1)),
        ) {
            (Some(node), Some(next)) => next.depth > node.depth,
            _ => false,
        }
    }

    fn parent(&self, index: usize) -> Option<usize> {
        let depth = self.nodes.get(index)?.depth;
        (0..index)
            .rev()
            .find(|&candidate| self.nodes[candidate].depth < depth)
    }

    fn root_of(&self, index: usize) -> usize {
        let mut at = index;
        while let Some(parent) = self.parent(at) {
            at = parent;
        }
        at
    }

    pub fn searching(&self) -> bool {
        !self.search.is_empty()
    }

    /// The nodes that pass the filter and the search, or have a descendant that does.
    fn kept(&self) -> Vec<bool> {
        let query = self.search.to_lowercase();
        let mut passes_filter = vec![true; self.nodes.len()];
        let mut parents: Vec<Option<usize>> = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<usize> = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            while stack
                .last()
                .is_some_and(|&top| self.nodes[top].depth >= node.depth)
            {
                stack.pop();
            }
            parents.push(stack.last().copied());
            stack.push(i);
            if self.filter_on {
                passes_filter[i] = match (self.filter_kind, node.kind) {
                    (FilterKind::ErrorsAndWarnings, Kind::Rule | Kind::Finding) => {
                        matches!(node.severity, Some(Severity::Error | Severity::Warn))
                    }
                    (FilterKind::ErrorsAndWarnings, _) => false,
                    (FilterKind::Failures, Kind::Server { failed }) => failed,
                    (FilterKind::Failures, _) => parents[i].is_some_and(|p| passes_filter[p]),
                };
            }
        }
        let mut kept: Vec<bool> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| passes_filter[i] && (query.is_empty() || node.search.contains(&query)))
            .collect();
        for i in (0..kept.len()).rev() {
            if kept[i]
                && let Some(parent) = parents[i]
            {
                kept[parent] = true;
            }
        }
        kept
    }

    /// The rows on screen, as indexes into the nodes.
    pub fn visible(&self) -> Vec<usize> {
        let kept = self.kept();
        let searching = self.searching();
        let mut rows = Vec::new();
        let mut hide_deeper_than: Option<usize> = None;
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(depth) = hide_deeper_than {
                if node.depth > depth {
                    continue;
                }
                hide_deeper_than = None;
            }
            if !kept[i] {
                continue;
            }
            rows.push(i);
            if !self.expanded[i] && !searching && self.has_children(i) {
                hide_deeper_than = Some(node.depth);
            }
        }
        rows
    }

    /// Put the cursor on a row that is on screen.
    fn settle(&mut self) {
        let rows = self.visible();
        if rows.contains(&self.cursor) {
            return;
        }
        self.cursor = rows
            .iter()
            .rev()
            .find(|&&row| row <= self.cursor)
            .or(rows.first())
            .copied()
            .unwrap_or(0);
    }

    /// The selected row's position among the rows on screen.
    pub fn selected(&mut self) -> Option<usize> {
        self.settle();
        self.visible().iter().position(|&row| row == self.cursor)
    }

    fn step(&mut self, forward: bool, by: usize) {
        let rows = self.visible();
        let Some(at) = rows.iter().position(|&row| row == self.cursor) else {
            return;
        };
        let to = if forward {
            at.saturating_add(by).min(rows.len().saturating_sub(1))
        } else {
            at.saturating_sub(by)
        };
        if let Some(&row) = rows.get(to) {
            self.cursor = row;
        }
    }

    fn expand_or_enter(&mut self) {
        if !self.has_children(self.cursor) {
            return;
        }
        match self.expanded.get_mut(self.cursor) {
            Some(open) if !*open => *open = true,
            Some(_) => self.step(true, 1),
            None => {}
        }
    }

    /// Open a closed row, close an open one. A row without children stays as it is.
    fn toggle(&mut self) {
        if self.has_children(self.cursor)
            && let Some(open) = self.expanded.get_mut(self.cursor)
        {
            *open = !*open;
        }
    }

    fn collapse_or_leave(&mut self) {
        let open = self.expanded.get(self.cursor).copied().unwrap_or(false);
        if open && self.has_children(self.cursor) {
            self.expanded[self.cursor] = false;
        } else if let Some(parent) = self.parent(self.cursor) {
            self.cursor = parent;
        }
    }

    fn expand_all(&mut self) {
        for i in 0..self.nodes.len() {
            if self.has_children(i) {
                self.expanded[i] = true;
            }
        }
    }

    fn collapse_all(&mut self) {
        self.expanded.iter_mut().for_each(|open| *open = false);
        self.cursor = self.root_of(self.cursor);
    }

    /// React to one key press.
    pub fn handle_key(&mut self, key: KeyEvent) -> Flow {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Flow::Quit;
        }
        if self.help {
            self.help = false;
            return Flow::Continue;
        }
        if self.typing {
            self.type_search(key);
            self.settle();
            return Flow::Continue;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return Flow::Quit,
            KeyCode::Up | KeyCode::Char('k') => self.step(false, 1),
            KeyCode::Down | KeyCode::Char('j') => self.step(true, 1),
            KeyCode::PageUp => self.step(false, PAGE),
            KeyCode::PageDown => self.step(true, PAGE),
            KeyCode::Home => self.step(false, usize::MAX),
            KeyCode::End => self.step(true, usize::MAX),
            KeyCode::Enter | KeyCode::Char(' ') => self.toggle(),
            KeyCode::Right | KeyCode::Char('l') => self.expand_or_enter(),
            KeyCode::Left | KeyCode::Char('h') => self.collapse_or_leave(),
            KeyCode::Char('e') => self.expand_all(),
            KeyCode::Char('c') => self.collapse_all(),
            KeyCode::Char('f') => self.filter_on = !self.filter_on,
            KeyCode::Char('/') => {
                self.typing = true;
                self.search.clear();
            }
            // A held key repeats: one card per press, not a burst, so `s` waits for the notice of
            // the last save to clear.
            KeyCode::Char('s') => {
                if self.notice.is_none() {
                    self.save_requested = true;
                }
            }
            KeyCode::Char('?') => self.help = true,
            _ => {}
        }
        self.settle();
        Flow::Continue
    }

    /// React to one terminal event: a key press, a left click or the wheel.
    pub fn handle_input(&mut self, input: Input) -> Flow {
        match input {
            Input::Key(key) if key.kind == KeyEventKind::Press => self.handle_key(key),
            Input::Mouse(mouse) if self.handle_mouse(mouse) => Flow::Continue,
            Input::Resize(..) => Flow::Continue,
            _ => Flow::Idle,
        }
    }

    /// The position among the rows on screen of the row drawn at this cell.
    pub fn row_at(&self, column: u16, line: u16) -> Option<usize> {
        let area = self.rows.area;
        if !area.contains(Position::new(column, line)) {
            return None;
        }
        let line = usize::from(line - area.y);
        let mut top = 0;
        for (at, height) in self
            .rows
            .heights
            .iter()
            .enumerate()
            .skip(self.list_state.offset())
        {
            top += height;
            if line < top {
                return Some(at);
            }
        }
        None
    }

    /// A left click selects the row under it and toggles it. The wheel moves
    /// the selection by [`WHEEL`] rows, like that many presses of Up or Down.
    /// With the help open, a click only closes it. While a search is being
    /// typed the mouse is ignored, as the other keys are. Returns whether the
    /// event changed anything.
    fn handle_mouse(&mut self, mouse: MouseEvent) -> bool {
        if self.typing {
            return false;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if self.help => self.help = false,
            MouseEventKind::Down(MouseButton::Left) => {
                let Some(at) = self.row_at(mouse.column, mouse.row) else {
                    return false;
                };
                let Some(&row) = self.visible().get(at) else {
                    return false;
                };
                self.cursor = row;
                self.toggle();
            }
            MouseEventKind::ScrollUp if !self.help => self.step(false, WHEEL),
            MouseEventKind::ScrollDown if !self.help => self.step(true, WHEEL),
            _ => return false,
        }
        self.settle();
        true
    }

    fn type_search(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.typing = false,
            KeyCode::Esc => {
                self.typing = false;
                self.search.clear();
            }
            KeyCode::Backspace => {
                self.search.pop();
            }
            KeyCode::Char(c) if !c.is_control() && self.search.chars().count() < 80 => {
                self.search.push(c);
            }
            _ => {}
        }
    }
}

/// The five categories of a report, each with its rules and their findings.
/// The counts are the ones of the score bars: a migration finding counts under
/// Spec for a server that claims 2026-07-28.
pub fn category_nodes(report: &Report, depth: usize, glyphs: Glyphs) -> Vec<Node> {
    let mut nodes = Vec::new();
    for bucket in Bucket::ALL {
        let findings: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|finding| report.bucket(finding) == bucket)
            .collect();
        nodes.push(category_node(report, bucket, depth));
        for group in group_by_rule(&findings) {
            nodes.push(rule_node(report, &group, depth + 1, glyphs));
            for finding in group {
                nodes.push(finding_node(finding, depth + 2));
            }
        }
    }
    nodes
}

fn category_node(report: &Report, bucket: Bucket, depth: usize) -> Node {
    let (label, score) = match bucket {
        Bucket::Spec => ("Spec", Some(report.scores.spec)),
        Bucket::Quality => ("Quality", report.scores.quality),
        Bucket::Security => ("Security", Some(report.scores.security)),
        Bucket::Performance => ("Performance", Some(report.scores.performance)),
        Bucket::Migration => ("Migration", None),
    };
    let score_seg = match score {
        Some(score) => Seg::new(format!("{score:>3}"), Tone::of_score(score)),
        None => Seg::new("n/a", Tone::Dim),
    };
    let detail = match (bucket, report.era) {
        (Bucket::Migration, Era::Legacy) => format!(
            "{}/{} ready for {}, {}",
            report.migration.passed,
            report.migration.total,
            clean(&report.migration.target),
            report.bucket_summary(bucket)
        ),
        (Bucket::Migration, _) => "counted under Spec".to_string(),
        _ => report.bucket_summary(bucket),
    };
    Node::new(
        depth,
        Kind::Category,
        vec![
            Seg::new(format!("{label:<12}"), Tone::Bold),
            score_seg,
            Seg::new(format!("  {detail}"), Tone::Dim),
        ],
        Vec::new(),
    )
}

/// `QUAL003 × 5 tools (-12)`, coloured by severity.
fn rule_node(report: &Report, group: &[&Finding], depth: usize, glyphs: Glyphs) -> Node {
    let first = group[0];
    let tone = Tone::of_severity(first.severity);
    let mut segs = vec![Seg::new(
        format!(
            "{} {} {}",
            id_label(first, report.era),
            glyphs.times,
            count_noun(group)
        ),
        tone,
    )];
    match rule_cost(group) {
        0 => {}
        points => segs.push(Seg::new(format!(" (-{points})"), Tone::Dim)),
    }
    let mut node = Node::new(depth, Kind::Rule, segs, Vec::new());
    node.severity = Some(first.severity);
    node
}

fn finding_node(finding: &Finding, depth: usize) -> Node {
    let subject = if finding.affected_tool_names.is_empty() {
        finding
            .tool
            .as_deref()
            .map(|tool| excerpt(tool, TOOL_CHARS))
    } else {
        let names = &finding.affected_tool_names;
        let mut shown: Vec<String> = names
            .iter()
            .take(NAMED_TOOLS)
            .map(|name| excerpt(name, TOOL_CHARS))
            .collect();
        if names.len() > NAMED_TOOLS {
            shown.push(format!("+{} more", names.len() - NAMED_TOOLS));
        }
        Some(shown.join(", "))
    };
    let text = match subject {
        Some(subject) => format!("{subject}: {}", excerpt(&finding.message, MESSAGE_CHARS)),
        None => excerpt(&finding.message, MESSAGE_CHARS),
    };
    let body = finding
        .fix
        .as_deref()
        .map(|fix| {
            vec![Seg::new(
                format!("fix: {}", excerpt(fix, MESSAGE_CHARS)),
                Tone::Dim,
            )]
        })
        .unwrap_or_default();
    let mut node = Node::new(
        depth,
        Kind::Finding,
        vec![Seg::new(text, Tone::of_severity(finding.severity))],
        body,
    );
    node.search.push(' ');
    node.search.push_str(&finding.id.to_lowercase());
    node.severity = Some(finding.severity);
    node
}

/// Drop what a failure detail must never show: header and token values, and
/// the query of any URL.
fn scrub_detail(detail: &str) -> String {
    redact_text(detail)
        .split(' ')
        .map(|word| match word.find("://") {
            Some(at) => match word[at..].find('?') {
                Some(query) => format!("{}?<redacted>", &word[..at + query]),
                None => word.to_string(),
            },
            None => word.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One server of a scan: its row, and below it the error text or its categories.
pub fn server_nodes(
    label: &str,
    entry: &Value,
    report: Option<&Report>,
    detail: Option<&str>,
    utf8: bool,
) -> Vec<Node> {
    let status = Status::of(entry);
    let (icon_tone, rest_tone) = match status {
        Status::Failed => (Tone::Bad, Tone::Plain),
        Status::Skipped => (Tone::Dim, Tone::Dim),
        Status::Graded => (
            Tone::Good,
            match entry["grade"].as_str() {
                Some("A" | "B") => Tone::Good,
                Some("C" | "D") => Tone::Warn,
                _ => Tone::Bad,
            },
        ),
    };
    let name = truncate(&excerpt(label, NAME_WIDTH), NAME_WIDTH);
    let mut nodes = vec![Node::new(
        0,
        Kind::Server {
            failed: status == Status::Failed,
        },
        vec![
            Seg::new(status.icon(utf8), icon_tone),
            Seg::new(" ", Tone::Plain),
            Seg::new(name, Tone::Bold),
            Seg::new(format!("  {}", row_text(entry, status)), rest_tone),
        ],
        Vec::new(),
    )];
    let mut lines = Vec::new();
    for (key, label) in [("error", "error"), ("note", "note")] {
        if let Some(text) = entry[key].as_str() {
            lines.push(Seg::new(
                format!("{label}: {}", excerpt(text, DETAIL_CHARS)),
                Tone::Plain,
            ));
        }
    }
    if let Some(detail) = detail {
        lines.push(Seg::new(
            format!("detail: {}", excerpt(&scrub_detail(detail), DETAIL_CHARS)),
            Tone::Dim,
        ));
    }
    if !lines.is_empty() {
        nodes.push(Node::new(1, Kind::Detail, Vec::new(), lines));
    }
    if let Some(report) = report {
        nodes.extend(category_nodes(report, 1, Glyphs::new(utf8)));
    }
    nodes
}

#[cfg(test)]
mod tests {
    use mcpgrader_checks::{run_checks, score_quality};
    use mcpgrader_core::Snapshot;

    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press(tree: &mut Tree, keys: &str) {
        for c in keys.chars() {
            tree.handle_key(key(KeyCode::Char(c)));
        }
    }

    pub fn sloppy() -> Report {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../../../../fixtures/snapshots/sloppy.json"))
                .unwrap();
        let findings = run_checks(&snapshot, &[]);
        let quality = score_quality(&snapshot, &findings);
        Report::new(&snapshot, findings, quality, &[])
    }

    fn tree() -> Tree {
        Tree::for_report(&sloppy(), Glyphs::UNICODE)
    }

    fn cursor_text(tree: &mut Tree) -> String {
        tree.selected();
        tree.node(tree.cursor).segs[0].text.trim().to_string()
    }

    #[test]
    fn everything_starts_collapsed() {
        let tree = tree();
        let rows = tree.visible();
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|&row| tree.node(row).depth == 0));
    }

    #[test]
    fn enter_expands_and_left_collapses_or_goes_to_the_parent() {
        let mut tree = tree();
        press(&mut tree, "j");
        assert_eq!(cursor_text(&mut tree), "Quality");
        let before = tree.visible().len();
        tree.handle_key(key(KeyCode::Enter));
        assert!(tree.visible().len() > before, "a category expands");
        tree.handle_key(key(KeyCode::Right));
        assert_eq!(tree.node(tree.cursor).kind, Kind::Rule);
        tree.handle_key(key(KeyCode::Left));
        assert_eq!(
            cursor_text(&mut tree),
            "Quality",
            "left on a collapsed rule goes to its parent"
        );
        tree.handle_key(key(KeyCode::Left));
        assert_eq!(
            tree.visible().len(),
            before,
            "left on an open category collapses it"
        );
    }

    #[test]
    fn expand_all_and_collapse_all() {
        let mut tree = tree();
        press(&mut tree, "e");
        let total = tree.visible().len();
        assert!(total > 5);
        assert!(
            tree.visible()
                .iter()
                .any(|&row| tree.node(row).kind == Kind::Finding)
        );
        press(&mut tree, "jjjjjjjjjjjj");
        press(&mut tree, "c");
        assert_eq!(tree.visible().len(), 5);
        assert_eq!(
            tree.node(tree.cursor).depth,
            0,
            "the cursor goes to a category"
        );
    }

    #[test]
    fn movement_stays_inside_the_list() {
        let mut tree = tree();
        press(&mut tree, "kk");
        assert_eq!(cursor_text(&mut tree), "Spec");
        press(&mut tree, "jjjjjjjjjj");
        assert_eq!(cursor_text(&mut tree), "Migration");
        tree.handle_key(key(KeyCode::Home));
        assert_eq!(cursor_text(&mut tree), "Spec");
        tree.handle_key(key(KeyCode::Down));
        tree.handle_key(key(KeyCode::Up));
        assert_eq!(cursor_text(&mut tree), "Spec");
    }

    #[test]
    fn the_filter_keeps_only_errors_and_warnings() {
        let mut tree = tree();
        press(&mut tree, "e");
        let all = tree.visible().len();
        press(&mut tree, "f");
        let rows = tree.visible();
        assert!(rows.len() < all);
        assert!(rows.iter().all(|&row| {
            let node = tree.node(row);
            node.kind == Kind::Category
                || matches!(node.severity, Some(Severity::Error | Severity::Warn))
        }));
        press(&mut tree, "f");
        assert_eq!(tree.visible().len(), all);
    }

    #[test]
    fn search_narrows_the_rows_and_escape_cancels_it() {
        let mut tree = tree();
        press(&mut tree, "e");
        let all = tree.visible().len();
        press(&mut tree, "/");
        assert!(tree.typing);
        press(&mut tree, "qual00");
        assert!(tree.visible().len() < all);
        assert!(!tree.visible().is_empty());
        tree.handle_key(key(KeyCode::Enter));
        assert!(!tree.typing);
        assert!(tree.searching());
        press(&mut tree, "/");
        tree.handle_key(key(KeyCode::Esc));
        assert!(!tree.searching());
        assert_eq!(tree.visible().len(), all);
    }

    #[test]
    fn keys_typed_into_the_search_do_not_act_as_commands() {
        let mut tree = tree();
        press(&mut tree, "/q");
        assert_eq!(tree.handle_key(key(KeyCode::Char('e'))), Flow::Continue);
        assert_eq!(tree.search, "qe");
        tree.handle_key(key(KeyCode::Backspace));
        assert_eq!(tree.search, "q");
    }

    #[test]
    fn q_escape_and_ctrl_c_quit_and_help_swallows_one_key() {
        let mut tree = tree();
        assert_eq!(tree.handle_key(key(KeyCode::Char('q'))), Flow::Quit);
        assert_eq!(tree.handle_key(key(KeyCode::Esc)), Flow::Quit);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(tree.handle_key(ctrl_c), Flow::Quit);
        press(&mut tree, "?");
        assert!(tree.help);
        assert_eq!(tree.handle_key(key(KeyCode::Char('q'))), Flow::Continue);
        assert!(!tree.help);
        press(&mut tree, "?");
        assert_eq!(tree.handle_key(ctrl_c), Flow::Quit);
    }

    #[test]
    fn the_cursor_moves_off_a_row_the_filter_hides() {
        let mut tree = tree();
        press(&mut tree, "jjjjj");
        press(&mut tree, "f");
        assert!(tree.selected().is_some());
    }

    #[test]
    fn control_characters_from_a_server_never_reach_a_row() {
        let mut finding = Finding::new(
            "QUAL001",
            Severity::Warn,
            mcpgrader_core::Category::Quality,
            "bad \u{1b}[31mred\u{1b}[0m \u{202e}text",
        )
        .with_tool("to\u{7}ol")
        .with_fix("fix \u{1b}]0;title\u{7}");
        finding.affected_tool_names = Vec::new();
        let node = finding_node(&finding, 2);
        let text: String = node
            .segs
            .iter()
            .chain(&node.body)
            .map(|seg| seg.text.as_str())
            .collect();
        assert!(
            !text.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{text:?}"
        );
        assert!(text.contains("\\x1b"));
    }

    #[test]
    fn a_long_error_detail_is_cut() {
        let entry = serde_json::json!({"name": "x", "error": "boom", "grade": null});
        let detail = "d".repeat(5000);
        let nodes = server_nodes("x", &entry, None, Some(&detail), true);
        assert_eq!(nodes.len(), 2);
        let line = &nodes[1].body[1].text;
        assert!(line.chars().count() <= DETAIL_CHARS + "detail: ".len());
    }
}

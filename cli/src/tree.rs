//! `/tree`: every branch of this conversation, to go back to any point and carry on from there, as in pi.
//!
//! The view works on a copy of the tree. It hands back what was chosen (`Choice`) and the session, which
//! owns the log, records it: moving the point the conversation goes on from, and any labels given here.

use crate::session::{NodeKind, Session};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    /// Conversation and tool calls, without tool output.
    Default,
    /// Only what was said.
    NoTools,
    UserOnly,
    LabeledOnly,
    /// Everything, tool output and compactions included.
    All,
}

const CYCLE: [Filter; 5] = [Filter::Default, Filter::NoTools, Filter::UserOnly, Filter::LabeledOnly, Filter::All];

#[derive(Clone)]
struct Item {
    parent: Option<usize>,
    role: &'static str,
    text: String,
    /// A message that only called tools.
    tools_only: bool,
    /// What was written, for copying and for writing a user message again.
    full: String,
    /// The same on one line.
    full_line: String,
}

/// One drawn line.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub node: usize,
    /// Gutter and connector, such as `│  ├─ `.
    pub prefix: String,
    pub on_path: bool,
    pub folded: bool,
    /// Where a branch starts (or the tree does): Ctrl+←/→ stop here.
    pub branch_point: bool,
    /// What can fold, as in pi: a root or the first step of a branch, when something is under it.
    pub foldable: bool,
    /// One of the user's messages: Ctrl+←/→ stop here too, so a conversation without branches can be walked
    /// turn by turn rather than only from its start to its end.
    pub turn: bool,
    /// Whether anything is shown under it.
    pub has_children: bool,
}

/// What the view hands back.
#[derive(Debug, Default, PartialEq)]
pub struct Choice {
    /// Go on from this point (`Some(None)`: start over from nothing).
    pub go_to: Option<Option<usize>>,
    /// Text for the message box: a user message chosen to be written again.
    pub draft: Option<String>,
    /// Labels given or removed here.
    pub labels: Vec<(usize, String)>,
}

pub enum Outcome {
    Stay,
    Done(Choice),
}

pub struct View {
    items: Vec<Item>,
    leaf: Option<usize>,
    labels: HashMap<usize, (String, String)>,
    pub filter: Filter,
    pub query: String,
    folded: HashSet<usize>,
    pub selected: usize,
    top: usize,
    page: usize,
    label_times: bool,
    /// The label being written, while one is.
    editing: Option<String>,
    pub notice: String,
    changed: Vec<(usize, String)>,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl View {
    pub fn new(session: &Session) -> View {
        let items = session
            .nodes
            .iter()
            .map(|n| match &n.kind {
                NodeKind::Message(m) => {
                    let role = match m.role.as_str() {
                        "user" => "user",
                        "assistant" => "assistant",
                        "tool" => "tool",
                        _ => "system",
                    };
                    let calls: Vec<String> = m
                        .tool_calls
                        .iter()
                        .map(|c| {
                            let args: serde_json::Value = serde_json::from_str(&c.arguments).unwrap_or_default();
                            let what = ["command", "path", "pattern", "url", "query"]
                                .iter()
                                .find_map(|k| args[*k].as_str())
                                .map(|v| format!(": {}", crate::util::clip(&one_line(v), 60)))
                                .unwrap_or_default();
                            format!("[{}{what}]", c.name)
                        })
                        .collect();
                    let content = one_line(&m.content);
                    let tools_only = role == "assistant" && content.is_empty() && !calls.is_empty();
                    let full_line = content.clone();
                    let text = match (content.is_empty(), calls.is_empty()) {
                        (true, true) if role == "assistant" => "(aborted)".to_string(),
                        (_, true) => content,
                        (true, false) => calls.join(" "),
                        (false, false) => format!("{content} {}", calls.join(" ")),
                    };
                    Item { parent: n.parent, role, text, tools_only, full: m.content.clone(), full_line }
                }
                NodeKind::Replace(list) => Item {
                    parent: n.parent,
                    role: "compacted",
                    text: format!("{} messages", list.len()),
                    tools_only: false,
                    full: String::new(),
                    full_line: String::new(),
                },
            })
            .collect();
        let mut view = View {
            items,
            leaf: session.leaf,
            labels: session.labels.clone(),
            filter: Filter::Default,
            query: String::new(),
            folded: HashSet::new(),
            selected: 0,
            top: 0,
            page: 10,
            label_times: false,
            editing: None,
            notice: String::new(),
            changed: Vec::new(),
        };
        view.select_leaf();
        view
    }

    fn select_leaf(&mut self) {
        let rows = self.rows();
        // The current point, or the nearest of its ancestors this filter shows.
        let mut at = self.leaf;
        while let Some(n) = at {
            if let Some(i) = rows.iter().position(|r| r.node == n) {
                self.selected = i;
                return;
            }
            at = self.items[n].parent;
        }
        self.selected = rows.len().saturating_sub(1);
    }

    /// Nodes from the current point up to the root.
    fn path(&self) -> HashSet<usize> {
        let mut path = HashSet::new();
        let mut at = self.leaf;
        while let Some(n) = at {
            if !path.insert(n) {
                break;
            }
            at = self.items[n].parent;
        }
        path
    }

    fn shown(&self, n: usize) -> bool {
        let item = &self.items[n];
        let current = Some(n) == self.leaf;
        match self.filter {
            Filter::All => true,
            Filter::Default => item.role != "tool" && item.role != "compacted" || current,
            Filter::NoTools => (item.role == "user" || item.role == "assistant" && !item.tools_only) || current,
            Filter::UserOnly => item.role == "user",
            Filter::LabeledOnly => self.labels.contains_key(&n),
        }
    }

    /// What a line shows: without tool calls in the views of what was said.
    fn shown_text(&self, n: usize) -> &str {
        let item = &self.items[n];
        match self.filter {
            Filter::NoTools | Filter::UserOnly if !item.full.is_empty() => &item.full_line,
            _ => &item.text,
        }
    }

    fn matches(&self, n: usize) -> bool {
        if self.query.is_empty() {
            return true;
        }
        let text = format!("{} {} {}", self.items[n].role, self.shown_text(n), self.labels.get(&n).map(|l| l.0.as_str()).unwrap_or_default()).to_lowercase();
        self.query.to_lowercase().split_whitespace().all(|w| text.contains(w))
    }

    /// The lines to draw: hidden nodes give their place to their children, the branch holding the current
    /// point comes first, and a line of single steps stays in one column; only a fork indents.
    pub fn rows(&self) -> Vec<Row> {
        let n = self.items.len();
        // The nearest shown ancestor of each node.
        let mut shown_parent: Vec<Option<usize>> = vec![None; n];
        for i in 0..n {
            let mut at = self.items[i].parent;
            while let Some(p) = at {
                if p >= i || self.shown(p) {
                    break;
                }
                at = self.items[p].parent;
            }
            shown_parent[i] = at.filter(|&p| p < i);
        }
        let path = self.path();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut roots = Vec::new();
        for i in (0..n).filter(|&i| self.shown(i)) {
            match shown_parent[i] {
                Some(p) => children[p].push(i),
                None => roots.push(i),
            }
        }
        // A node leads to the current point when the point is it or under it.
        let leads = |i: &usize| path.contains(i);
        for list in children.iter_mut().chain(std::iter::once(&mut roots)) {
            list.sort_by_key(|i| (!leads(i), *i));
        }
        let searching = !self.query.is_empty();
        let mut rows = Vec::new();
        // (node, prefix for the node, prefix for what is under it, mark)
        let mut stack: Vec<(usize, String, String, Option<bool>)> = Vec::new();
        let many_roots = roots.len() > 1;
        for (k, &r) in roots.iter().enumerate().rev() {
            let last = k == roots.len() - 1;
            stack.push((r, String::new(), String::new(), many_roots.then_some(last)));
        }
        while let Some((node, prefix, _, mark)) = stack.pop() {
            let below = format!(
                "{prefix}{}",
                match mark {
                    Some(false) => "│  ",
                    Some(true) => "   ",
                    None => "",
                }
            );
            let kids = &children[node];
            let folded = self.folded.contains(&node) && !kids.is_empty();
            let shown_prefix = format!(
                "{prefix}{}",
                match mark {
                    Some(false) => "├─ ",
                    Some(true) => "└─ ",
                    None => "",
                }
            );
            if !searching || self.matches(node) {
                rows.push(Row {
                    node,
                    prefix: shown_prefix,
                    on_path: path.contains(&node),
                    folded,
                    branch_point: mark.is_some() || roots.contains(&node),
                    foldable: !kids.is_empty() && (mark.is_some() || roots.contains(&node)),
                    turn: self.items[node].role == "user",
                    has_children: !kids.is_empty(),
                });
            }
            // Folding is for browsing: a search looks inside folded branches too.
            if folded && !searching {
                continue;
            }
            let fork = kids.len() > 1;
            for (k, &c) in kids.iter().enumerate().rev() {
                let last = k == kids.len() - 1;
                stack.push((c, below.clone(), String::new(), fork.then_some(last)));
            }
        }
        rows
    }

    fn label_of(&self, n: usize) -> Option<&(String, String)> {
        self.labels.get(&n)
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        self.notice.clear();
        let rows = self.rows();
        if let Some(text) = &mut self.editing {
            match key.code {
                KeyCode::Esc => self.editing = None,
                KeyCode::Enter => {
                    let label = one_line(text);
                    self.editing = None;
                    if let Some(row) = rows.get(self.selected) {
                        if label.is_empty() {
                            self.labels.remove(&row.node);
                        } else {
                            self.labels.insert(row.node, (label.clone(), crate::util::timestamp()));
                        }
                        self.changed.push((row.node, label));
                    }
                }
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char(c) if !ctrl => text.push(c),
                _ => {}
            }
            return Outcome::Stay;
        }
        let count = rows.len();
        match key.code {
            KeyCode::Esc if !self.query.is_empty() => {
                self.query.clear();
                self.select_leaf();
            }
            KeyCode::Esc => return Outcome::Done(Choice { labels: std::mem::take(&mut self.changed), ..Default::default() }),
            KeyCode::Char('c') if ctrl => return Outcome::Done(Choice { labels: std::mem::take(&mut self.changed), ..Default::default() }),
            KeyCode::Up if count > 0 => self.selected = (self.selected + count - 1) % count,
            KeyCode::Down if count > 0 => self.selected = (self.selected + 1) % count,
            KeyCode::Left | KeyCode::Right if ctrl || alt => self.fold_or_jump(&rows, key.code == KeyCode::Left),
            // What Option+←/→ sends in the Mac's Terminal and iTerm.
            KeyCode::Char('b') | KeyCode::Char('f') if alt => self.fold_or_jump(&rows, key.code == KeyCode::Char('b')),
            KeyCode::Left | KeyCode::PageUp => self.selected = self.selected.saturating_sub(self.page),
            KeyCode::Right | KeyCode::PageDown => self.selected = (self.selected + self.page).min(count.saturating_sub(1)),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = count.saturating_sub(1),
            KeyCode::Enter => {
                let Some(row) = rows.get(self.selected) else { return Outcome::Stay };
                let node = row.node;
                let item = &self.items[node];
                let choice = if item.role == "user" {
                    // Write it again: carry on from before it, with its text in the message box.
                    Choice { go_to: Some(item.parent), draft: Some(self.full_text(node)), labels: std::mem::take(&mut self.changed) }
                } else if Some(node) == self.leaf {
                    self.notice = "Already at this point.".into();
                    return Outcome::Stay;
                } else {
                    // A step that called tools goes on after their results, not with the calls unanswered.
                    let node = self.past_results(node);
                    if Some(node) == self.leaf {
                        self.notice = "Already at this point.".into();
                        return Outcome::Stay;
                    }
                    Choice { go_to: Some(Some(node)), draft: None, labels: std::mem::take(&mut self.changed) }
                };
                return Outcome::Done(choice);
            }
            KeyCode::Char('x') if ctrl => {
                if let Some(row) = rows.get(self.selected) {
                    crate::tui::copy(&self.full_text(row.node));
                    self.notice = "Copied.".into();
                }
            }
            KeyCode::Char('d') if ctrl => self.set_filter(Filter::Default),
            KeyCode::Char('t') if ctrl => self.toggle(Filter::NoTools),
            KeyCode::Char('u') if ctrl || alt => self.toggle(Filter::UserOnly),
            KeyCode::Char('l') if ctrl => self.toggle(Filter::LabeledOnly),
            KeyCode::Char('a') if ctrl => self.toggle(Filter::All),
            KeyCode::Char('o') | KeyCode::Char('O') if ctrl => {
                let i = CYCLE.iter().position(|f| *f == self.filter).unwrap_or(0);
                let back = shift || key.code == KeyCode::Char('O');
                self.set_filter(CYCLE[if back { (i + CYCLE.len() - 1) % CYCLE.len() } else { (i + 1) % CYCLE.len() }]);
            }
            KeyCode::Char('L') if !ctrl && self.query.is_empty() => {
                if let Some(row) = rows.get(self.selected) {
                    self.editing = Some(self.label_of(row.node).map(|l| l.0.clone()).unwrap_or_default());
                }
            }
            KeyCode::Char('T') if !ctrl && self.query.is_empty() => self.label_times = !self.label_times,
            KeyCode::Backspace => {
                self.query.pop();
                self.selected = 0;
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.query.push(c);
                self.selected = 0;
            }
            _ => {}
        }
        Outcome::Stay
    }

    /// The last tool result that follows `node`, along the current path where it has one.
    fn past_results(&self, mut node: usize) -> usize {
        let path = self.path();
        loop {
            let results: Vec<usize> = (node + 1..self.items.len()).filter(|&i| self.items[i].parent == Some(node) && self.items[i].role == "tool").collect();
            match results.iter().find(|i| path.contains(i)).or(results.first()) {
                Some(&next) => node = next,
                None => return node,
            }
        }
    }

    fn toggle(&mut self, filter: Filter) {
        self.set_filter(if self.filter == filter { Filter::Default } else { filter });
    }

    fn set_filter(&mut self, filter: Filter) {
        let at = self.rows().get(self.selected).map(|r| r.node);
        self.filter = filter;
        let rows = self.rows();
        match at.and_then(|n| rows.iter().position(|r| r.node == n)) {
            Some(i) => self.selected = i,
            None => self.select_leaf(),
        }
    }

    /// Folds the branch at the selection or goes to the branch before; unfolds or goes to the next.
    fn fold_or_jump(&mut self, rows: &[Row], back: bool) {
        let Some(row) = rows.get(self.selected) else { return };
        if back && row.foldable && !row.folded {
            self.folded.insert(row.node);
            return;
        }
        if !back && row.folded {
            self.folded.remove(&row.node);
            return;
        }
        let found = if back {
            (0..self.selected).rev().find(|&i| rows[i].branch_point || rows[i].turn)
        } else {
            (self.selected + 1..rows.len()).find(|&i| rows[i].branch_point || rows[i].turn)
        };
        self.selected = found.unwrap_or(if back { 0 } else { rows.len().saturating_sub(1) });
    }

    fn full_text(&self, n: usize) -> String {
        let item = &self.items[n];
        if item.full.is_empty() {
            item.text.clone()
        } else {
            item.full.clone()
        }
    }

    pub fn paste(&mut self, text: &str) {
        let text = one_line(text);
        match &mut self.editing {
            Some(label) => label.push_str(&text),
            None => {
                self.query.push_str(&text);
                self.selected = 0;
            }
        }
    }

    pub fn draw(&mut self, frame: &mut ratatui::Frame) {
        use ratatui::style::{Color, Modifier, Style};
        use ratatui::text::{Line, Span};
        use ratatui::widgets::Paragraph;
        let area = frame.area();
        let (height, width) = (area.height as usize, area.width as usize);
        let dim = Style::default().fg(Color::DarkGray);
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let mut lines = vec![
            Line::styled("─".repeat(width), dim),
            Line::styled(" Session Tree", bold),
            Line::styled(" ↑/↓ move · ←/→ page · ctrl+←/→ or alt+←/→ your messages and branches · ctrl+x copy · shift+l label · shift+t label time", dim),
            Line::from(vec![Span::styled(" enter", bold), Span::styled(" on your message: edit it and send again · elsewhere: go on from there", dim)]),
            Line::styled(" filters ctrl+d default · ctrl+t no tools · ctrl+u user · ctrl+l labeled · ctrl+a all · ctrl+o cycle · esc close", dim),
            Line::from(match &self.editing {
                Some(label) => vec![Span::styled(" Label: ", bold), Span::raw(label.clone()), Span::styled("▏", dim)],
                None => vec![Span::styled(" Type to search: ", dim), Span::raw(self.query.clone())],
            }),
            Line::styled("─".repeat(width), dim),
        ];
        let rows = self.rows();
        let room = height.saturating_sub(lines.len() + 2).max(1);
        self.page = room.saturating_sub(1).max(1);
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + room {
            self.top = self.selected + 1 - room;
        }
        let accent = |role: &str| match role {
            "user" => Color::Cyan,
            "assistant" => Color::Green,
            "tool" => Color::Yellow,
            _ => Color::Magenta,
        };
        for (i, row) in rows.iter().enumerate().skip(self.top).take(room) {
            let item = &self.items[row.node];
            let here = i == self.selected;
            let mut spans = vec![Span::styled(if here { "› " } else { "  " }, Style::default().fg(Color::Cyan))];
            let mut prefix = row.prefix.clone();
            if row.folded {
                prefix = match prefix.strip_suffix("─ ") {
                    Some(p) => format!("{p}⊞ "),
                    None => format!("{prefix}⊞ "),
                };
            }
            spans.push(Span::styled(prefix, dim));
            if row.on_path {
                spans.push(Span::styled("• ", Style::default().fg(Color::Cyan)));
            }
            if let Some((label, at)) = self.label_of(row.node) {
                let shown = if self.label_times && !at.is_empty() { format!("[{label} {at}] ") } else { format!("[{label}] ") };
                spans.push(Span::styled(shown, Style::default().fg(Color::Magenta)));
            }
            let mut role_style = Style::default().fg(accent(item.role));
            let mut text_style = Style::default();
            if Some(row.node) == self.leaf {
                text_style = text_style.add_modifier(Modifier::BOLD);
                role_style = role_style.add_modifier(Modifier::BOLD);
            }
            if here {
                text_style = text_style.add_modifier(Modifier::REVERSED);
            }
            spans.push(Span::styled(format!("{}: ", item.role), role_style));
            let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
            spans.push(Span::styled(crate::util::clip(self.shown_text(row.node), width.saturating_sub(used + 1)).to_string(), text_style));
            lines.push(Line::from(spans));
        }
        if rows.is_empty() {
            lines.push(Line::styled("  No entries found", dim));
        }
        while lines.len() < height.saturating_sub(1) {
            lines.push(Line::raw(""));
        }
        let tag = match self.filter {
            Filter::Default => "",
            Filter::NoTools => " [no-tools]",
            Filter::UserOnly => " [user]",
            Filter::LabeledOnly => " [labeled]",
            Filter::All => " [all]",
        };
        let times = if self.label_times { " [+label time]" } else { "" };
        let counter = if rows.is_empty() { "(0/0)".to_string() } else { format!("({}/{})", self.selected + 1, rows.len()) };
        let notice = if self.notice.is_empty() { String::new() } else { format!("  {}", self.notice) };
        lines.truncate(height.saturating_sub(1));
        lines.push(Line::styled(format!("  {counter}{tag}{times}{notice}"), dim));
        frame.render_widget(Paragraph::new(lines), area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::Message;
    use ratatui::crossterm::event::KeyEventKind;
    use ratatui::crossterm::event::KeyEventState;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent { code, modifiers, kind: KeyEventKind::Press, state: KeyEventState::NONE }
    }

    fn session() -> Session {
        let mut s = Session::named("test-tree-view", std::path::Path::new("."), "m");
        s.nodes.clear();
        s
    }

    /// Pushes without a log file: these tests never write under the user's home.
    fn add(s: &mut Session, m: Message) {
        let parent = s.leaf;
        s.nodes.push(crate::session::Node { parent, key: s.nodes.len() as u64, kind: NodeKind::Message(m) });
        s.leaf = Some(s.nodes.len() - 1);
    }

    #[test]
    fn a_fork_indents_and_the_current_branch_comes_first() {
        let mut s = session();
        add(&mut s, Message::user("first question"));
        add(&mut s, Message::assistant_text("first answer"));
        add(&mut s, Message::user("old follow-up"));
        add(&mut s, Message::assistant_text("old answer"));
        // Back to the first answer, and a different follow-up.
        s.leaf = Some(1);
        add(&mut s, Message::user("new follow-up"));
        add(&mut s, Message::assistant_text("new answer"));
        let view = View::new(&s);
        let rows = view.rows();
        let shown: Vec<(usize, &str, bool)> = rows.iter().map(|r| (r.node, r.prefix.as_str(), r.on_path)).collect();
        assert_eq!(shown, vec![(0, "", true), (1, "", true), (4, "├─ ", true), (5, "│  ", true), (2, "└─ ", false), (3, "   ", false)]);
        // The view opens on the current point.
        assert_eq!(rows[view.selected].node, 5);
    }

    #[test]
    fn choosing_a_user_message_goes_back_to_before_it_with_its_text() {
        let mut s = session();
        add(&mut s, Message::user("first question"));
        add(&mut s, Message::assistant_text("first answer"));
        add(&mut s, Message::user("second question"));
        add(&mut s, Message::assistant_text("second answer"));
        let mut view = View::new(&s);
        view.key(press(KeyCode::Up, KeyModifiers::NONE));
        let Outcome::Done(choice) = view.key(press(KeyCode::Enter, KeyModifiers::NONE)) else { panic!("should choose") };
        assert_eq!(choice.go_to, Some(Some(1)));
        assert_eq!(choice.draft.as_deref(), Some("second question"));
        // Enter on the current point does nothing.
        let mut view = View::new(&s);
        assert!(matches!(view.key(press(KeyCode::Enter, KeyModifiers::NONE)), Outcome::Stay));
        assert_eq!(view.notice, "Already at this point.");
    }

    #[test]
    fn filters_and_search_narrow_the_rows() {
        let mut s = session();
        add(&mut s, Message::user("look at the logs"));
        let mut call = Message::assistant_text("");
        call.tool_calls.push(crate::llm::ToolCall { id: "c1".into(), name: "bash".into(), arguments: r#"{"command":"tail log"}"#.into() });
        add(&mut s, call);
        add(&mut s, Message::tool("c1", "lines"));
        add(&mut s, Message::assistant_text("the logs are fine"));
        let mut view = View::new(&s);
        let roles = |v: &View| v.rows().iter().map(|r| v.items[r.node].role).collect::<Vec<_>>();
        assert_eq!(roles(&view), vec!["user", "assistant", "assistant"]);
        assert_eq!(view.items[1].text, "[bash: tail log]");
        // Going to the call carries on after its result.
        view.leaf = Some(0);
        assert_eq!(view.past_results(1), 2);
        view.key(press(KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!(roles(&view), vec!["user", "assistant"]);
        // A reply that also called tools shows only what it said here.
        view.items[3].text = "the logs are fine [bash: grep]".into();
        assert_eq!(view.shown_text(3), "the logs are fine");
        view.key(press(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert_eq!(roles(&view), vec!["user", "assistant", "tool", "assistant"]);
        view.key(press(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(roles(&view), vec!["user"]);
        view.key(press(KeyCode::Char('d'), KeyModifiers::CONTROL));
        for c in "fine".chars() {
            view.key(press(KeyCode::Char(c), KeyModifiers::NONE));
        }
        assert_eq!(view.rows().iter().map(|r| r.node).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn a_label_is_handed_back_and_shown() {
        let mut s = session();
        add(&mut s, Message::user("question"));
        let mut view = View::new(&s);
        view.key(press(KeyCode::Char('L'), KeyModifiers::SHIFT));
        for c in "start".chars() {
            view.key(press(KeyCode::Char(c), KeyModifiers::NONE));
        }
        view.key(press(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(view.label_of(0).map(|l| l.0.as_str()), Some("start"));
        view.key(press(KeyCode::Char('l'), KeyModifiers::CONTROL));
        assert_eq!(view.rows().len(), 1);
        let Outcome::Done(choice) = view.key(press(KeyCode::Esc, KeyModifiers::NONE)) else { panic!("should close") };
        assert_eq!(choice.labels, vec![(0, "start".to_string())]);
        assert_eq!(choice.go_to, None);
    }

    #[test]
    fn folding_hides_a_branch() {
        let mut s = session();
        add(&mut s, Message::user("q"));
        add(&mut s, Message::assistant_text("a"));
        add(&mut s, Message::user("x"));
        s.leaf = Some(1);
        add(&mut s, Message::user("y"));
        add(&mut s, Message::assistant_text("b"));
        let mut view = View::new(&s);
        view.selected = view.rows().iter().position(|r| r.node == 3).unwrap();
        view.key(press(KeyCode::Left, KeyModifiers::CONTROL));
        let rows = view.rows();
        assert!(rows.iter().any(|r| r.node == 3 && r.folded));
        assert!(!rows.iter().any(|r| r.node == 4));
        // A search still finds what is folded away.
        view.query = "b".into();
        assert!(view.rows().iter().any(|r| r.node == 4));
        view.query.clear();
        view.key(press(KeyCode::Right, KeyModifiers::CONTROL));
        assert!(view.rows().iter().any(|r| r.node == 4));
    }

    #[test]
    fn ctrl_arrows_step_through_the_users_messages_without_branches() {
        let mut s = session();
        for (q, a) in [("one", "a1"), ("two", "a2"), ("three", "a3")] {
            add(&mut s, Message::user(q));
            add(&mut s, Message::assistant_text(a));
        }
        let mut view = View::new(&s);
        let at = |v: &View| v.rows()[v.selected].node;
        assert_eq!(at(&view), 5);
        view.key(press(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(at(&view), 4);
        view.key(press(KeyCode::Left, KeyModifiers::ALT));
        assert_eq!(at(&view), 2);
        view.key(press(KeyCode::Char('b'), KeyModifiers::ALT));
        assert_eq!(at(&view), 0);
        view.key(press(KeyCode::Char('f'), KeyModifiers::ALT));
        assert_eq!(at(&view), 2);
        view.key(press(KeyCode::Right, KeyModifiers::CONTROL));
        assert_eq!(at(&view), 4);
        view.key(press(KeyCode::Right, KeyModifiers::CONTROL));
        assert_eq!(at(&view), 5);
        // Nothing to fold in a single line of steps but its root.
        view.selected = 1;
        view.key(press(KeyCode::Left, KeyModifiers::CONTROL));
        assert!(!view.rows().iter().any(|r| r.folded));
        // Enter on one of them writes it again.
        view.selected = view.rows().iter().position(|r| r.node == 2).unwrap();
        let Outcome::Done(choice) = view.key(press(KeyCode::Enter, KeyModifiers::NONE)) else { panic!("should choose") };
        assert_eq!(choice.draft.as_deref(), Some("two"));
        assert_eq!(choice.go_to, Some(Some(1)));
    }
}

//! Plain-text scrollback kept on the backend for each session.
//!
//! The terminal view (xterm.js) owns the real screen state. This buffer is a
//! simplified line model, without escape sequences, used for things the backend
//! must read without asking the UI: the AI assistant's context and the MCP
//! `read_session` / `search_session` tools. It handles the common cases
//! (newlines, carriage-return overwrites, backspace, tabs, erase-in-line) but is
//! not a full screen emulator, so full-screen apps such as vim or htop will
//! look rough here.

use std::collections::VecDeque;

use vte::{Params, Parser, Perform};

/// Hard ceiling on stored scrollback lines per session.
pub const MAX_SCROLLBACK_LINES: usize = 100_000;
/// Hard ceiling on characters in a single line, preventing OOM from repeated
/// CSI Cursor Forward (`C`) sequences or unbounded output without newlines.
const MAX_LINE_LEN: usize = 8192;
/// Shrink `current` back down after committing unusually long lines.
const SHRINK_THRESHOLD: usize = 4096;

pub struct Scrollback {
    parser: Parser,
    state: LineState,
}

struct LineState {
    lines: VecDeque<String>,
    current: Vec<char>,
    col: usize,
    max_lines: usize,
    /// Total lines ever committed; used as a stable marker for "lines since".
    total: u64,
}

impl Scrollback {
    pub fn new(max_lines: usize) -> Self {
        Self {
            parser: Parser::new(),
            state: LineState {
                lines: VecDeque::new(),
                current: Vec::new(),
                col: 0,
                max_lines: max_lines.clamp(1, MAX_SCROLLBACK_LINES),
                total: 0,
            },
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.state, bytes);
    }

    /// The last `n` lines, including the current partial line if it has text.
    pub fn tail(&self, n: usize) -> Vec<String> {
        if n == 0 {
            return Vec::new();
        }
        let cur = self.state.current_line();
        let has_cur = !cur.is_empty();
        let want_committed = n.saturating_sub(usize::from(has_cur));
        let skip = self.state.lines.len().saturating_sub(want_committed);
        let mut out: Vec<String> = self.state.lines.iter().skip(skip).cloned().collect();
        if has_cur {
            out.push(cur);
        }
        out
    }

    /// Marker for "now"; pass it to [`Scrollback::since`] later.
    pub fn marker(&self) -> u64 {
        self.state.total
    }

    /// Lines committed after `marker`, plus the marker to use next time. Lines
    /// that have already scrolled out of the buffer are skipped.
    pub fn since(&self, marker: u64) -> (Vec<String>, u64) {
        let total = self.state.total;
        let oldest = total - self.state.lines.len() as u64;
        let from = marker.max(oldest).min(total);
        let skip = (from - oldest) as usize;
        let lines = self.state.lines.iter().skip(skip).cloned().collect();
        (lines, total)
    }

    /// Case-insensitive substring search. Returns (line number, text) pairs,
    /// where the line number is absolute (comparable with markers).
    pub fn search(&self, needle: &str, limit: usize) -> Vec<(u64, String)> {
        if limit == 0 {
            return Vec::new();
        }
        let needle = needle.to_lowercase();
        let oldest = self.state.total - self.state.lines.len() as u64;
        let mut hits: Vec<(u64, String)> = self
            .state
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.to_lowercase().contains(&needle))
            .take(limit)
            .map(|(i, l)| (oldest + i as u64, l.clone()))
            .collect();
        if hits.len() < limit {
            let cur = self.state.current_line();
            if !cur.is_empty() && cur.to_lowercase().contains(&needle) {
                hits.push((self.state.total, cur));
            }
        }
        hits
    }

    pub fn len(&self) -> usize {
        self.state.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.state.lines.is_empty() && self.state.current.is_empty()
    }
}

impl LineState {
    fn current_line(&self) -> String {
        let s: String = self.current.iter().collect();
        s.trim_end().to_string()
    }

    fn commit(&mut self) {
        let line = self.current_line();
        self.lines.push_back(line);
        if self.lines.len() > self.max_lines {
            self.lines.pop_front();
        }
        self.total += 1;
        self.current.clear();
        if self.current.capacity() > SHRINK_THRESHOLD {
            self.current.shrink_to(SHRINK_THRESHOLD);
        }
        self.col = 0;
    }

    fn put(&mut self, c: char) {
        if self.col >= MAX_LINE_LEN {
            return;
        }
        if self.col < self.current.len() {
            self.current[self.col] = c;
        } else {
            while self.current.len() < self.col {
                self.current.push(' ');
            }
            self.current.push(c);
        }
        self.col = self.col.saturating_add(1);
    }
}

impl Perform for LineState {
    fn print(&mut self, c: char) {
        self.put(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.commit(),
            b'\r' => self.col = 0,
            0x08 => self.col = self.col.saturating_sub(1),
            b'\t' => {
                let next = (self.col / 8)
                    .saturating_add(1)
                    .saturating_mul(8)
                    .min(MAX_LINE_LEN);
                while self.col < next {
                    self.put(' ');
                }
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore || !intermediates.is_empty() {
            return;
        }
        let first = params
            .iter()
            .next()
            .and_then(|p| p.first().copied())
            .unwrap_or(0) as usize;
        match action {
            // Erase in line: 0 = to end, 1 = to start, 2 = whole line.
            'K' => match first {
                0 => self.current.truncate(self.col),
                1 => {
                    for c in self.current.iter_mut().take(self.col.saturating_add(1)) {
                        *c = ' ';
                    }
                }
                _ => self.current.clear(),
            },
            // Cursor forward / back / to column.
            'C' => self.col = self.col.saturating_add(first.max(1)).min(MAX_LINE_LEN),
            'D' => self.col = self.col.saturating_sub(first.max(1)),
            'G' => self.col = first.max(1).saturating_sub(1).min(MAX_LINE_LEN),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colors_and_splits_lines() {
        let mut sb = Scrollback::new(100);
        sb.feed(b"\x1b[31mred\x1b[0m text\r\nsecond line\r\npartial");
        assert_eq!(sb.tail(10), vec!["red text", "second line", "partial"]);
    }

    #[test]
    fn carriage_return_overwrites() {
        let mut sb = Scrollback::new(100);
        sb.feed(b"progress 10%\rprogress 99%\r\n");
        assert_eq!(sb.tail(10), vec!["progress 99%"]);
    }

    #[test]
    fn caps_lines_and_tracks_markers() {
        let mut sb = Scrollback::new(3);
        let m0 = sb.marker();
        for i in 0..5 {
            sb.feed(format!("line {i}\n").as_bytes());
        }
        assert_eq!(sb.len(), 3);
        let (lines, m1) = sb.since(m0);
        assert_eq!(lines, vec!["line 2", "line 3", "line 4"]);
        sb.feed(b"line 5\n");
        assert_eq!(sb.since(m1).0, vec!["line 5"]);
    }

    #[test]
    fn search_is_case_insensitive() {
        let mut sb = Scrollback::new(100);
        sb.feed(b"ok\nERROR: disk full\nok\n");
        assert_eq!(sb.search("error", 10), vec![(1, "ERROR: disk full".into())]);
    }

    #[test]
    fn backspace_and_erase() {
        let mut sb = Scrollback::new(100);
        sb.feed(b"abc\x08\x1b[Kd\n");
        assert_eq!(sb.tail(1), vec!["abd"]);
    }

    #[test]
    fn bounds_csi_cursor_forward_and_ignores_private_csi() {
        let mut sb = Scrollback::new(100);
        // Repeated huge CSI C sequences must not OOM or exceed MAX_LINE_LEN.
        for _ in 0..10 {
            sb.feed(b"\x1b[65535C");
        }
        sb.feed(b"X\n");
        let last = sb.tail(1);
        assert!(last[0].len() <= MAX_LINE_LEN);

        // Private CSI `?2K` must be ignored instead of erasing the line.
        sb.feed(b"keep\x1b[?2Kme");
        assert_eq!(sb.tail(1), vec!["keepme"]);
        assert_eq!(sb.search("keepme", 10).len(), 1);
        assert!(sb.tail(0).is_empty());
    }
}

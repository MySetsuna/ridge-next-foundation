//! Remote terminal view adapter (CHG-070, remote increment 7).
//!
//! Inspection boundary: zgx `Terminal::input(text)` types into the pane's
//! own PTY; there is no output-injection surface for a remote byte stream.
//! So controller output mounts through this adapter into a read-only panel
//! view instead: ANSI escape sequences are stripped, UTF-8 is decoded
//! incrementally across chunk boundaries, CR/BS keep their terminal
//! meaning on the current line, and the scrollback is bounded with an
//! explicit dropped-line counter (never silent loss — the counter is
//! projected). Input goes the other way as whole lines the frontend sends
//! back through the controller channel.

/// Default retained lines for the panel's read-only remote view.
pub const DEFAULT_VIEW_LINES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTerminalView {
    lines: Vec<String>,
    current: Vec<char>,
    cursor: usize,
    /// Incomplete UTF-8 tail carried across chunks.
    pending: Vec<u8>,
    /// Escape-sequence parser state carried across chunks.
    escape: Escape,
    max_lines: usize,
    dropped_lines: usize,
    total_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escape {
    None,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl Default for RemoteTerminalView {
    fn default() -> Self {
        Self::new(DEFAULT_VIEW_LINES)
    }
}

impl RemoteTerminalView {
    pub fn new(max_lines: usize) -> Self {
        Self {
            lines: Vec::new(),
            current: Vec::new(),
            cursor: 0,
            pending: Vec::new(),
            escape: Escape::None,
            max_lines: max_lines.max(1),
            dropped_lines: 0,
            total_bytes: 0,
        }
    }

    pub fn dropped_lines(&self) -> usize {
        self.dropped_lines
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Feed one decrypted controller chunk. Bytes are accounted, never
    /// silently dropped: overflow lines increment `dropped_lines`.
    pub fn push(&mut self, bytes: &[u8]) {
        self.total_bytes += bytes.len();
        let mut buf = std::mem::take(&mut self.pending);
        buf.extend_from_slice(bytes);
        // Decode the longest valid UTF-8 prefix; keep an incomplete tail.
        let (text, rest) = match std::str::from_utf8(&buf) {
            Ok(text) => (text.to_string(), Vec::new()),
            Err(err) => {
                let valid = err.valid_up_to();
                let text = String::from_utf8_lossy(&buf[..valid]).into_owned();
                match err.error_len() {
                    // Incomplete sequence at the end: carry it over.
                    None => (text, buf[valid..].to_vec()),
                    // Invalid byte: replace it (counted in total_bytes)
                    // and keep decoding the remainder lossily.
                    Some(_) => {
                        (format!("{text}{}", String::from_utf8_lossy(&buf[valid..])), Vec::new())
                    }
                }
            }
        };
        self.pending = rest;
        for ch in text.chars() {
            self.push_char(ch);
        }
    }

    fn push_char(&mut self, ch: char) {
        match self.escape {
            Escape::Esc => {
                self.escape = match ch {
                    '[' => Escape::Csi,
                    ']' => Escape::Osc,
                    _ => Escape::None,
                };
                return;
            }
            Escape::Csi => {
                // CSI ends at a final byte 0x40..=0x7e.
                if ('\u{40}'..='\u{7e}').contains(&ch) {
                    self.escape = Escape::None;
                }
                return;
            }
            Escape::Osc => {
                if ch == '\u{7}' {
                    self.escape = Escape::None;
                } else if ch == '\u{1b}' {
                    self.escape = Escape::OscEsc;
                }
                return;
            }
            Escape::OscEsc => {
                self.escape = Escape::None;
                return;
            }
            Escape::None => {}
        }
        match ch {
            '\u{1b}' => self.escape = Escape::Esc,
            '\n' => {
                let line: String = std::mem::take(&mut self.current).into_iter().collect();
                self.cursor = 0;
                self.lines.push(line);
                while self.lines.len() > self.max_lines {
                    self.lines.remove(0);
                    self.dropped_lines += 1;
                }
            }
            // CR returns the cursor to column 0; following text
            // overwrites, a bare CR before LF keeps the line intact.
            '\r' => self.cursor = 0,
            '\u{8}' | '\u{7f}' => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    if self.cursor < self.current.len() {
                        self.current.remove(self.cursor);
                    }
                }
            }
            '\t' => {
                for _ in 0..4 {
                    self.put(' ');
                }
            }
            c if c.is_control() => {}
            c => self.put(c),
        }
    }

    fn put(&mut self, c: char) {
        if self.cursor < self.current.len() {
            self.current[self.cursor] = c;
        } else {
            self.current.push(c);
        }
        self.cursor += 1;
    }

    /// Rendered text for the read-only view (pure projection).
    pub fn render(&self) -> String {
        let mut out = String::new();
        if self.dropped_lines > 0 {
            out.push_str(&format!("…（已滚动丢弃 {} 行，计数诚实）\n", self.dropped_lines));
        }
        for line in &self.lines {
            out.push_str(line);
            out.push('\n');
        }
        out.extend(self.current.iter());
        out
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.current.is_empty()
    }
}

/// Encode one frontend input line for the controller channel: the line
/// plus CR, as a terminal expects. Empty input sends a bare CR (Enter).
pub fn encode_input_line(line: &str) -> Vec<u8> {
    let mut bytes = line.as_bytes().to_vec();
    bytes.push(b'\r');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_keeps_text() {
        let mut view = RemoteTerminalView::default();
        view.push(b"\x1b[32mhello\x1b[0m world\r\n");
        view.push(b"\x1b]0;window title\x07prompt> ");
        assert_eq!(view.render(), "hello world\nprompt> ");
    }

    #[test]
    fn cr_overwrites_and_backspace_edits_current_line() {
        let mut view = RemoteTerminalView::default();
        view.push(b"progress 10%\rprogress 100%\n");
        view.push("abc\u{8}d".as_bytes());
        assert_eq!(view.render(), "progress 100%\nabd");
    }

    #[test]
    fn utf8_split_across_chunks_is_carried() {
        let mut view = RemoteTerminalView::default();
        let bytes = "中文输出\n".as_bytes();
        view.push(&bytes[..4]); // splits the second character
        view.push(&bytes[4..]);
        assert_eq!(view.render(), "中文输出\n");
        assert_eq!(view.total_bytes(), bytes.len());
    }

    #[test]
    fn bounded_scrollback_counts_dropped_lines() {
        let mut view = RemoteTerminalView::new(2);
        view.push(b"one\ntwo\nthree\n");
        assert_eq!(view.dropped_lines(), 1);
        let rendered = view.render();
        assert!(rendered.contains("丢弃 1 行"));
        assert!(rendered.contains("two\nthree\n"));
        assert!(!rendered.contains("one"));
    }

    #[test]
    fn input_line_encoding_appends_cr() {
        assert_eq!(encode_input_line("ls -la"), b"ls -la\r");
        assert_eq!(encode_input_line(""), b"\r");
    }
}

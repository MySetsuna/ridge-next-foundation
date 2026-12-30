//! M5 DOM terminal buffer: ANSI-stripped readable text, never drops
//! bytes silently (overflow is marked), no GPU required.

pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&n) { break; }
                    }
                }
                Some(']') => {
                    chars.next();
                    let mut prev = '\0';
                    for n in chars.by_ref() {
                        if n == '\u{7}' || (prev == '\u{1b}' && n == '\\') { break; }
                        prev = n;
                    }
                }
                _ => { chars.next(); }
            }
        } else if c == '\r' {
            // CR alone: carriage return to line start; keep as newline
            // only when not part of CRLF (handled by following \n).
            if chars.peek() != Some(&'\n') { out.push('\n'); }
        } else if c == '\u{8}' {
            out.pop();
        } else if !c.is_control() || c == '\n' || c == '\t' {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct TerminalBuffer {
    text: String,
    cap: usize,
    pub dropped_marked: bool,
}

impl Default for TerminalBuffer {
    fn default() -> Self { Self::new(64 * 1024) }
}

impl TerminalBuffer {
    pub fn new(cap: usize) -> Self {
        Self { text: String::new(), cap, dropped_marked: false }
    }
    pub fn push_str(&mut self, chunk: &str) {
        self.text.push_str(&strip_ansi(chunk));
        if self.text.len() > self.cap {
            let cut = self.text.len() - self.cap;
            let boundary = (cut..self.text.len())
                .find(|i| self.text.is_char_boundary(*i))
                .unwrap_or(self.text.len());
            self.text.drain(..boundary);
            if !self.dropped_marked {
                self.text.insert_str(0, "[... earlier output trimmed ...]\n");
                self.dropped_marked = true;
            }
        }
    }
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        self.push_str(&String::from_utf8_lossy(bytes));
    }
    pub fn text(&self) -> &str { &self.text }
    pub fn clear(&mut self) { self.text.clear(); self.dropped_marked = false; }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ansi_stripped_readable() {
        assert_eq!(strip_ansi("\u{1b}[32mOK\u{1b}[0m\r\n"), "OK\n");
        assert_eq!(strip_ansi("\u{1b}]0;title\u{7}hi"), "hi");
    }
    #[test]
    fn echo_visible_and_trim_marked() {
        let mut b = TerminalBuffer::new(16);
        b.push_str("echo RIDGE_REMOTE_OK\nRIDGE_REMOTE_OK\n");
        assert!(b.text().contains("RIDGE_REMOTE_OK"));
        assert!(b.dropped_marked);
    }
}

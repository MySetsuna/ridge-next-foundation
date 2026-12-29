//! Terminal boundary placeholder. No parser, renderer, PTY owner or zgx dependency.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerminalSize {
    pub columns: u16,
    pub rows: u16,
}
impl TerminalSize {
    pub const fn new(columns: u16, rows: u16) -> Self {
        Self { columns, rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_size_keeps_columns_and_rows_distinct() {
        let size = TerminalSize::new(120, 40);
        assert_eq!(size.columns, 120);
        assert_eq!(size.rows, 40);
        assert_ne!(size, TerminalSize::new(40, 120));
    }
}

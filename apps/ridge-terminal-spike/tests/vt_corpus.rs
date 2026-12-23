//! M00 minimum PTY matrix, session level: the same engine the spike renders
//! with (`zgx-terminal` replay sessions, no PTY) fed the sequences a terminal
//! must honour. End-to-end PTY behavior stays in
//! `scripts/windows-terminal-spike.ps1`; this corpus pins the VT semantics.
use zgx_terminal::{
    GridSize, Session, SessionOptions,
    alacritty_terminal::{
        grid::Dimensions,
        index::{Column, Line},
        term::TermMode,
    },
};

fn session() -> Session {
    Session::replay(&SessionOptions::default(), GridSize::new(120, 30), || {})
}

fn cell(session: &Session, line: i32, column: usize) -> String {
    let term = session.term();
    let grid = term.grid();
    grid[Line(line)][Column(column)].c.to_string()
}

fn cell_flags(session: &Session, line: i32, column: usize) -> String {
    let term = session.term();
    let grid = term.grid();
    format!("{:?}", grid[Line(line)][Column(column)].flags)
}

fn cell_fg(session: &Session, line: i32, column: usize) -> String {
    let term = session.term();
    let grid = term.grid();
    format!("{:?}", grid[Line(line)][Column(column)].fg)
}

/// SGR: a named colour and a truecolor colour reach the cells they style,
/// and a reset puts the default back.
#[test]
fn sgr_colour_reaches_the_cells() {
    let session = session();
    session.feed(b"\x1b[31mred\x1b[0m \x1b[38;2;12;34;56mrgb\x1b[0m");
    assert_eq!(cell(&session, 0, 0), "r");
    assert!(cell_fg(&session, 0, 0).contains("Red"), "named red: {}", cell_fg(&session, 0, 0));
    let reset_fg = cell_fg(&session, 0, 3);
    assert!(
        reset_fg.contains("Foreground") || reset_fg.contains("Default"),
        "reset default: {reset_fg}"
    );
    let truecolor = cell_fg(&session, 0, 4);
    assert!(
        truecolor.contains("12") && truecolor.contains("34") && truecolor.contains("56"),
        "truecolor rgb: {truecolor}"
    );
}

/// Cursor addressing writes where the program says, not after the last byte.
#[test]
fn cursor_move_overwrites_the_target_cell() {
    let session = session();
    session.feed(b"AAAA\x1b[1;3HX");
    assert_eq!(cell(&session, 0, 0), "A");
    assert_eq!(cell(&session, 0, 2), "X", "row1 column3 is line0 column2");
    assert_eq!(cell(&session, 0, 3), "A");
}

/// The alternate screen hides the main one and gives it back unchanged.
#[test]
fn alternate_screen_restores_the_main_screen() {
    let session = session();
    session.feed(b"main line");
    session.feed(b"\x1b[?1049h");
    assert!(session.term().mode().contains(TermMode::ALT_SCREEN), "alternate screen on");
    session.feed(b"\x1b[1;1Halt");
    assert_eq!(cell(&session, 0, 0), "a");
    session.feed(b"\x1b[?1049l");
    assert!(!session.term().mode().contains(TermMode::ALT_SCREEN), "alternate screen off");
    assert_eq!(cell(&session, 0, 0), "m", "main screen back");
}

/// A CJK character owns two cells: the glyph and a spacer, so the grid (and a
/// line editor's cursor) never drifts.
#[test]
fn cjk_character_takes_two_cells() {
    let session = session();
    session.feed("中x".as_bytes());
    assert_eq!(cell(&session, 0, 0), "中");
    assert!(
        cell_flags(&session, 0, 0).contains("WIDE_CHAR"),
        "wide flag: {}",
        cell_flags(&session, 0, 0)
    );
    assert!(
        cell_flags(&session, 0, 1).contains("WIDE_CHAR_SPACER"),
        "spacer flag: {}",
        cell_flags(&session, 0, 1)
    );
    assert_eq!(cell(&session, 0, 2), "x", "the next character after the pair");
}

/// Mouse reporting and bracketed paste are set and cleared by the modes a
/// program sends (the encoding of a click is covered upstream by
/// `zgx-terminal`'s `mouse_modes_decide_what_a_click_sends`).
#[test]
fn mouse_and_bracketed_paste_modes_toggle() {
    let session = session();
    session.feed(b"\x1b[?1000h\x1b[?2004h");
    {
        let term = session.term();
        let mode = term.mode();
        assert!(mode.contains(TermMode::MOUSE_REPORT_CLICK), "mouse on");
        assert!(mode.contains(TermMode::BRACKETED_PASTE), "paste on");
    }
    session.feed(b"\x1b[?1000l\x1b[?2004l");
    let term = session.term();
    let mode = term.mode();
    assert!(!mode.contains(TermMode::MOUSE_REPORT_CLICK), "mouse off");
    assert!(!mode.contains(TermMode::BRACKETED_PASTE), "paste off");
}

/// Scrollback is bounded at the session's configured10,000 lines however
/// much a flood writes.
#[test]
fn scrollback_stays_bounded() {
    let session = session();
    let mut flood = Vec::new();
    for line in 0..12_000 {
        use std::io::Write;
        writeln!(flood, "scroll line {line}").unwrap();
    }
    session.feed(&flood);
    let term = session.term();
    let grid = term.grid();
    assert_eq!(grid.screen_lines(), 30, "viewport height");
    assert!(grid.history_size() <= 10_000, "history bounded: {}", grid.history_size());
    assert!(grid.history_size() >= 9_000, "scrollback actually kept: {}", grid.history_size());
}

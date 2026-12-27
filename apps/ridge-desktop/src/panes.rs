//! Pane framework (`product-ux.md` §3.3/§3.7, settled CHG-019): floating
//! rounded tab strips over unified view-stack leaves, real terminal sessions,
//! view placeholders.
//!
//! The strip is custom rather than `zgx_components::tabs_with` because the
//! settled visual language demands floating pills (radius, margins, no strip
//! dividers, selected = background pill); drag reorder reuses the spike-proven
//! `on_drag` / `on_drop` payload pattern.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use ridge_core::layout::{HistoryMode, TabKind};
use ridge_ui::tokens as tok;
use zgx::{
    compose::{Context, prelude::*},
    input::{EventPhase, InputEvent, Key},
    reactive::Signal,
    scene::Color,
    terminal::{Terminal, TerminalColors, TerminalOptions, terminal},
};
use zgx_desktop::{TaskSpawner, WindowBounds};

pub type SelectTab = Rc<dyn Fn(String)>;
pub type CloseTabFn = Rc<dyn Fn(String)>;
/// A live terminal session: the controller plus its retained event
/// subscription — events (output/title/pwd/process) are both the shell's
/// diagnostics and the smoke script's PTY evidence.
pub struct Session {
    pub term: Terminal,
    _events: zgx::terminal::TerminalSubscription,
}
/// Live terminal sessions keyed by tab id; dropping a session ends its PTY
/// (plain shell close = kill, `product-ux.md` §3.3).
pub type Terminals = Rc<RefCell<HashMap<String, Session>>>;

/// One view-stack entry the UI shows (persisted as `TabRef`: id + kind).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiTab {
    pub id: String,
    pub kind: TabKind,
}

impl UiTab {
    pub fn terminal(id: impl Into<String>) -> Self {
        Self { id: id.into(), kind: TabKind::Terminal }
    }
    pub fn file(id: impl Into<String>) -> Self {
        Self { id: id.into(), kind: TabKind::File }
    }
}

/// The visible label for a persisted tab — `TabRef` stores no label, so it is
/// derived from id + kind the same way on save and restore.
pub fn label_for(tab: &UiTab) -> String {
    match (tab.kind, tab.id.as_str()) {
        (TabKind::Member, _) => "成员".to_string(),
        (TabKind::History, _) => "历史".to_string(),
        (TabKind::Terminal, id) => match id.strip_prefix("terminal-") {
            Some("1") => "pwsh".to_string(),
            Some(n) => format!("pwsh {n}"),
            None => id.to_string(),
        },
        (TabKind::File, "settings") => "设置".to_string(),
        (TabKind::File, "files") => "Files".to_string(),
        (TabKind::File, "search") => "搜索".to_string(),
        (TabKind::File, id) => std::path::Path::new(id)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| id.to_string()),
        (_, id) => id.to_string(),
    }
}

fn selected_bg(selected: Signal<String>, id: String) -> impl Fn() -> Styles {
    move || {
        if selected.get() == id {
            Styles::new().bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
        } else {
            Styles::new().bg(rgba(0x00000000))
        }
    }
}

/// Design-system §6 focus ring: 2px `color.accent.default` with a 2px offset.
pub fn focus_ring(style: Styles) -> Styles {
    style
        .outline_width(tok::focus::WIDTH as f32)
        .outline_color(rgb(tok_rgb(tok::color::ACCENT_DEFAULT)))
        .outline_offset(tok::focus::OFFSET as f32)
        // Fallback ring: zgx does not paint an outline from the focus variant
        // for plain containers, so the focus state also carries the 2px
        // accent border (CHG-048).
        .border(tok::focus::WIDTH as f32)
        .border_color(rgb(tok_rgb(tok::color::ACCENT_DEFAULT)))
}

/// Custom controls are a `div` + `on_click`, which only answers the pointer.
/// This adds Enter/Space activation so a focused control behaves like the
/// prototype's native button (design-system §6, CHG-035).
pub fn key_activate(view: View, action: Rc<dyn Fn()>) -> View {
    view.on_event(move |cx| {
        if cx.phase == EventPhase::Capture {
            return;
        }
        if let InputEvent::KeyDown { key, .. } = &cx.event {
            let activates = match key {
                Key::Enter => true,
                Key::Character(c) if c == " " => true,
                _ => false,
            };
            if activates {
                cx.prevent_default();
                action();
            }
        }
    })
}

/// A custom control with a self-managed focus ring (CHG-048).
///
/// zgx's `.focus()` style variant depends on its internal focus_visible flag
/// and does not paint a ring for plain containers, so the control tracks
/// `InputEvent::Focus` / `Blur` itself and paints the design-system focus ring
/// (2px color.accent.default) through a reactive style, and answers Enter /
/// Space with the same action as a pointer click.
pub fn focus_control(build: impl FnOnce() -> View + 'static, action: Rc<dyn Fn()>) -> View {
    component(move |cx| {
        let focused = cx.state(false);
        let on_focus = focused.clone();
        let on_blur = focused.clone();
        let style_state = focused.clone();
        let key_action = action.clone();
        let click_action = action;
        build()
            .focusable(true)
            .reactive_style(move || {
                if style_state.get() {
                    Styles::new()
                        .outline_width(tok::focus::WIDTH as f32)
                        .outline_color(rgb(tok_rgb(tok::color::ACCENT_DEFAULT)))
                        .outline_offset(tok::focus::OFFSET as f32)
                        .border(tok::focus::WIDTH as f32)
                        .border_color(rgb(tok_rgb(tok::color::ACCENT_DEFAULT)))
                } else {
                    Styles::new()
                }
            })
            .on_event(move |cx| match &cx.event {
                InputEvent::Focus => {
                    on_focus.set(true);
                }
                InputEvent::Blur => {
                    on_blur.set(false);
                }
                _ => {}
            })
            .on_event(move |cx| {
                if cx.phase == EventPhase::Capture {
                    return;
                }
                if let InputEvent::KeyDown { key, .. } = &cx.event {
                    let fires = match key {
                        Key::Enter => true,
                        Key::Character(c) if c == " " => true,
                        _ => false,
                    };
                    if fires {
                        cx.prevent_default();
                        key_action();
                    }
                }
            })
            .on_click(move || click_action())
    })
}

/// Pointer hover wash (`state.hover`), merged over a view's own styles.
pub fn hover_wash(style: Styles) -> Styles {
    style.bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
}

/// Pressed wash (`state.active`).
pub fn active_wash(style: Styles) -> Styles {
    style.bg(rgba(tok_rgb_alpha(tok::state::ACTIVE)))
}

/// `rgba(r,g,b,a)` token string → `0xRRGGBBAA`.
pub fn tok_rgb_alpha(token: &str) -> u32 {
    let inner = token.trim_start_matches("rgba(").trim_end_matches(')');
    let mut parts = inner.split(',').map(str::trim);
    let r = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let g = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let b = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let a = parts
        .next()
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u32)
        .unwrap_or(255);
    (r << 24) | (g << 16) | (b << 8) | a
}

/// `#rrggbb` token string → `0xRRGGBB`.
pub fn tok_rgb(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0)
}

/// `#rrggbb` token string → zgx `Color` (opaque).
fn hex_color(hex: &str) -> Color {
    let rgb = tok_rgb(hex);
    Color(((rgb >> 16) & 0xff) as u8, ((rgb >> 8) & 0xff) as u8, (rgb & 0xff) as u8, 255)
}

/// `rgba(r,g,b,a)` token string → zgx `Color`.
fn rgba_color(token: &str) -> Color {
    let argb = tok_rgb_alpha(token);
    Color(
        ((argb >> 24) & 0xff) as u8,
        ((argb >> 16) & 0xff) as u8,
        ((argb >> 8) & 0xff) as u8,
        (argb & 0xff) as u8,
    )
}

/// The terminal surface colors of design-system §1.4 (`terminal.*`).
///
/// The 16 ANSI entries, foreground/background, cursor and selection all come
/// from `ridge-ui::tokens` so the terminal matches the design authority and
/// follows the same single source as the chrome (CHG-033).
/// The §1.4 terminal surface colors, overlayed with a user theme's
/// `terminal.*` tokens when one is active (design-system §2.1). Any token the
/// theme leaves out keeps the design-system baseline value.
///
/// A selection background may be `rgba(...)` (the baseline) or `#rrggbb`;
/// both forms are accepted so a theme file can write either honestly.
pub fn terminal_colors_for(entry: Option<&ridge_core::settings::ThemeEntry>) -> TerminalColors {
    let pick = |token: &str, fallback: &str| -> String {
        entry
            .and_then(|theme| theme.colors.get(token))
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    };
    let selection = pick("terminal.selection.bg", tok::terminal::SELECTION_BG);
    TerminalColors {
        foreground: Some(hex_color(&pick("terminal.fg", tok::terminal::FG))),
        background: Some(hex_color(&pick("terminal.bg", tok::terminal::BG))),
        cursor: Some(hex_color(&pick("terminal.cursor", tok::terminal::CURSOR))),
        cursor_text: Some(hex_color(&pick("terminal.cursor-text", tok::terminal::CURSOR_TEXT))),
        selection_background: Some(if selection.trim_start().starts_with("rgba") {
            rgba_color(&selection)
        } else {
            hex_color(&selection)
        }),
        selection_foreground: None,
        ansi: std::array::from_fn(|index| {
            Some(hex_color(&pick(&format!("terminal.ansi.{index}"), tok::terminal::ANSI[index])))
        }),
    }
}

/// `#rrggbb` token string + opacity → `0xRRGGBBAA` (glass surfaces keep the
/// token's hue and take their translucency from the material/density rules).
pub fn tok_rgba(hex: &str, opacity: f32) -> u32 {
    let alpha = (opacity * 255.0).round().clamp(0.0, 255.0) as u32;
    (tok_rgb(hex) << 8) | alpha
}

// ---- CHG-040: the global scrollbar (§7.5) and signal-driven motion (§5) --

/// The slide distance of a panel transition, in px. The design system fixes
/// the durations and easings (§1.8) but not the distance; 8px keeps the move
/// perceptible without travelling (CHG-040 decision, recorded in the change).
pub(crate) const TRANSITION_SLIDE_PANEL_PX: f32 = 8.;
/// The remote slide-over's larger slide (it travels from the window edge).
pub(crate) const TRANSITION_SLIDE_REMOTE_PX: f32 = 24.;

/// The app-wide scrollbar look (design-system §7.5, CHG-040): zgx's own bar
/// on every platform (`platform: false` — no Windows arrows/widening, no
/// GNOME fade-in), an 8px fully-rounded thumb at rest and under the pointer,
/// no track fill. The thumb colours come from the theme tokens
/// `scrollbar.thumb` / `.active` (`register_ridge_theme` registers the
/// design-system alphas), so the bar follows the same authority as the rest
/// of the chrome.
pub fn scrollbar_style() -> zgx::compose::ScrollbarStyle {
    zgx::compose::ScrollbarStyle {
        platform: Some(false),
        thickness: Some(tok::scrollbar::THUMB_PX),
        active_thickness: Some(tok::scrollbar::THUMB_PX),
        track_fill: Some(false),
        active_color: Some(true),
        ..Default::default()
    }
}

/// A `scroll` view carrying the global scrollbar spec (§7.5).
pub fn ridge_scroll(offset: Signal<f32>) -> View {
    scroll(offset).scrollbar_style(scrollbar_style())
}

/// `motion.easing.standard` — `cubic-bezier(0.2, 0, 0, 1)` (§1.8).
pub fn ease_standard(t: f32) -> f32 {
    cubic_bezier(0.2, 0., 0., 1., t)
}

/// `motion.easing.exit` — `cubic-bezier(0.4, 0, 1, 1)` (§1.8).
pub fn ease_exit(t: f32) -> f32 {
    cubic_bezier(0.4, 0., 1., 1., t)
}

/// Evaluate `cubic-bezier(x1, y1, x2, y2)` (endpoints implicit 0,0/1,1) at
/// `t`: Newton's iteration on x with the derivative, clamped — the design
/// system's easings have monotone x, so it converges from `u = t`.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let x_at = |u: f32| -> f32 {
        let v = 1. - u;
        3. * v * v * u * x1 + 3. * v * u * u * x2 + u * u * u
    };
    let dx_at = |u: f32| -> f32 {
        let v = 1. - u;
        3. * v * v * x1 + 6. * v * u * (x2 - x1) + 3. * u * u * (1. - x2)
    };
    let y_at = |u: f32| -> f32 {
        let v = 1. - u;
        3. * v * v * u * y1 + 3. * v * u * u * y2 + u * u * u
    };
    let mut u = t;
    for _ in 0..12 {
        let err = x_at(u) - t;
        if err.abs() < 1e-6 {
            break;
        }
        let slope = dx_at(u);
        if slope.abs() < 1e-6 {
            break;
        }
        u = (u - err / slope).clamp(0., 1.);
    }
    y_at(u)
}

/// The fade pair at `progress`: the opacity, and the slide still remaining
/// (the rest of the translate). Pure so the transition math is unit-testable
/// without a reactive runtime.
pub(crate) fn transition_transform(progress: f32, slide: (f32, f32)) -> (f32, f32, f32) {
    let p = progress.clamp(0., 1.);
    (p, slide.0 * (1. - p), slide.1 * (1. - p))
}

/// One short, task-driven overlay transition (§5, CHG-040).
///
/// zgx exposes no CSS-style transition API (CHG-029 §10 review), so — like
/// the splash — a 16 ms ticker drives `progress`: `open` mounts at once and
/// fades/slides in over `motion.duration.base` with `motion.easing.standard`;
/// `close` reverses over `motion.duration.fast` with `motion.easing.exit` and
/// unmounts at zero. Runs are idempotent and a newer run supersedes a running
/// one (generation ticket). Under the system reduced-motion preference both
/// directions complete instantly — the state change itself is never omitted
/// (§5).
#[derive(Clone)]
pub struct Transition {
    mounted: Signal<bool>,
    progress: Signal<f32>,
    ticket: Rc<Cell<u32>>,
    reduced: Rc<dyn Fn() -> bool>,
    tasks: TaskSpawner,
    slide: (f32, f32),
}

impl Transition {
    /// `mounted`/`progress` are created by the caller (`ui.signal` in the
    /// shell, `cx.state` in a component) so they outlive renders. An
    /// initially-open transition (restored layout) starts completed — no
    /// startup animation.
    pub fn new(
        mounted: Signal<bool>,
        progress: Signal<f32>,
        tasks: TaskSpawner,
        reduced: Rc<dyn Fn() -> bool>,
        slide: (f32, f32),
    ) -> Self {
        let open = mounted.get();
        if open {
            progress.set(1.);
        }
        Self { mounted, progress, ticket: Rc::new(Cell::new(0)), reduced, tasks, slide }
    }

    /// Whether the view is mounted — true through a closing fade, false only
    /// once it has unmounted (or was never shown).
    pub fn is_open(&self) -> bool {
        self.mounted.get()
    }

    /// The mount signal a shell `switch` keys on.
    pub fn mounted(&self) -> Signal<bool> {
        self.mounted.clone()
    }

    /// Appear: mount immediately, then fade/slide in.
    pub fn open(&self) {
        self.run(true);
    }

    /// Disappear: fade/slide out, then unmount.
    pub fn close(&self) {
        self.run(false);
    }

    fn run(&self, open: bool) {
        let my = self.ticket.get() + 1;
        self.ticket.set(my);
        let target = if open { 1. } else { 0. };
        if (self.reduced)() {
            self.progress.set(target);
            self.mounted.set(open);
            return;
        }
        let from = self.progress.get();
        if from == target && self.mounted.get() == open {
            return;
        }
        if open {
            self.mounted.set(true);
        }
        let duration_ms =
            if open { tok::motion::DURATION_BASE_MS } else { tok::motion::DURATION_FAST_MS } as f32;
        let ease: fn(f32) -> f32 = if open { ease_standard } else { ease_exit };
        let progress = self.progress.clone();
        let mounted = self.mounted.clone();
        let ticket = self.ticket.clone();
        let tasks = self.tasks.clone();
        tasks.spawn(async move {
            let start = std::time::Instant::now();
            loop {
                zgx::timer::sleep(Duration::from_millis(16)).await;
                if ticket.get() != my {
                    return;
                }
                let t = (start.elapsed().as_secs_f32() * 1000. / duration_ms).min(1.);
                progress.set(from + (target - from) * ease(t));
                if t >= 1. {
                    break;
                }
            }
            if !open {
                mounted.set(false);
            }
        });
    }

    /// The reactive styles to spread over the transitioning view: opacity
    /// plus the rest of its slide. A compositor-only change (§5: translation
    /// and opacity queue composition work, not layout or paint).
    pub fn style(&self) -> impl Fn() -> Styles + 'static {
        let progress = self.progress.clone();
        let slide = self.slide;
        move || {
            let (opacity, dx, dy) = transition_transform(progress.get(), slide);
            Styles::new().opacity(opacity).translate(dx, dy)
        }
    }

    /// `view` with this transition's styles applied.
    pub fn wrap(&self, view: View) -> View {
        view.reactive_style(self.style())
    }
}

/// Ellipsize a cwd to its tail — the header shows a collapsed path.
fn collapse_pwd(pwd: &str) -> String {
    if pwd.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = pwd.chars().collect();
    if chars.len() <= 30 {
        return pwd.to_string();
    }
    let tail: String = chars[chars.len() - 24..].iter().collect();
    format!("…{tail}")
}

/// The pane-header title row (`design-system.md` §7-2, CHG-019): bound to the
/// active pane's `TerminalState` — wide windows show `title · cwd` (the title
/// is the real OSC title, falling back to the foreground process name); at
/// narrow widths (≤ 1180px) a real OSC title wins, otherwise the process name
/// yields and the cwd stays. An empty state renders nothing — never a fake
/// label. The agent-running badge is honestly deferred to the E-series
/// registry (state honesty, invariant 7).
pub fn pane_title_row(
    selected: Signal<String>,
    terminals: Terminals,
    window_bounds: Signal<WindowBounds>,
) -> View {
    text_signal(move || {
        let id = selected.get();
        if id.is_empty() {
            return String::new();
        }
        let map = terminals.borrow();
        let Some(session) = map.get(&id) else {
            return String::new();
        };
        let term = session.term.clone();
        drop(map);
        let state = term.state();
        let snapshot = state.get();
        let has_osc = !snapshot.title.is_empty();
        let title = if has_osc { snapshot.title.clone() } else { snapshot.process.clone() };
        let pwd = collapse_pwd(&snapshot.pwd);
        let narrow = window_bounds.get().size.0 <= 1180;
        if narrow {
            if has_osc { title } else { pwd }
        } else {
            match (title.is_empty(), pwd.is_empty()) {
                (true, true) => String::new(),
                (true, false) => pwd,
                (false, true) => title,
                (false, false) => format!("{title} · {pwd}"),
            }
        }
    })
    .text_size(tok::font::UI_SIZE_XS as f32)
    .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
    .max_w(320.)
    .truncate()
}

/// The floating tab strip: pill tabs with margins over the 28px pane header
/// (CHG-019: no strip dividers, no active underline — selection is a
/// background pill; tabs drag along the strip to reorder).
pub fn tab_strip(
    tabs: Signal<Vec<UiTab>>,
    selected: Signal<String>,
    on_select: SelectTab,
    on_close: CloseTabFn,
    trailing: Option<View>,
) -> View {
    let key_tabs = tabs.clone();
    let item_tabs = tabs.clone();
    let new_tab_tabs = tabs.clone();
    let new_tab_selected = selected.clone();
    let strip = row()
        .w_full()
        .h(tok::chrome::TAB_HEIGHT as f32)
        .px(tok::space::S3 as f32)
        .gap(tok::space::S2 as f32)
        .items_center()
        .flex_nowrap()
        .overflow_hidden()
        .child(keyed(
            move || key_tabs.get().iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
            move |id: String, _cx: &mut Context| {
                let lookup_tabs = item_tabs.clone();
                let select_tabs = item_tabs.clone();
                let drop_tabs = item_tabs.clone();
                let style_selected = selected.clone();
                let click_selected = selected.clone();
                let close_selected = selected.clone();
                let close_fn = on_close.clone();
                let select_fn = on_select.clone();
                let label = lookup_tabs
                    .with_untracked(|list| list.iter().find(|tab| tab.id == id).map(label_for))
                    .unwrap_or_else(|| id.clone());
                let kind = lookup_tabs
                    .with_untracked(|list| list.iter().find(|tab| tab.id == id).map(|tab| tab.kind))
                    .unwrap_or(TabKind::Terminal);
                let icon_path = match kind {
                    TabKind::Terminal => crate::ui::ICON_TERMINAL,
                    TabKind::File => crate::ui::ICON_FILE,
                    TabKind::Chat => crate::ui::ICON_CHAT,
                    _ => crate::ui::ICON_PEOPLE,
                };
                let drag_id = id.clone();
                let drop_id = id.clone();
                let close_id = id.clone();
                let select_id = id.clone();
                // Shared pointer/keyboard actions (CHG-035): select and close
                // keep one semantics for click and Enter/Space.
                let select_action: Rc<dyn Fn()> = {
                    let on_select = select_fn.clone();
                    let tabs = select_tabs.clone();
                    let selected = click_selected.clone();
                    let id = select_id.clone();
                    Rc::new(move || {
                        // A bubbled click after close must not reselect a
                        // tab that no longer exists.
                        if tabs.with_untracked(|list| list.iter().any(|tab| tab.id == id)) {
                            selected.set(id.clone());
                            on_select(id.clone());
                        }
                    })
                };
                let close_action: Rc<dyn Fn()> = {
                    let on_close = close_fn.clone();
                    let tabs_for_check = select_tabs.clone();
                    let selected = close_selected.clone();
                    let id = close_id.clone();
                    Rc::new(move || {
                        on_close(id.clone());
                        // If the closed tab was selected, fall back to a
                        // neighbour (target runs before bubble).
                        let still = tabs_for_check
                            .with_untracked(|list| list.iter().any(|tab| tab.id == id));
                        if !still && selected.with_untracked(|s| *s == id) {
                            let neighbour = tabs_for_check
                                .with_untracked(|list| list.first().map(|tab| tab.id.clone()));
                            if let Some(next) = neighbour {
                                selected.set(next);
                            }
                        }
                    })
                };
                let select_key = select_action.clone();
                key_activate(
                    row()
                        .id(format!("tab-{id}"))
                        .h(24.)
                        .px(tok::space::S4 as f32)
                        .gap(tok::space::S3 as f32)
                        .items_center()
                        .rounded(tok::radius::MD as f32)
                        .reactive_style(selected_bg(style_selected.clone(), id.clone()))
                        .hover(hover_wash)
                        .focusable(true)
                        .focus(focus_ring)
                        .child({
                            let selected = style_selected.clone();
                            let id = select_id.clone();
                            let label = label.clone();
                            switch(
                                move || selected.get() == id,
                                move |active: bool, _cx: &mut Context| {
                                    let color = tok_rgb(if active {
                                        tok::color::FG_DEFAULT
                                    } else {
                                        tok::color::FG_FAINT
                                    });
                                    row()
                                        .gap(tok::space::S3 as f32)
                                        .items_center()
                                        .child(crate::ui::icon(icon_path, 13.0, color))
                                        .child(
                                            text(label.clone())
                                                .text_size(tok::font::UI_SIZE_XS as f32)
                                                .text_color(rgb(color)),
                                        )
                                },
                            )
                        })
                        .child({
                            let selected = style_selected.clone();
                            let id = select_id.clone();
                            switch(
                                move || selected.get() == id,
                                move |active: bool, _cx: &mut Context| {
                                    if !active {
                                        return div();
                                    }
                                    let key = close_action.clone();
                                    let click = close_action.clone();
                                    key_activate(
                                        div()
                                            .id(format!("close-{close_id}"))
                                            .w(14.)
                                            .h(14.)
                                            .rounded(tok::radius::SM as f32)
                                            .items_center()
                                            .child(crate::ui::close_icon())
                                            .hover(hover_wash)
                                            .focusable(true)
                                            .focus(focus_ring)
                                            .on_click(move || click()),
                                        key,
                                    )
                                },
                            )
                        })
                        .on_click(move || select_action())
                        .on_drag(move || drag_id.clone())
                        .drag_preview(|dragged: &String| {
                            div()
                                .px(tok::space::S4 as f32)
                                .py(tok::space::S2 as f32)
                                .rounded(tok::radius::MD as f32)
                                .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                                .child(
                                    text(dragged.clone()).text_size(tok::font::UI_SIZE_XS as f32),
                                )
                        })
                        .on_drop(move |dragged: &String, _| {
                            if dragged == &drop_id {
                                return;
                            }
                            drop_tabs.update(|list| {
                                let Some(from) = list.iter().position(|tab| tab.id == *dragged)
                                else {
                                    return;
                                };
                                let moved = list.remove(from);
                                let to = list
                                    .iter()
                                    .position(|tab| tab.id == drop_id)
                                    .unwrap_or(list.len());
                                list.insert(to, moved);
                            });
                        }),
                    select_key,
                )
            },
        ));
    let new_tabs = new_tab_tabs;
    let new_selected = new_tab_selected;
    let new_tab_action: Rc<dyn Fn()> = Rc::new(move || {
        let next = new_tabs.with_untracked(|list| {
            list.iter()
                .filter_map(|tab| {
                    tab.id.strip_prefix("terminal-").and_then(|n| n.parse::<u32>().ok())
                })
                .max()
                .unwrap_or(0)
                + 1
        });
        let id = format!("terminal-{next}");
        new_tabs.update(|list| list.push(UiTab::terminal(id.clone())));
        new_selected.set(id);
    });
    let strip = strip.child(focus_control(
        move || {
            div()
                .w(24.)
                .h(24.)
                .rounded(tok::radius::SM as f32)
                .items_center()
                .justify_center()
                .hover(hover_wash)
                .child(crate::ui::icon(crate::ui::ICON_PLUS, 12.0, tok_rgb(tok::color::FG_FAINT)))
        },
        new_tab_action,
    ));
    match trailing {
        Some(view) => strip.child(div().grow()).child(view),
        None => strip,
    }
}

fn placeholder(title: &str, note: &str) -> View {
    column()
        .w_full()
        .h_full()
        .gap(tok::space::S4 as f32)
        .justify_center()
        .items_center()
        .child(
            text(title)
                .text_size(tok::font::UI_SIZE_LG as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
        )
        .child(
            text(note)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
        )
}

/// Everything `leaf_content` needs beyond the tab signals: view state that
/// lives in the shell (created once, cloned per render).
#[derive(Clone)]
pub struct ViewSlots {
    pub root: PathBuf,
    pub expanded: Signal<HashSet<String>>,
    pub files_offset: Signal<f32>,
    pub search_offset: Signal<f32>,
    pub search_query: Signal<String>,
    pub search_hits: Signal<Vec<crate::views::SearchHit>>,
    pub search_submitted: Signal<String>,
    pub contents: Rc<RefCell<HashMap<String, Signal<String>>>>,
    pub on_open: Rc<dyn Fn(String)>,
    pub font_size: Signal<String>,
    pub scrollback: Signal<String>,
    pub font_family: Signal<String>,
    pub default_shell: Signal<String>,
    pub default_cwd: Signal<String>,
    /// Reactive window bounds — drives the narrow-width title rule (§7-2).
    pub window_bounds: Signal<WindowBounds>,
    /// The history three-mode choice (§7.4), shared by the panel page and
    /// the independent history pane so the two presentations stay one source.
    pub history_mode: Signal<HistoryMode>,
    /// Active theme picker state (design-system §2) plus the loaded theme
    /// entries the terminal colors are resolved from.
    pub theme: crate::views::ThemeSlots,
    pub theme_entries: Rc<HashMap<String, ridge_core::settings::ThemeEntry>>,
}

/// The active tab's content: a real PTY for terminal tabs, the IA v3 tool
/// views (files / search / settings), file contents and honest placeholders.
/// A terminal session is created on first show — honoring the persisted font
/// size and default shell (§4.3) — and lives in `terminals` until its tab
/// closes (drop = kill, §3.3).
pub fn leaf_content(
    tabs: Signal<Vec<UiTab>>,
    selected: Signal<String>,
    terminals: Terminals,
    slots: ViewSlots,
) -> View {
    switch(
        move || selected.get(),
        move |id: String, cx: &mut Context| {
            if id.is_empty() {
                return placeholder("空 pane", "命令面板：新建终端 / 打开 Files 视图");
            }
            let kind = tabs
                .with_untracked(|list| list.iter().find(|tab| tab.id == id).map(|tab| tab.kind))
                .unwrap_or(TabKind::Terminal);
            match kind {
                TabKind::Terminal => {
                    let font_size = slots
                        .font_size
                        .with_untracked(|value| value.parse::<f32>().ok())
                        .map(|size| size.clamp(8., 32.));
                    let command = slots.default_shell.with_untracked(|value| {
                        let text = value.trim();
                        if text.is_empty() { None } else { Some(text.to_string()) }
                    });
                    let working_directory = slots.default_cwd.with_untracked(|value| {
                        let text = value.trim();
                        if text.is_empty() { None } else { Some(PathBuf::from(text)) }
                    });
                    let term = {
                        let mut map = terminals.borrow_mut();
                        if !map.contains_key(&id) {
                            let created = Terminal::new(
                                &cx.runtime(),
                                TerminalOptions {
                                    command,
                                    working_directory,
                                    font_size,
                                    ..Default::default()
                                },
                            );
                            // Design-system §1.4 terminal surface colors (CHG-033),
                            // overlayed by the active user theme (§2.1, CHG-038).
                            let colors = {
                                let active = slots.theme.active.with_untracked(|v| v.clone());
                                let entries = &slots.theme_entries;
                                terminal_colors_for(entries.get(&active))
                            };
                            created.set_colors(colors);
                            // Retained for the session's lifetime: output,
                            // title (OSC 0/2) and cwd (OSC 7) events are the
                            // pane header's data and the smoke's evidence.
                            let events = created.on_event(|event| {
                                println!("TERM event {event:?}");
                            });
                            map.insert(id.clone(), Session { term: created, _events: events });
                        }
                        map.get(&id).expect("just inserted").term.clone()
                    };
                    terminal(&term)
                        .id(format!("term-{id}"))
                        .w_full()
                        .grow()
                        .rounded(tok::radius::MD as f32)
                }
                TabKind::File if id == "settings" => crate::views::settings_view(
                    slots.font_size.clone(),
                    slots.scrollback.clone(),
                    slots.font_family.clone(),
                    slots.default_shell.clone(),
                    slots.default_cwd.clone(),
                    slots.theme.clone(),
                ),
                TabKind::File if id == "files" => crate::views::files_view(
                    slots.root.clone(),
                    slots.expanded.clone(),
                    slots.files_offset.clone(),
                    slots.on_open.clone(),
                ),
                TabKind::File if id == "search" => crate::views::search_view(
                    slots.root.clone(),
                    slots.search_offset.clone(),
                    slots.search_query.clone(),
                    slots.search_hits.clone(),
                    slots.search_submitted.clone(),
                    slots.on_open.clone(),
                ),
                TabKind::File => match slots.contents.borrow().get(&id).cloned() {
                    Some(content) => file_content(&id, content),
                    None => placeholder("文件不可用", "已从磁盘消失或从未读取（§4.4 诚实缺失）"),
                },
                // Dual-form independent panes share the panel's view sources.
                TabKind::Member => crate::panels::commune_member_page(),
                TabKind::History => crate::panels::commune_history_page(slots.history_mode.clone()),
                TabKind::Chat => placeholder("成员聊天", "M03 · 嵌入 Commune 成员卡片（§5）"),
                TabKind::Communion => crate::panels::communion_panel_view(),
            }
        },
    )
}

/// A file's contents on a multiline surface. Edits are session drafts
/// (§2.1: drafts are session-scoped); write-back is a later increment.
fn file_content(path: &str, content: Signal<String>) -> View {
    let name = std::path::Path::new(path)
        .file_name()
        .map(|file| file.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    column()
        .w_full()
        .h_full()
        .p(tok::space::S5 as f32)
        .gap(tok::space::S3 as f32)
        .child(
            row()
                .gap(tok::space::S4 as f32)
                .items_center()
                .child(
                    text(name.clone())
                        .text_size(tok::font::UI_SIZE_SM as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
                )
                .child(
                    text(path)
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
                ),
        )
        .child(text_area(name, content).w_full().grow().scrollbar_style(scrollbar_style()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Color) -> String {
        format!("#{:02x}{:02x}{:02x}", color.0, color.1, color.2)
    }

    #[test]
    fn terminal_colors_mirror_design_tokens() {
        let colors = terminal_colors_for(None);
        assert_eq!(colors.foreground.map(hex).as_deref(), Some(tok::terminal::FG));
        assert_eq!(colors.background.map(hex).as_deref(), Some(tok::terminal::BG));
        assert_eq!(colors.cursor.map(hex).as_deref(), Some(tok::terminal::CURSOR));
        assert_eq!(colors.cursor_text.map(hex).as_deref(), Some(tok::terminal::CURSOR_TEXT));
        let ansi: Vec<String> =
            colors.ansi.iter().map(|color| color.map(hex).unwrap_or_default()).collect();
        let expected: Vec<String> = tok::terminal::ANSI.iter().map(|hex| hex.to_string()).collect();
        assert_eq!(ansi, expected, "the 16 ANSI entries mirror terminal.ansi.*");
        let selection = colors.selection_background.expect("selection background token");
        assert_eq!(selection.3, 89, "selection alpha comes from the rgba token (0.35)");
    }

    #[test]
    fn scrollbar_style_carries_the_design_spec() {
        let style = scrollbar_style();
        assert_eq!(style.platform, Some(false), "one look on every platform");
        assert_eq!(style.thickness, Some(tok::scrollbar::THUMB_PX));
        assert_eq!(style.active_thickness, Some(tok::scrollbar::THUMB_PX));
        assert_eq!(style.track_fill, Some(false), "§7.5: transparent track");
        assert_eq!(style.active_color, Some(true), "hover uses scrollbar.thumb.active");
    }

    #[test]
    fn easings_are_the_design_system_curves() {
        for ease in [ease_standard as fn(f32) -> f32, ease_exit] {
            assert_eq!(ease(0.), 0., "easing starts at rest");
            assert_eq!(ease(1.), 1., "easing completes");
            let mut previous = 0.;
            for step in 1..=20 {
                let value = ease(step as f32 / 20.);
                assert!(value >= previous, "easing never reverses");
                assert!((0.0..=1.0).contains(&value), "easing stays in range");
                previous = value;
            }
        }
        // cubic-bezier(0.2, 0, 0, 1) rushes through the middle; cubic-bezier
        // (0.4, 0, 1, 1) holds back and releases at the end.
        assert!(ease_standard(0.5) > 0.5, "standard is already fast mid-way");
        assert!(ease_exit(0.5) < 0.5, "exit holds back before releasing");
    }

    #[test]
    fn transition_transform_fades_and_slides_to_rest() {
        let slide = (TRANSITION_SLIDE_PANEL_PX, 0.);
        let (opacity, dx, dy) = transition_transform(0., slide);
        assert_eq!((opacity, dx, dy), (0., TRANSITION_SLIDE_PANEL_PX, 0.));
        let (opacity, dx, dy) = transition_transform(1., slide);
        assert_eq!((opacity, dx, dy), (1., 0., 0.));
        // Progress past the endpoints clamps, never overshoots.
        let (opacity, dx, _) = transition_transform(2., slide);
        assert_eq!((opacity, dx), (1., 0.));
    }

    #[test]
    fn a_theme_overlays_the_terminal_tokens_it_names() {
        let mut colors = std::collections::BTreeMap::new();
        colors.insert("terminal.bg".to_string(), "#020304".to_string());
        colors.insert("terminal.ansi.3".to_string(), "#ff0000".to_string());
        let entry = ridge_core::settings::ThemeEntry {
            id: "ridge-test".into(),
            label: "Test".into(),
            kind: ridge_core::settings::ThemeKind::Dark,
            colors,
            background: Default::default(),
            loader: Default::default(),
        };
        let themed = terminal_colors_for(Some(&entry));
        assert_eq!(themed.background.map(hex).as_deref(), Some("#020304"));
        assert_eq!(themed.ansi[3].map(hex).as_deref(), Some("#ff0000"));
        // Tokens the theme does not name fall back to the design baseline.
        assert_eq!(themed.foreground.map(hex).as_deref(), Some(tok::terminal::FG));
        assert_eq!(themed.ansi[0].map(hex).as_deref(), Some(tok::terminal::ANSI[0]));
    }
}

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
    input::{DragPhase, EventPhase, InputEvent, Key},
    reactive::Signal,
    scene::{BoxShadow, Color, Transform},
    terminal::{Terminal, TerminalColors, TerminalOptions, terminal},
};
use zgx_desktop::{TaskSpawner, WindowBounds};

pub type SelectTab = Rc<dyn Fn(String)>;
pub type CloseTabFn = Rc<dyn Fn(String)>;
/// One context-menu action: a command id from the single action set
/// (`handle_cmd` in main, CHG-043 R-003) plus the target it was asked on
/// (a tab id or a workspace id). Menus never invent their own semantics.
pub type MenuActionFn = Rc<dyn Fn(&str, &str)>;
/// Cross-pane dock (CHG-045 R-001): dock the dragged tab id into this
/// pane, before the given tab when dropped on one, appended when dropped
/// on the leaf/strip itself. Main owns both panes' signals and performs
/// the move (source removes, target selects); the strip/leaf only ask.
pub type DockTabFn = Rc<dyn Fn(String, Option<String>)>;

/// Pane-resize limits (CHG-058 R-001/R-004): how small/large the sized
/// (first) pane may get, and how much room the divider must always leave
/// the other pane. Without `min_rest` the divider could be dragged until
/// the second pane collapsed to nothing — its terminal grid crushed to a
/// column and the leaf misaligned with the divider. The keyboard path
/// (CHG-058 R-002) is zgx `split`'s own: the divider is focusable with
/// `Role::Splitter`, arrow keys move it 10px (Shift: 100px), Home/End
/// take it to these ends, and the label names what it sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneSplitLimits {
    pub min: f32,
    pub max: f32,
    pub min_rest: f32,
}

/// The limits for one split direction: side-by-side panes keep at least
/// 240px each (a usable terminal strip), stacked panes at least 140px.
pub fn pane_split_limits(vertical: bool) -> PaneSplitLimits {
    if vertical {
        PaneSplitLimits { min: 140., max: 640., min_rest: 140. }
    } else {
        PaneSplitLimits { min: 240., max: 900., min_rest: 240. }
    }
}

/// Clamp a divider position the way zgx `split` does while dragging:
/// inside `[min, max]` and short of the other pane's `min_rest` (plus
/// the 5px divider itself). A container too small for both minimums
/// shrinks the sized pane to `min` rather than pushing the divider out
/// of the window (R-004). NaN lands on `min`; +∞ (the End key)
/// clamps to the far end like any overshoot.
pub fn clamp_pane_size(size: f32, vertical: bool, container: f32) -> f32 {
    let limits = pane_split_limits(vertical);
    if size.is_nan() {
        return limits.min;
    }
    let room = if container.is_finite() { container - limits.min_rest - 5. } else { f32::INFINITY };
    size.min(limits.max).min(room).max(limits.min)
}

/// The divider's accessible name (CHG-058 R-002): `split` sizes the
/// first pane, so the label names that pane — the old "右侧宽度/下方高度"
/// named the pane that does *not* follow the divider value.
pub fn pane_split_label(vertical: bool) -> &'static str {
    if vertical { "上方高度" } else { "左侧宽度" }
}

/// Which terminal takes keyboard focus when the splash finishes: the
/// last terminal the user selected, else the first pane's selection,
/// else the second pane's. Empty ids and ids whose session does not
/// exist (a restored tab that never mounted) are skipped, so focus
/// never lands on a dead id and silently eats every letter. Pure so
/// the choice is testable without a foreground window.
pub fn startup_focus_target<'a>(
    candidates: [&'a str; 3],
    session_exists: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    candidates
        .into_iter()
        .find(|id| !id.is_empty() && session_exists(id))
}

/// Dock-preview glow (CHG-045 R-002): the one place design-system §3.7
/// allows a glow — an accent shadow + border while a tab drag rests over
/// this leaf, so the drop target is unmistakable before release.
fn dock_glow(style: Styles) -> Styles {
    let accent = tok_rgb(tok::color::ACCENT_DEFAULT);
    style.border(2.).border_color(rgb(accent)).shadow(BoxShadow {
        color: Color(
            ((accent >> 16) & 0xff) as u8,
            ((accent >> 8) & 0xff) as u8,
            (accent & 0xff) as u8,
            140,
        ),
        offset: Transform { x: 0., y: 0. },
        blur_radius: 18.,
        spread: 2.,
    })
}

/// Wrap a pane leaf as a cross-pane dock target (CHG-045): accepts the
/// same `String` tab-id payload the strip drags, shows the §3.7 glow
/// preview while the drag rests over it, and on drop asks `on_dock` to
/// move the tab here. Tabs already in this pane are refused — strip
/// reorder owns those, and the glow never promises a no-op dock.
pub fn dock_target(view: View, tabs: Signal<Vec<UiTab>>, on_dock: DockTabFn) -> View {
    component(move |cx| {
        let hovering = cx.state(false);
        let over = hovering.clone();
        let leave = hovering.clone();
        let dropped = hovering.clone();
        let style_state = hovering.clone();
        let accept_tabs = tabs.clone();
        let dock = on_dock.clone();
        view.reactive_style(move || {
            if style_state.get() { dock_glow(Styles::new()) } else { Styles::new() }
        })
        .on_event(move |cx| {
            if cx.phase == EventPhase::Capture {
                return;
            }
            let InputEvent::Drag(event) = &cx.event else {
                return;
            };
            let Some(dragged) = event.payload.downcast_ref::<String>() else {
                return;
            };
            let foreign =
                accept_tabs.with_untracked(|list| !list.iter().any(|tab| &tab.id == dragged));
            match event.phase {
                DragPhase::Over if foreign => {
                    over.set(true);
                    cx.accept_drag();
                }
                DragPhase::Leave => {
                    leave.set(false);
                }
                DragPhase::Drop if foreign && !cx.default_prevented() => {
                    dropped.set(false);
                    dock(dragged.clone(), None);
                    cx.prevent_default();
                    cx.stop_propagation();
                }
                _ => {}
            }
        })
    })
}

/// A context-menu entry that dispatches `id` for `target` through the
/// shared action set.
pub fn menu_action_item(
    label: &str,
    id: &'static str,
    target: String,
    on_menu: MenuActionFn,
) -> View {
    menu_item(label.to_string()).on_click(move || on_menu(id, &target))
}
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
    /// The singleton member pane tab (CHG-057): one fixed id, one instance.
    pub fn member() -> Self {
        Self { id: MEMBER_TAB_ID.into(), kind: TabKind::Member }
    }
    /// The singleton history pane tab (CHG-057): one fixed id, one instance.
    pub fn history() -> Self {
        Self { id: HISTORY_TAB_ID.into(), kind: TabKind::History }
    }
}

/// Fixed tab id of the singleton member pane (CHG-057).
pub const MEMBER_TAB_ID: &str = "commune-member";
/// Fixed tab id of the singleton history pane (CHG-057).
pub const HISTORY_TAB_ID: &str = "commune-history";

/// The singleton kinds (CHG-057): member/history exist at most once across
/// every pane, and while their pane is open the Commune panel yields its
/// matching page instead of rendering a second instance.
pub fn is_singleton_kind(kind: TabKind) -> bool {
    matches!(kind, TabKind::Member | TabKind::History)
}

/// Whether any of the given tab lists already holds a tab of `kind` — the
/// cross-pane singleton check the open actions run before inserting.
pub fn has_tab_kind<'a>(lists: impl IntoIterator<Item = &'a [UiTab]>, kind: TabKind) -> bool {
    lists.into_iter().any(|list| list.iter().any(|tab| tab.kind == kind))
}

/// Which pane (0-based) holds the singleton `kind`, if any. The open action
/// selects that pane instead of creating a second instance.
pub fn singleton_pane(lists: &[&[UiTab]], kind: TabKind) -> Option<usize> {
    lists.iter().position(|list| list.iter().any(|tab| tab.kind == kind))
}

/// Drop duplicate singleton tabs across the pane lists, keeping the first
/// occurrence (pane order, then tab order). Restored layouts that somehow
/// carry two member/history tabs are normalized to one instance; every
/// other tab is untouched. Returns how many duplicates were removed.
pub fn dedupe_singletons(lists: &mut [&mut Vec<UiTab>]) -> usize {
    let mut seen: Vec<TabKind> = Vec::new();
    let mut removed = 0;
    for list in lists.iter_mut() {
        list.retain(|tab| {
            if !is_singleton_kind(tab.kind) {
                return true;
            }
            if seen.contains(&tab.kind) {
                removed += 1;
                false
            } else {
                seen.push(tab.kind);
                true
            }
        });
    }
    removed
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
        let active = selected.get() == id;
        let (shrink, min_w) = tab_shrink(active);
        Styles::new()
            .bg(if active {
                rgba(tok_rgb_alpha(tok::state::SELECTED))
            } else {
                rgba(0x00000000)
            })
            .flex_shrink(shrink)
            .min_w(min_w)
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

/// Disabled wash (`state.disabled`底 + `fg.faint` 文本, CHG-042 R-001):
/// the one disabled style every M01 control shares, merged over a view's
/// own styles via zgx `disabled_style`. Pair with `.disabled(true)` so the
/// control also takes no clicks or focus (R-002).
pub fn disabled_wash(style: Styles) -> Styles {
    style
        .bg(rgba(tok_rgb_alpha(tok::state::DISABLED)))
        .text_color(rgb(tok_rgb(tok::color::FG_FAINT)))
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

/// Horizontal twin of `ridge_scroll`: content wider than its pane scrolls
/// sideways with the same global scrollbar instead of being clipped.
pub fn ridge_scroll_x(offset: Signal<f32>) -> View {
    // wheel_across: scroll_x 只吃横向 delta，普通滚轮横滚必须带它（zgx 指南 §3）。
    scroll_x(offset).wheel_across().scrollbar_style(scrollbar_style())
}

/// Tab 挤压规则：当前 tab 不收缩、保底 140 宽完整可见；其余 tab 可缩到
/// 只剩图标加几个字（标题省略），保证当前 tab 永远不被挤出条外。
pub fn tab_shrink(selected: bool) -> (f32, f32) {
    if selected { (0., 140.) } else { (1., 40.) }
}

/// Wrap content in a vertical scroll viewport that owns its offset:
/// anything taller than its pane scrolls with the global scrollbar
/// instead of clipping or pushing the layout around.
pub fn scrollable_y(view: View) -> View {
    component(move |cx| {
        let offset = cx.state(0f32);
        ridge_scroll(offset).grow().w_full().min_w(0.).min_h(0.).child(view)
    })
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
    .min_w(0.)
    .grow()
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
    on_menu: MenuActionFn,
    on_dock: DockTabFn,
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
        .child(
            row()
                .gap(tok::space::S2 as f32)
                .items_center()
                .flex_nowrap()
                .overflow_hidden()
                .min_w(0.)
                .grow()
                .flex_basis(0.)
                // keyed 默认是盒子，子 tab 不算 row 的直接子项、挤压时
                // 会在盒内换行堆叠；display_contents 让 tab 直接进 row 布局。
                .child(keyed(
                    move || key_tabs.get().iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                    move |id: String, _cx: &mut Context| {
                        let lookup_tabs = item_tabs.clone();
                        let select_tabs = item_tabs.clone();
                        let drop_tabs = item_tabs.clone();
                        let dock_fn = on_dock.clone();
                        let style_selected = selected.clone();
                        let click_selected = selected.clone();
                        let close_selected = selected.clone();
                        let close_fn = on_close.clone();
                        let select_fn = on_select.clone();
                        let menu_fn = on_menu.clone();
                        let label = lookup_tabs
                            .with_untracked(|list| {
                                list.iter().find(|tab| tab.id == id).map(label_for)
                            })
                            .unwrap_or_else(|| id.clone());
                        let kind = lookup_tabs
                            .with_untracked(|list| {
                                list.iter().find(|tab| tab.id == id).map(|tab| tab.kind)
                            })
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
                                    let neighbour = tabs_for_check.with_untracked(|list| {
                                        list.first().map(|tab| tab.id.clone())
                                    });
                                    if let Some(next) = neighbour {
                                        selected.set(next);
                                    }
                                }
                            })
                        };
                        let select_key = select_action.clone();
                        // Right-click menu (CHG-043 R-001): the same command ids
                        // the palette and workspace menu dispatch, targeted at
                        // this tab. Split first selects the tab it was asked on.
                        let menu_select = select_action.clone();
                        let menu_id = id.clone();
                        let tab_menu = move |_: &zgx::compose::ContextMenuEvent| {
                            let split_right = menu_fn.clone();
                            let split_down = menu_fn.clone();
                            let close = menu_fn.clone();
                            let select_right = menu_select.clone();
                            let select_down = menu_select.clone();
                            vec![
                                menu_item("在右侧分割".to_string()).on_click({
                                    let target = menu_id.clone();
                                    move || {
                                        select_right();
                                        split_right("split-right", &target);
                                    }
                                }),
                                menu_item("在下侧分割".to_string()).on_click({
                                    let target = menu_id.clone();
                                    move || {
                                        select_down();
                                        split_down("split-down", &target);
                                    }
                                }),
                                menu_action_item("关闭 tab", "close-tab", menu_id.clone(), close),
                            ]
                        };
                        key_activate(
                            row()
                                .id(format!("tab-{id}"))
                                .h(24.)
                                .flex_shrink(1.)
                                .min_w(0.)
                                .max_w(220.)
                                .overflow_hidden()
                                .flex_nowrap()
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
                                                .min_w(0.)
                                                .child(crate::ui::icon(icon_path, 13.0, color))
                                                .child(
                                                    text(label.clone())
                                                        .truncate()
                                                        .min_w(0.)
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
                                .context_menu(tab_menu)
                                .on_drag(move || drag_id.clone())
                                .drag_preview(|dragged: &String| {
                                    div()
                                        .px(tok::space::S4 as f32)
                                        .py(tok::space::S2 as f32)
                                        .rounded(tok::radius::MD as f32)
                                        .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                                        .child(
                                            text(dragged.clone())
                                                .text_size(tok::font::UI_SIZE_XS as f32),
                                        )
                                })
                                .on_drop(move |dragged: &String, _| {
                                    if dragged == &drop_id {
                                        return;
                                    }
                                    // Cross-pane dock (CHG-045 R-001): a tab that
                                    // is not in this strip docks before this tab;
                                    // strip reorder behaviour is unchanged.
                                    let foreign = drop_tabs.with_untracked(|list| {
                                        !list.iter().any(|tab| &tab.id == dragged)
                                    });
                                    if foreign {
                                        dock_fn(dragged.clone(), Some(drop_id.clone()));
                                        return;
                                    }
                                    drop_tabs.update(|list| {
                                        let Some(from) =
                                            list.iter().position(|tab| tab.id == *dragged)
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
                ).display_contents()),
        );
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
                .shrink_0()
                .rounded(tok::radius::SM as f32)
                .items_center()
                .justify_center()
                .hover(hover_wash)
                .child(crate::ui::icon(crate::ui::ICON_PLUS, 12.0, tok_rgb(tok::color::FG_FAINT)))
        },
        new_tab_action,
    ));
    match trailing {
        Some(view) => strip.child(
            row()
                .grow()
                .min_w(0.)
                .flex_nowrap()
                .overflow_hidden()
                .justify_end()
                .items_center()
                .child(view),
        ),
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

/// The command line a terminal session starts with (CHG-060 R-001/R-002).
///
/// zgx on Windows hands `command` to ConPTY as a raw command line, so
/// arguments ride along. The stock default (empty setting) used to fall
/// through to zgx's `powershell.exe -NoLogo`: Windows PowerShell 5.1 with
/// the machine execution policy, which on a stock client is `Restricted`
/// and refuses every `.ps1`. Prefer PowerShell 7 when it is installed and
/// always pass `-ExecutionPolicy RemoteSigned` so local scripts run while
/// downloaded ones still need a signature. A bare `pwsh`/`powershell`
/// setting gets the same treatment; anything with its own arguments (or a
/// different shell such as `cmd`) is respected verbatim.
pub fn shell_command(setting: &str, pwsh_on_path: bool) -> String {
    let text = setting.trim();
    if text.is_empty() {
        return if pwsh_on_path {
            "pwsh.exe -NoLogo -ExecutionPolicy RemoteSigned".to_string()
        } else {
            "powershell.exe -NoLogo -ExecutionPolicy RemoteSigned".to_string()
        };
    }
    let program =
        text.trim_matches('"').rsplit(['\\', '/']).next().unwrap_or(text).to_ascii_lowercase();
    let bare_powershell =
        matches!(program.as_str(), "pwsh" | "pwsh.exe" | "powershell" | "powershell.exe")
            && text.to_ascii_lowercase().ends_with(&program);
    if bare_powershell {
        format!("{text} -NoLogo -ExecutionPolicy RemoteSigned")
    } else {
        text.to_string()
    }
}

/// Whether `pwsh.exe` resolves on `PATH` (the stock-shell probe above).
fn pwsh_on_path() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("pwsh.exe").is_file()))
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
    on_menu: MenuActionFn,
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
                    // CHG-060: always an explicit command line - pwsh
                    // preferred, scripts runnable (see `shell_command`).
                    let command = slots
                        .default_shell
                        .with_untracked(|value| shell_command(value, pwsh_on_path()));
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
                                    command: Some(command),
                                    working_directory,
                                    font_size,
                                    // Nested `powershell -File x.ps1` from
                                    // inside the pane inherits the same
                                    // script policy (CHG-060 R-001).
                                    env: vec![(
                                        "PSExecutionPolicyPreference".to_string(),
                                        "RemoteSigned".to_string(),
                                    )],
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
                    // Right-click menu (CHG-043 R-002): copy/paste/clear
                    // are Ghostty binding actions on this session, close
                    // is the tab close path; all dispatch by command id.
                    // The menu only asks — PTY bytes stay the backend's.
                    let menu_fn = on_menu.clone();
                    let menu_id = id.clone();
                    // CHG-058 R-003/R-004: the terminal must shrink and
                    // grow with its pane — `flex_basis(0)` + zero minimums
                    // stop the flex column from holding it at its
                    // content size, so zgx-terminal's observe_size sees
                    // every pane resize and syncs the PTY grid (columns/
                    // rows) to the new size, reflowing output.
                    terminal(&term)
                        .id(format!("term-{id}"))
                        .w_full()
                        .grow()
                        .flex_basis(0.)
                        .min_w(0.)
                        .min_h(0.)
                        .rounded(tok::radius::MD as f32)
                        .context_menu(move |_: &zgx::compose::ContextMenuEvent| {
                            vec![
                                menu_action_item(
                                    "复制",
                                    "terminal-copy",
                                    menu_id.clone(),
                                    menu_fn.clone(),
                                ),
                                menu_action_item(
                                    "粘贴",
                                    "terminal-paste",
                                    menu_id.clone(),
                                    menu_fn.clone(),
                                ),
                                menu_action_item(
                                    "清屏",
                                    "terminal-clear",
                                    menu_id.clone(),
                                    menu_fn.clone(),
                                ),
                                menu_action_item(
                                    "关闭终端",
                                    "close-tab",
                                    menu_id.clone(),
                                    menu_fn.clone(),
                                ),
                            ]
                        })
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
    fn current_tab_never_shrinks_away() {
        // 当前 tab 不收缩、保底宽；其余可缩到图标加几个字（标题省略）。
        assert_eq!(tab_shrink(true), (0., 140.));
        assert_eq!(tab_shrink(false), (1., 40.));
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

    #[test]
    fn singleton_kinds_are_member_and_history_only() {
        assert!(is_singleton_kind(TabKind::Member));
        assert!(is_singleton_kind(TabKind::History));
        for kind in [TabKind::Terminal, TabKind::File, TabKind::Chat, TabKind::Communion] {
            assert!(!is_singleton_kind(kind), "{kind:?} is not a singleton");
        }
        assert_eq!(UiTab::member(), UiTab { id: MEMBER_TAB_ID.into(), kind: TabKind::Member });
        assert_eq!(UiTab::history(), UiTab { id: HISTORY_TAB_ID.into(), kind: TabKind::History });
    }

    #[test]
    fn singleton_lookup_spans_both_panes() {
        let pane1 = vec![UiTab::terminal("terminal-1")];
        let pane2 = vec![UiTab::member()];
        assert!(has_tab_kind([pane1.as_slice(), pane2.as_slice()], TabKind::Member));
        assert!(!has_tab_kind([pane1.as_slice(), pane2.as_slice()], TabKind::History));
        assert_eq!(singleton_pane(&[&pane1, &pane2], TabKind::Member), Some(1));
        assert_eq!(singleton_pane(&[&pane1, &pane2], TabKind::History), None);
    }

    #[test]
    fn dedupe_singletons_keeps_first_instance_across_panes() {
        let mut pane1 = vec![UiTab::terminal("terminal-1"), UiTab::member(), UiTab::history()];
        let mut pane2 = vec![UiTab::member(), UiTab::terminal("terminal-2"), UiTab::history()];
        let removed = dedupe_singletons(&mut [&mut pane1, &mut pane2]);
        assert_eq!(removed, 2);
        assert_eq!(pane1.len(), 3, "first instances stay");
        assert_eq!(pane2, vec![UiTab::terminal("terminal-2")], "later duplicates go");
        // Idempotent: a normalized layout loses nothing more.
        assert_eq!(dedupe_singletons(&mut [&mut pane1, &mut pane2]), 0);
    }

    #[test]
    fn dedupe_singletons_never_touches_ordinary_tabs() {
        let mut pane1 = vec![UiTab::terminal("terminal-1"), UiTab::terminal("terminal-1")];
        let mut pane2 = vec![UiTab::file("settings"), UiTab::file("settings")];
        assert_eq!(dedupe_singletons(&mut [&mut pane1, &mut pane2]), 0);
        assert_eq!(pane1.len() + pane2.len(), 4);
    }
    #[test]
    #[test]
    fn startup_focus_prefers_last_then_pane_selections() {
        let exists = |id: &str| matches!(id, "terminal-1" | "terminal-4");
        // Last selected wins over both pane selections.
        assert_eq!(
            startup_focus_target(["terminal-1", "terminal-4", "terminal-1"], exists),
            Some("terminal-1")
        );
        // No last selection yet: first pane, then second pane.
        assert_eq!(
            startup_focus_target(["", "terminal-4", "terminal-1"], exists),
            Some("terminal-4")
        );
        assert_eq!(startup_focus_target(["", "", "terminal-1"], exists), Some("terminal-1"));
        // A restored selection whose session never mounted is skipped,
        // not focused into the void.
        assert_eq!(
            startup_focus_target(["terminal-9", "terminal-4", ""], exists),
            Some("terminal-4")
        );
        assert_eq!(startup_focus_target(["", "terminal-9", ""], exists), None);
        assert_eq!(startup_focus_target(["", "", ""], exists), None);
    }

    fn pane_split_limits_keep_both_panes_usable() {
        // CHG-058 R-001/R-004: each direction bounds the sized pane and
        // reserves the same minimum for the other pane, so neither side
        // can be dragged shut.
        let side = pane_split_limits(false);
        assert_eq!((side.min, side.max, side.min_rest), (240., 900., 240.));
        let stacked = pane_split_limits(true);
        assert_eq!((stacked.min, stacked.max, stacked.min_rest), (140., 640., 140.));
        assert_eq!(pane_split_label(false), "左侧宽度");
        assert_eq!(pane_split_label(true), "上方高度");
    }

    #[test]
    fn clamp_pane_size_respects_min_max_and_the_other_pane() {
        // Inside the range: unchanged. Past either end: the end.
        assert_eq!(clamp_pane_size(500., false, 1280.), 500.);
        assert_eq!(clamp_pane_size(100., false, 1280.), 240.);
        assert_eq!(clamp_pane_size(2000., false, 1600.), 900.);
        // The other pane keeps its 240px (+ 5px divider): in a 1000px
        // container the divider stops at 755, not at the 900 max.
        assert_eq!(clamp_pane_size(900., false, 1000.), 755.);
        assert_eq!(clamp_pane_size(900., true, 800.), 640.);
        // A container too small for both minimums: the sized pane takes
        // its minimum and the divider stays in the window.
        assert_eq!(clamp_pane_size(500., false, 400.), 240.);
        // NaN is the minimum, never a NaN layout; +∞ (End key) takes
        // the far end the container allows.
        assert_eq!(clamp_pane_size(f32::NAN, false, 1280.), 240.);
        assert_eq!(clamp_pane_size(f32::INFINITY, true, 800.), 640.);
        assert_eq!(clamp_pane_size(f32::INFINITY, false, 1000.), 755.);
    }

    #[test]
    fn stock_shell_prefers_pwsh_and_runs_scripts() {
        // CHG-060 R-001: empty setting = pwsh 7 when installed, else 5.1;
        // either way local .ps1 files run (RemoteSigned, not Restricted).
        assert_eq!(shell_command("", true), "pwsh.exe -NoLogo -ExecutionPolicy RemoteSigned");
        assert_eq!(
            shell_command("  ", false),
            "powershell.exe -NoLogo -ExecutionPolicy RemoteSigned"
        );
    }

    #[test]
    fn bare_powershell_setting_gains_script_policy() {
        assert_eq!(shell_command("pwsh", false), "pwsh -NoLogo -ExecutionPolicy RemoteSigned");
        assert_eq!(
            shell_command(r"C:\Program Files\PowerShell\7\pwsh.exe", false),
            r"C:\Program Files\PowerShell\7\pwsh.exe -NoLogo -ExecutionPolicy RemoteSigned"
        );
    }

    #[test]
    fn custom_shell_command_is_respected_verbatim() {
        // Own arguments, cmd, and other shells pass through untouched
        // (CHG-060 R-002: cmd scripts keep their own semantics).
        assert_eq!(shell_command("pwsh -NoProfile", true), "pwsh -NoProfile");
        assert_eq!(shell_command("cmd", true), "cmd");
        assert_eq!(shell_command("cmd.exe /K", true), "cmd.exe /K");
        assert_eq!(shell_command("wsl.exe", true), "wsl.exe");
    }
}

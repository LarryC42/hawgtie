//! Rendering. Immediate-mode egui: cheap to redraw, and the big tables are
//! virtualised so only visible rows are laid out.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Key, Modifiers, Pos2, RichText, Sense,
    Shape, Stroke, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

const TITLE_H: f32 = 38.0;

use crate::app::{ALL_COLS, App, Col, HIST, INTERVALS, LOCKED_COLS, Lookup, PROC_FILTERS, SVC_COLS, Tab};
use crate::help;
use crate::history::History;
use crate::lookup;
use crate::sampler::ProcRow;
use crate::services::{Op, ServiceInfo};
use crate::startup::StartupItem;

const CPU_C: Color32 = Color32::from_rgb(0x4c, 0xa8, 0xff);
const MEM_C: Color32 = Color32::from_rgb(0xb0, 0x6c, 0xff);
const DISK_C: Color32 = Color32::from_rgb(0xf0, 0xc0, 0x40);
const GPU_C: Color32 = Color32::from_rgb(0x5f, 0xd8, 0xc8);
const RX_C: Color32 = Color32::from_rgb(0x4c, 0xc9, 0x8f);
const TX_C: Color32 = Color32::from_rgb(0xff, 0x9f, 0x43);
const WARN_C: Color32 = Color32::from_rgb(0xff, 0xa0, 0x30);
const BAD_C: Color32 = Color32::from_rgb(0xe5, 0x48, 0x4d);
const HOT_C: Color32 = Color32::from_rgb(0xff, 0x55, 0x55);
const GRID_C: Color32 = Color32::from_rgba_premultiplied(16, 16, 16, 32);
const ROW_H: f32 = 22.0;
/// Height of a table heading with its filter box underneath.
const HEAD_H: f32 = 48.0;
/// Rows moved by PageUp / PageDown in the tables.
const PAGE: usize = 15;

/// Something the user asked for, applied after drawing.
enum Action {
    Select(u32),
    EndTask(u32, bool),
    OpenLocation(u32),
    Copy(String),
    Start(u32, Lookup, String),
    Url(String),
    SelectService(String),
    Service(String, Op),
}

/// What the Startup radial menu does with its entry.
#[derive(Clone, Copy, PartialEq)]
pub enum StartPick {
    Toggle,
    Start,
    Stop,
    Open,
    Refresh,
    Delete,
}

/// What the process radial menu does with its process.
#[derive(Clone, Copy)]
enum ProcPick {
    End,
    Tree,
    Open,
    Path,
    Cmd,
    Search,
}

// ------------------------------------------------------------------ keys

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;
const ALT: Modifiers = Modifiers::ALT;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT_SHIFT: Modifiers = Modifiers {
    alt: true,
    shift: true,
    ctrl: false,
    mac_cmd: false,
    command: false,
};
const CTRL_SHIFT: Modifiers = Modifiers {
    ctrl: true,
    shift: true,
    alt: false,
    mac_cmd: false,
    command: false,
};

/// Takes a key press so no widget sees it. Check combinations with more modifiers first:
/// `NONE` matches any modifier state.
fn take(ui: &Ui, mods: Modifiers, key: Key) -> bool {
    // While Help or About is open, the tab underneath gets no keys.
    if modal() {
        return false;
    }
    ui.input_mut(|i| i.consume_key(mods, key))
}

/// Row index after an arrow, page, home or end key.
fn nav_index(key: Key, cur: usize, n: usize) -> usize {
    match key {
        Key::ArrowUp => cur.saturating_sub(1),
        Key::ArrowDown => (cur + 1).min(n - 1),
        Key::PageUp => cur.saturating_sub(PAGE),
        Key::PageDown => (cur + PAGE).min(n - 1),
        Key::Home => 0,
        _ => n - 1,
    }
}

/// The table body's height in whole rows, and how many rows that is. A row takes its own
/// height plus the spacing under it, so a body sized this way never cuts a row in half.
fn list_rows(ui: &Ui) -> (f32, usize) {
    let gap = ui.spacing().item_spacing.y;
    let pitch = ROW_H + gap;
    let free = ui.available_height() - HEAD_H - gap * 2.0;
    let vis = (free / pitch).floor().max(1.0);
    (vis * pitch, vis as usize)
}

/// Rows the mouse wheel asks the selection to move while the pointer is over `area`. The
/// wheel is taken away from the list, so the list only moves to follow the selection.
fn wheel_rows(ui: &Ui, area: egui::Rect) -> i64 {
    if modal() || !ui.rect_contains_pointer(area) {
        return 0;
    }
    let id = ui.ctx().viewport_id().0.with("wheel_rest");
    let lines: f32 = ui.input_mut(|i| {
        let mut lines = 0.0;
        for e in &i.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = e {
                lines += match unit {
                    egui::MouseWheelUnit::Line => delta.y * 3.0,
                    egui::MouseWheelUnit::Point => delta.y / ROW_H,
                    egui::MouseWheelUnit::Page => delta.y * PAGE as f32,
                };
            }
        }
        i.smooth_scroll_delta = Vec2::ZERO;
        lines
    });
    if lines == 0.0 {
        return 0;
    }
    // Touchpads send fractions of a row: keep the remainder for the next frame.
    let total = ui.ctx().data(|d| d.get_temp::<f32>(id).unwrap_or(0.0)) + lines;
    let whole = total.trunc();
    ui.ctx().data_mut(|d| d.insert_temp(id, total - whole));
    -(whole as i64)
}

/// The top row after an arrow key or the wheel moves the selection to `new`: the list only scrolls when the
/// selection would leave it, so the highlight walks to the edge first.
fn edge_top(new: usize, top: usize, vis: usize) -> usize {
    let vis = vis.max(1);
    if new < top {
        new
    } else if new >= top + vis {
        new + 1 - vis
    } else {
        top
    }
}

/// The top row that puts row `row` in the middle of the list.
fn center_top(row: usize, vis: usize, n: usize) -> usize {
    row.saturating_sub(vis / 2).min(n.saturating_sub(vis.max(1)))
}

/// A wheel step applied to row `cur` of `n`.
fn step_row(cur: usize, steps: i64, n: usize) -> usize {
    (cur as i64 + steps).clamp(0, n as i64 - 1) as usize
}

const NAV_KEYS: [Key; 6] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::PageUp,
    Key::PageDown,
    Key::Home,
    Key::End,
];

/// Tab / Shift+Tab cycle the filter boxes of a table; Escape clears them all and focuses the first.
/// Returns true if the filter text changed.
fn filter_keys(ui: &Ui, filters: &mut [String], focus: &mut usize, ids: &[Id]) {
    if modal() {
        return;
    }
    let n = filters.len();
    if take(ui, SHIFT, Key::Tab) {
        *focus = (*focus + n - 1) % n;
    } else if take(ui, NONE, Key::Tab) {
        *focus = (*focus + 1) % n;
    }
    if take(ui, NONE, Key::Escape) {
        for f in filters.iter_mut() {
            f.clear();
        }
        *focus = 0;
    }
    ui.ctx().memory_mut(|m| m.request_focus(ids[*focus]));
}

/// Keys that work on every tab: F6 / Shift+F6 change tab, Alt+S changes the update speed,
/// Alt+C opens the Columns popup on Processes.
fn global_keys(app: &mut App, ui: &Ui) {
    // Alt+letter is a shortcut, so it must not also type that letter into a focused filter.
    if ui.input(|i| i.modifiers.alt) {
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
    }
    if take(ui, SHIFT, Key::F6) {
        app.step_tab(true);
    } else if take(ui, NONE, Key::F6) {
        app.step_tab(false);
    }
    if take(ui, ALT, Key::M) && app.tab == Tab::Processes {
        app.mine_only = !app.mine_only;
        app.view_dirty = true;
    }
    if take(ui, ALT, Key::V) && app.tab == Tab::Performance {
        app.cpu_cores_view = !app.cpu_cores_view;
    }
    if take(ui, ALT, Key::F) {
        app.frozen = !app.frozen;
    }
    if take(ui, ALT, Key::S) {
        app.interval_idx = (app.interval_idx + 1) % INTERVALS.len();
    }
    if take(ui, ALT, Key::C) && app.tab == Tab::Processes && !app.show_columns {
        app.show_columns = true;
        app.cols_cursor = 0;
    }
}

// ----------------------------------------------------------------- icons

#[derive(Clone, Copy)]
enum Icon {
    Plus,
    Columns,
    All,
    User,
    Summary,
    Grid,
    Help,
    Info,
    Cancel,
    Tree,
    Folder,
    Copy,
    Terminal,
    Shield,
    Hash,
    Search,
    Play,
    Stop,
    Pause,
    Continue,
    Restart,
    Link,
    Freeze,
    Startup,
    Power,
    Trash,
    TabProcesses,
    TabPerformance,
    TabServices,
    TabOverview,
}

/// An icon's glyph in the Phosphor icon font, and the colour of its filled layer.
fn icon_art(icon: Icon) -> (&'static str, Color32) {
    use egui_phosphor::regular as ph;
    const BLUE: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
    const GREEN: Color32 = Color32::from_rgb(0x3f, 0xc9, 0x7e);
    const RED: Color32 = Color32::from_rgb(0xe5, 0x48, 0x4d);
    const AMBER: Color32 = Color32::from_rgb(0xf2, 0xb1, 0x3c);
    const VIOLET: Color32 = Color32::from_rgb(0xa9, 0x7b, 0xff);
    const TEAL: Color32 = Color32::from_rgb(0x35, 0xc4, 0xc4);
    const ICE: Color32 = Color32::from_rgb(0x7c, 0xd4, 0xff);
    match icon {
        Icon::Plus => (ph::PLUS_CIRCLE, GREEN),
        Icon::Columns => (ph::TABLE, BLUE),
        Icon::All => (ph::USERS_THREE, VIOLET),
        Icon::User => (ph::USER_CIRCLE, VIOLET),
        Icon::Summary => (ph::CHART_LINE, BLUE),
        Icon::Grid => (ph::SQUARES_FOUR, BLUE),
        Icon::Help => (ph::QUESTION, BLUE),
        Icon::Info => (ph::INFO, VIOLET),
        Icon::Cancel => (ph::X_CIRCLE, RED),
        Icon::Tree => (ph::TREE_STRUCTURE, RED),
        Icon::Folder => (ph::FOLDER_OPEN, AMBER),
        Icon::Copy => (ph::COPY, TEAL),
        Icon::Terminal => (ph::TERMINAL_WINDOW, TEAL),
        Icon::Shield => (ph::SHIELD_CHECK, GREEN),
        Icon::Hash => (ph::FINGERPRINT, AMBER),
        Icon::Search => (ph::MAGNIFYING_GLASS, BLUE),
        Icon::Play => (ph::PLAY, GREEN),
        Icon::Stop => (ph::STOP, RED),
        Icon::Pause => (ph::PAUSE, AMBER),
        Icon::Continue => (ph::SKIP_FORWARD, GREEN),
        Icon::Restart => (ph::ARROWS_CLOCKWISE, BLUE),
        Icon::Link => (ph::ARROW_SQUARE_OUT, BLUE),
        Icon::Freeze => (ph::SNOWFLAKE, ICE),
        Icon::Startup => (ph::ROCKET_LAUNCH, GREEN),
        Icon::Power => (ph::POWER, AMBER),
        Icon::Trash => (ph::TRASH, RED),
        Icon::TabProcesses => (ph::CPU, BLUE),
        Icon::TabPerformance => (ph::PULSE, VIOLET),
        Icon::TabServices => (ph::GEAR_SIX, AMBER),
        Icon::TabOverview => (ph::PLANET, TEAL),
    }
}

/// Draws an icon in two layers: a soft filled shape in the icon's own colour, and a crisp
/// outline over it in `color`.
fn draw_icon_sized(p: &egui::Painter, c: Pos2, icon: Icon, color: Color32, size: f32) {
    let (glyph, tint) = icon_art(icon);
    // A greyed-out icon keeps its shape but loses most of its colour.
    let strength = if color.a() < 255 || color == Color32::GRAY { 0.25 } else { 0.55 };
    let fill = FontId::new(size, egui::FontFamily::Name("ph-fill".into()));
    let line = FontId::new(size, egui::FontFamily::Name("ph".into()));
    p.text(c, Align2::CENTER_CENTER, glyph, fill, tint.gamma_multiply(strength));
    p.text(c, Align2::CENTER_CENTER, glyph, line, color);
}

fn draw_icon(p: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    draw_icon_sized(p, c, icon, color, 19.0);
}

/// A tab in the title bar: its picture, then its name. True when clicked.
fn tab_button(ui: &mut Ui, icon: Icon, label: &str, on: bool) -> bool {
    let font = FontId::proportional(13.5);
    let text_w = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE)).size().x;
    let size = Vec2::new(10.0 + 20.0 + 6.0 + text_w + 12.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let v = ui.visuals();
    let color = if on {
        v.selection.stroke.color
    } else {
        ui.style().interact(&resp).fg_stroke.color
    };
    if on {
        ui.painter().rect_filled(rect, 8.0, v.selection.bg_fill);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, v.widgets.hovered.weak_bg_fill);
    }
    let icon_c = Pos2::new(rect.left() + 10.0 + 10.0, rect.center().y);
    draw_icon_sized(ui.painter(), icon_c, icon, color, 19.0);
    ui.painter().text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    resp.on_hover_text("Shortcut: F6 / Shift+F6 change tab").clicked()
}

/// A 30px button that shows whether it is on (filled background).
fn icon_toggle(ui: &mut Ui, icon: Icon, tip: &str, keys: &str, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let color = ui.style().interact(&resp).fg_stroke.color;
    if on {
        ui.painter().rect_filled(rect, 7.0, ui.visuals().selection.bg_fill);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 7.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    draw_icon(ui.painter(), rect.center(), icon, color);
    resp.on_hover_ui(|ui| {
        ui.strong(tip);
        ui.weak(format!("Shortcut: {keys}"));
    })
    .clicked()
}

/// A 30px icon button. The hover text says what it does and its shortcut.
fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, keys: &str, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), sense);
    let color = if enabled {
        ui.style().interact(&resp).fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    if enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        ui.painter()
            .rect_filled(rect, 7.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    draw_icon(ui.painter(), rect.center(), icon, color);
    let resp = resp.on_hover_ui(|ui| {
        ui.strong(tip);
        if !keys.is_empty() {
            ui.weak(format!("Shortcut: {keys}"));
        }
    });
    enabled && resp.clicked()
}

// -------------------------------------------------------------- frame

pub fn draw(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let mut actions = Vec::new();
    load_icon(app, &ctx);
    app.now = ctx.input(|i| i.time);
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
        app.help_open = !app.help_open;
        app.help_focus = app.help_open;
    }
    MODAL.store(app.help_open || app.about_open, Ordering::Relaxed);
    global_keys(app, ui);

    let mut chrome = std::mem::take(&mut app.chrome);
    kit_shell::frame::nudge_window(&ctx, &mut chrome);
    app.chrome = chrome;
    kit_shell::window::resize_edges(&ctx);
    egui::Panel::top("title").show(ui, |ui| title_bar(app, ui));
    egui::Panel::bottom("status").show(ui, |ui| footer(app, ui));

    if app.tab == Tab::Processes {
        egui::Panel::bottom("details")
            .resizable(true)
            .default_size(270.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| details(app, ui, &mut actions));
            });
    }

    egui::CentralPanel::default().show(ui, |ui| match app.tab {
        Tab::Overview => overview(app, ui, &mut actions),
        Tab::Processes => actions.extend(processes(app, ui)),
        Tab::Performance => performance(app, ui),
        Tab::Services => actions.extend(services_tab(app, ui)),
        Tab::Startup => startup_tab(app, ui),
    });

    about_window(app, &ctx);
    help_window(app, &ctx);
    for a in actions {
        apply(app, a, &ctx);
    }
}

/// The window's title bar, from kit-shell: the name, tabs and update speed on the left, the
/// window buttons on the right, and the empty middle drags the window (double-click maximizes).
fn title_bar(app: &mut App, ui: &mut Ui) {
    let mut chrome = std::mem::take(&mut app.chrome);
    kit_shell::frame::title_bar(ui, TITLE_H, &mut chrome, |ui, _| {
        if let Some(img) = icon_image(app, 20.0) {
            ui.add(img);
        }
        ui.label(RichText::new("hawgtie").strong().size(15.0));
        ui.add_space(10.0);
        let mut tab = app.tab;
        for (t, icon, label) in [
            (Tab::Overview, Icon::TabOverview, "Overview"),
            (Tab::Processes, Icon::TabProcesses, "Processes"),
            (Tab::Performance, Icon::TabPerformance, "Performance"),
            (Tab::Services, Icon::TabServices, "Services"),
            (Tab::Startup, Icon::Startup, "Startup"),
        ] {
            if tab_button(ui, icon, label, tab == t) {
                tab = t;
            }
        }
        app.set_tab(tab);
        ui.add_space(12.0);
        egui::ComboBox::from_id_salt("interval")
            .selected_text(INTERVALS[app.interval_idx].0)
            .show_ui(ui, |ui| {
                for (i, (label, _)) in INTERVALS.iter().enumerate() {
                    ui.selectable_value(&mut app.interval_idx, i, *label);
                }
            })
            .response
            .on_hover_text("Shortcut: Alt+S cycles the update speed");
        ui.label("Update speed");
        ui.add_space(12.0);
        if icon_button(ui, Icon::Help, "Help: reference and tutorials", "F1", true) {
            app.help_open = !app.help_open;
            app.help_focus = app.help_open;
        }
        if icon_button(ui, Icon::Info, "About hawgtie", "", true) {
            app.about_open = true;
        }
    });
    app.chrome = chrome;
}

fn apply(app: &mut App, action: Action, ctx: &egui::Context) {
    match action {
        Action::Select(pid) => {
            app.selected = Some(pid);
            app.center_sel = false;
        }
        Action::EndTask(pid, tree) => {
            app.msg = app.s.kill(pid, tree);
        }
        Action::OpenLocation(pid) => {
            let path = app
                .s
                .procs
                .iter()
                .find(|r| r.pid == pid)
                .map(|r| r.path.clone());
            app.msg = match path {
                Some(p) if !p.is_empty() => {
                    let _ = std::process::Command::new("explorer")
                        .arg(format!("/select,\"{p}\""))
                        .spawn();
                    format!("Opened {p}")
                }
                _ => "No path available (access denied or process exited).".into(),
            };
        }
        Action::Copy(text) => {
            ctx.copy_text(text);
            app.msg = "Copied to clipboard.".into();
        }
        Action::Start(pid, kind, path) => app.start_lookup(pid, path, kind),
        Action::Url(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        Action::SelectService(name) => app.svc_sel = Some(name),
        Action::Service(name, op) => app.service_op(name, op),
    }
}

fn footer(app: &App, ui: &mut Ui) {
    let s = &app.s;
    ui.horizontal(|ui| {
        let procs = if s.perf.processes > 0 {
            s.perf.processes as usize
        } else {
            s.procs.len()
        };
        ui.label(format!("CPU {:.0}%", s.cpu_total));
        ui.separator();
        ui.label(format!(
            "Memory {} / {} ({:.0}%)",
            fmt_bytes(s.mem_used),
            fmt_bytes(s.mem_total),
            pct(s.mem_used as f64, s.mem_total as f64)
        ));
        ui.separator();
        ui.label(format!("Processes {procs}"));
        if s.perf.threads > 0 {
            ui.separator();
            ui.label(format!("Threads {}", s.perf.threads));
            ui.separator();
            ui.label(format!("Handles {}", s.perf.handles));
        }
        ui.separator();
        ui.label(format!("Up {}", fmt_duration(s.uptime)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{}hawgtie: {:.1}% CPU · {}",
                    if app.frozen { "FROZEN (Alt+F resumes) · " } else { "" },
                    s.self_cpu,
                    fmt_bytes(s.self_mem)
                ))
                .weak(),
            );
        });
    });
}

// ------------------------------------------------------------ table helpers

/// A clickable heading: the whole top strip is the button, and it shows the sort direction.
fn head_label(ui: &mut Ui, text: &str, sorted: Option<bool>) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let arrow = match sorted {
        Some(true) => " ▼",
        Some(false) => " ▲",
        None => "",
    };
    ui.painter().text(
        rect.left_center() + Vec2::new(4.0, 0.0),
        Align2::LEFT_CENTER,
        format!("{text}{arrow}"),
        FontId::proportional(13.0),
        ui.visuals().strong_text_color(),
    );
    resp.clicked()
}

/// A single-line filter box used under a table heading, at the normal font size.
fn filter_edit(ui: &mut Ui, id: Id, text: &mut String) -> egui::Response {
    let r = ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .hint_text("filter")
            .desired_width(f32::INFINITY),
    );
    // Focusing a filter selects its text, so typing replaces it.
    if r.gained_focus() {
        select_all(ui.ctx(), id, text.chars().count());
    }
    r
}

/// Selects every character of the text edit with `id`.
fn select_all(ctx: &egui::Context, id: Id, len: usize) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(len),
            )));
        state.store(ctx, id);
    }
}

fn sort_mark(active: bool, desc: bool) -> Option<bool> {
    active.then_some(desc)
}

// ---------------------------------------------------------------- Processes

fn col_spec(c: Col) -> (&'static str, f32) {
    match c {
        Col::Name => ("Name", 230.0),
        Col::Pid => ("PID", 60.0),
        Col::Parent => ("Parent", 60.0),
        Col::Status => ("Status", 80.0),
        Col::Threads => ("Threads", 60.0),
        Col::Children => ("Children", 70.0),
        Col::Cpu => ("CPU %", 60.0),
        Col::Mem => ("Memory", 90.0),
        Col::Vmem => ("Virtual", 90.0),
        Col::Gpu => ("GPU %", 60.0),
        Col::GpuMem => ("GPU memory", 100.0),
        Col::Disk => ("Disk I/O /s", 100.0),
        Col::Runtime => ("Runtime", 90.0),
        Col::User => ("User", 130.0),
        Col::Path => ("Path", 300.0),
    }
}

fn col_name(c: Col) -> &'static str {
    col_spec(c).0
}

/// The selected process's data, copied out so actions can use it while the UI is drawn.
struct Sel {
    pid: u32,
    name: String,
    path: String,
    cmd: String,
}

fn selected(app: &App) -> Option<Sel> {
    let pid = app.selected?;
    let p = app.s.procs.iter().find(|r| r.pid == pid)?;
    Some(Sel {
        pid,
        name: p.name.clone(),
        path: p.path.clone(),
        cmd: p.cmd.clone(),
    })
}

/// Keyboard shortcuts for the process table. Runs only when no popup or dialog is open.
fn process_keys(app: &mut App, ui: &mut Ui, actions: &mut Vec<Action>) {
    let sel = selected(app);
    let base = ui.scope_id().with("proc_filter");
    let ids: [Id; 3] = [base.with(0), base.with(1), base.with(2)];

    // Most specific combinations first.
    // Delete itself edits the filter; these two end processes.
    if take(ui, ALT_SHIFT, Key::Delete) {
        if let Some(s) = &sel {
            actions.push(Action::EndTask(s.pid, true));
        }
    } else if take(ui, ALT, Key::Delete) {
        if let Some(s) = &sel {
            actions.push(Action::EndTask(s.pid, false));
        }
    }
    if take(ui, CTRL, Key::N) {
        app.new_proc = Some(String::new());
    }
    if take(ui, CTRL, Key::O) {
        if let Some(s) = &sel {
            actions.push(Action::OpenLocation(s.pid));
        }
    }
    if take(ui, CTRL, Key::L) {
        if let Some(s) = &sel {
            actions.push(Action::Copy(s.cmd.clone()));
        }
    }
    if take(ui, CTRL, Key::S) {
        if let Some(s) = &sel {
            actions.push(Action::Url(lookup::search_url(&s.name)));
        }
    }
    // Ctrl+C arrives as a copy event, not a key press.
    let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
    if copy && let Some(s) = &sel {
        actions.push(Action::Copy(s.path.clone()));
    }

    // Filter boxes: Tab cycles, Escape clears.
    let before = app.pfilt.clone();
    let mut filters = app.pfilt.clone();
    let mut focus = app.pfocus;
    filter_keys(ui, &mut filters, &mut focus, &ids);
    if filters != before {
        app.pfilt = filters;
        app.view_dirty = true;
    }
    app.pfocus = focus;

    // Selection moves from any filter box.
    for key in NAV_KEYS {
        if take(ui, NONE, key) && !app.view.is_empty() {
            let n = app.view.len();
            let cur = app
                .selected
                .and_then(|p| app.view.iter().position(|&(i, _)| app.s.procs[i].pid == p))
                .unwrap_or(0);
            let new = nav_index(key, cur, n);
            app.selected = Some(app.s.procs[app.view[new].0].pid);
            // Keep the selection in the same screen slot; the list moves instead. Only when the
            // list runs out (its ends) does the selection itself move on screen.
            app.scroll_req = Some(edge_top(new, app.table_top, app.table_vis));
            app.center_sel = false;
            break;
        }
    }
}

fn processes(app: &mut App, ui: &mut Ui) -> Vec<Action> {
    let mut actions = Vec::new();

    if !app.show_columns && app.new_proc.is_none() && !modal() {
        process_keys(app, ui, &mut actions);
    }
    if app.show_columns {
        columns_popup(app, ui);
    }
    if app.new_proc.is_some() {
        new_process_dialog(app, ui);
    }
    let dialog_open = app.show_columns || app.new_proc.is_some() || modal();

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.checkbox(&mut app.tree, "Tree view").changed() {
            app.view_dirty = true;
        }
        let (icon, tip) = if app.mine_only {
            (Icon::User, "Showing: my processes. Click for all")
        } else {
            (Icon::All, "Showing: all processes. Click for mine")
        };
        if icon_toggle(ui, icon, tip, "Alt+M", app.mine_only) {
            app.mine_only = !app.mine_only;
            app.view_dirty = true;
        }
        let tip = if app.frozen {
            "Frozen: the list is not updating. Click to resume"
        } else {
            "Freeze: stop updating, so nothing moves while you read"
        };
        if icon_toggle(ui, Icon::Freeze, tip, "Alt+F", app.frozen) {
            app.frozen = !app.frozen;
        }
        if icon_button(ui, Icon::Columns, "Columns", "Alt+C", true) {
            app.show_columns = !app.show_columns;
            app.cols_cursor = 0;
        }
        if icon_button(ui, Icon::Plus, "New process", "Ctrl+N", true) {
            app.new_proc = Some(String::new());
        }
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{} shown · Tab moves between filters · arrows move the selection",
                    app.view.len()
                ))
                .weak(),
            );
        });
    });
    if !app.msg.is_empty() {
        ui.label(RichText::new(&app.msg).color(WARN_C));
    }
    ui.add_space(2.0);

    let shown: Vec<Col> = ALL_COLS
        .iter()
        .copied()
        .filter(|c| app.visible.contains(c))
        .collect();
    let base = ui.scope_id().with("proc_filter");
    let ids: [Id; 3] = [base.with(0), base.with(1), base.with(2)];

    // Copies, so the header closure can edit them without borrowing `app`.
    let mut filters = app.pfilt.clone();
    let mut focus = app.pfocus;
    let mut any_focus = false;
    let mut new_sort: Option<Col> = None;

    // Processes that a startup entry launches, marked in the Name column.
    let ptr = ui.ctx().input(|i| i.pointer.latest_pos());
    let mut menu_pid: Option<u32> = None;
    let startup_pids: HashSet<u32> = app
        .startup_items
        .iter()
        .chain(app.startup_tasks.iter())
        .filter_map(|s| pid_for_command(&app.s.procs, s.program()))
        .collect();
    // The wheel moves the selection, exactly as the arrow keys do.
    let gap = ui.spacing().item_spacing.y;
    let (body_h, vis) = list_rows(ui);
    app.table_vis = vis;
    let steps = if dialog_open { 0 } else { wheel_rows(ui, ui.available_rect_before_wrap()) };
    let n = app.view.len();
    let cur = app
        .selected
        .and_then(|p| app.view.iter().position(|&(i, _)| app.s.procs[i].pid == p));
    if steps != 0 && n > 0 {
        let cur = cur.unwrap_or(0);
        let new = step_row(cur, steps, n);
        app.selected = Some(app.s.procs[app.view[new].0].pid);
        app.scroll_req = Some(edge_top(new, app.table_top, vis));
    }
    // Arriving from another tab: show the chosen process in the middle of the list.
    // It holds for a moment, because a fresh sample can reorder the list right after the jump.
    if steps != 0 || ui.input(|i| i.time) > app.center_until {
        app.center_sel = false;
    }
    let cur = app
        .selected
        .and_then(|p| app.view.iter().position(|&(i, _)| app.s.procs[i].pid == p));
    // While the scroll bar is dragged the list moves freely and the selection follows it.
    let dragging = ui.input(|i| i.pointer.any_down());
    if let Some(cur) = cur {
        if app.center_sel {
            app.scroll_req = Some(center_top(cur, vis, n));
        } else if app.scroll_req.is_none() && !dragging {
            // The list changes under the selection as programs start and stop: hold the
            // selection in its screen slot and let the rows around it move.
            let slot = app.table_slot.min(vis - 1);
            app.scroll_req = Some(cur.saturating_sub(slot).min(n.saturating_sub(vis)));
        }
    }
    let view = &app.view;
    let procs = &app.s.procs;
    let selected_pid = app.selected;
    let uptime = app.s.uptime;
    let (sort, desc) = (app.sort, app.sort_desc);
    let scroll_to = app.scroll_req.take();
    let mut first_row: Option<usize> = None;
    let mut clicked_row: Option<usize> = None;

    let mut tb = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .max_scroll_height(body_h);
    if let Some(r) = scroll_to {
        tb = tb.vertical_scroll_offset(r as f32 * (ROW_H + gap));
    }
    for (i, c) in shown.iter().enumerate() {
        let w = col_spec(*c).1;
        tb = tb.column(if i + 1 == shown.len() {
            Column::remainder().at_least(w).clip(true)
        } else {
            Column::initial(w).at_least(40.0).clip(true)
        });
    }
    tb.header(HEAD_H, |mut header| {
        for c in &shown {
            header.col(|ui| {
                if head_label(ui, col_name(*c), sort_mark(sort == *c, desc)) {
                    new_sort = Some(*c);
                }
                if let Some(i) = PROC_FILTERS.iter().position(|f| f == c) {
                    let r = filter_edit(ui, ids[i], &mut filters[i]);
                    if r.has_focus() {
                        focus = i;
                        any_focus = true;
                    }
                }
            });
        }
    })
    .body(|body| {
        body.rows(ROW_H, view.len(), |mut row| {
            if first_row.is_none() {
                first_row = Some(row.index());
            }
            let (pi, depth) = view[row.index()];
            let p: &ProcRow = &procs[pi];
            row.set_selected(selected_pid == Some(p.pid));
            let at_startup = startup_pids.contains(&p.pid);
            for c in &shown {
                row.col(|ui| proc_cell(ui, *c, p, depth, uptime, at_startup));
            }
            let resp = row.response();
            if resp.clicked() || resp.secondary_clicked() {
                actions.push(Action::Select(p.pid));
                clicked_row = Some(row.index());
            }
            if resp.secondary_clicked() {
                menu_pid = Some(p.pid);
            }
        });
    });

    // Right-click radial menu for the process under the pointer.
    if let Some(pid) = menu_pid {
        app.proc_menu = Some((ptr.unwrap_or(egui::Pos2::ZERO), pid));
    }
    if let Some((at, pid)) = app.proc_menu {
        let ctx = ui.ctx().clone();
        let items: Vec<kit_shell::radial::Item<Icon, ProcPick>> = vec![
            kit_shell::radial::Item::new(Icon::Cancel, "End task   (Alt+Delete)", ProcPick::End),
            kit_shell::radial::Item::new(
                Icon::Tree,
                "End process tree   (Alt+Shift+Delete)",
                ProcPick::Tree,
            ),
            kit_shell::radial::Item::new(
                Icon::Folder,
                "Open file location   (Ctrl+O)",
                ProcPick::Open,
            ),
            kit_shell::radial::Item::new(Icon::Copy, "Copy path   (Ctrl+C)", ProcPick::Path),
            kit_shell::radial::Item::new(
                Icon::Terminal,
                "Copy command line   (Ctrl+L)",
                ProcPick::Cmd,
            ),
            kit_shell::radial::Item::new(Icon::Search, "Search online   (Ctrl+S)", ProcPick::Search),
        ];
        match kit_shell::radial::show(&ctx, at, None, items, Vec::new(), Vec::new(), |p, icon, rect, color| {
            draw_icon(p, rect.center(), *icon, color)
        }) {
            Some(kit_shell::radial::Outcome::Picked(pick)) => {
                app.proc_menu = None;
                if let Some(p) = app.s.procs.iter().find(|r| r.pid == pid) {
                    actions.push(match pick {
                        ProcPick::End => Action::EndTask(pid, false),
                        ProcPick::Tree => Action::EndTask(pid, true),
                        ProcPick::Open => Action::OpenLocation(pid),
                        ProcPick::Path => Action::Copy(p.path.clone()),
                        ProcPick::Cmd => Action::Copy(p.cmd.clone()),
                        ProcPick::Search => Action::Url(lookup::search_url(&p.name)),
                    });
                }
            }
            Some(kit_shell::radial::Outcome::Close) => app.proc_menu = None,
            None => {}
        }
    }
    if let Some(t) = first_row {
        app.table_top = t;
    }

    // Keep the selection on screen: after a scroll-bar drag it moves to the nearest row shown.
    if !view.is_empty() {
        let top = scroll_to.unwrap_or(app.table_top);
        app.table_top = top;
        let last = (top + app.table_vis - 1).min(view.len() - 1).max(top);
        if let Some(cur) = selected_pid.and_then(|p| view.iter().position(|&(i, _)| procs[i].pid == p)) {
            let target = cur.clamp(top, last);
            if target != cur && dragging {
                app.selected = Some(procs[view[target].0].pid);
            }
            app.table_slot = target - top;
        }
        // A clicked row stays exactly where it is: it becomes the slot the list is held to.
        if let Some(i) = clicked_row {
            app.table_slot = i.saturating_sub(top);
        }
    }

    // One filter box always has focus: take it back if the user clicked elsewhere.
    if !any_focus && !dialog_open {
        ui.ctx().memory_mut(|m| m.request_focus(ids[focus]));
    }
    if filters != app.pfilt {
        app.pfilt = filters;
        app.view_dirty = true;
    }
    app.pfocus = focus;

    if let Some(col) = new_sort {
        if app.sort == col {
            app.sort_desc = !app.sort_desc;
        } else {
            app.sort = col;
            app.sort_desc = !matches!(col, Col::Name | Col::Status | Col::User | Col::Path);
        }
        app.view_dirty = true;
    }
    actions
}

/// The Columns popup: arrows move, Space toggles, Escape or Alt+C closes.
fn columns_popup(app: &mut App, ui: &mut Ui) {
    let n = ALL_COLS.len();
    if take(ui, NONE, Key::ArrowUp) {
        app.cols_cursor = app.cols_cursor.saturating_sub(1);
    }
    if take(ui, NONE, Key::ArrowDown) {
        app.cols_cursor = (app.cols_cursor + 1).min(n - 1);
    }
    if take(ui, NONE, Key::Space) {
        toggle_col(app, app.cols_cursor);
    }
    if take(ui, NONE, Key::Escape) || take(ui, ALT, Key::C) {
        app.show_columns = false;
        return;
    }

    let mut open = true;
    egui::Window::new("Columns")
        .open(&mut open)
        .anchor(Align2::LEFT_TOP, [8.0, 84.0])
        .collapsible(false)
        .resizable(false)
        .show(ui.ctx(), |ui| {
            for i in 0..n {
                let c = ALL_COLS[i];
                let on = app.visible.contains(&c);
                let locked = LOCKED_COLS.contains(&c);
                let text = format!(
                    "[{}]  {}{}",
                    if on { "x" } else { " " },
                    col_name(c),
                    if locked { "   (always shown)" } else { "" }
                );
                if ui.selectable_label(app.cols_cursor == i, text).clicked() {
                    app.cols_cursor = i;
                    toggle_col(app, i);
                }
            }
            ui.separator();
            ui.weak("Up/Down move · Space toggles · Esc or Alt+C closes");
        });
    if !open {
        app.show_columns = false;
    }
}

fn toggle_col(app: &mut App, i: usize) {
    let c = ALL_COLS[i];
    if LOCKED_COLS.contains(&c) {
        return;
    }
    if !app.visible.remove(&c) {
        app.visible.insert(c);
    }
}

/// Ctrl+N: run a program, folder or document, the same way Win+R does.
fn new_process_dialog(app: &mut App, ui: &mut Ui) {
    if take(ui, NONE, Key::Escape) {
        app.new_proc = None;
        return;
    }
    let mut run = false;
    let mut cancel = false;
    let mut text = app.new_proc.clone().unwrap_or_default();
    egui::Window::new("New process")
        .anchor(Align2::CENTER_TOP, [0.0, 120.0])
        .collapsible(false)
        .resizable(false)
        .show(ui.ctx(), |ui| {
            ui.label("Program, folder or document to open (as in Win+R):");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(380.0)
                    .hint_text("notepad, C:\\path\\file.txt, https://…"),
            );
            edit.request_focus();
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                run = true;
            }
            ui.horizontal(|ui| {
                if ui.button("Run   (Enter)").clicked() {
                    run = true;
                }
                if ui.button("Cancel   (Esc)").clicked() {
                    cancel = true;
                }
            });
        });
    app.new_proc = Some(text.clone());
    if cancel {
        app.new_proc = None;
    } else if run {
        app.new_proc = None;
        let text = text.trim().to_string();
        if !text.is_empty() {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            app.msg = match std::process::Command::new("cmd")
                .raw_arg(format!("/C start \"\" {text}"))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
            {
                Ok(_) => format!("Started {text}"),
                Err(e) => format!("Could not start {text}: {e}"),
            };
        }
    }
}

fn proc_cell(ui: &mut Ui, c: Col, p: &ProcRow, depth: u16, uptime: u64, startup: bool) {
    match c {
        Col::Name => {
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 12.0);
                if startup {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    draw_icon_sized(ui.painter(), r.center(), Icon::Startup, RX_C, 15.0);
                    resp.on_hover_text("Starts by itself when you sign in");
                }
                let tip = if p.cmd.is_empty() {
                    p.name.as_str()
                } else {
                    p.cmd.as_str()
                };
                ui.add(egui::Label::new(&p.name).truncate().selectable(false))
                    .on_hover_text(tip);
            });
        }
        Col::Pid => cell(ui, p.pid.to_string()),
        Col::Parent => cell(
            ui,
            p.parent
                .map(|x| x.to_string())
                .unwrap_or_else(|| "-".into()),
        ),
        Col::Status => cell(ui, p.status.as_str()),
        Col::Threads => cell(
            ui,
            if p.threads == 0 {
                "-".into()
            } else {
                p.threads.to_string()
            },
        ),
        Col::Children => cell(ui, p.children.to_string()),
        Col::Cpu => cell(ui, colored_text(format!("{:.1}", p.cpu), p.cpu)),
        Col::Mem => cell(ui, fmt_bytes(p.mem)),
        Col::Vmem => cell(ui, fmt_bytes(p.vmem)),
        Col::Gpu => match p.gpu {
            Some(g) => cell(ui, colored_text(format!("{g:.1}"), g)),
            None => cell(ui, "-"),
        },
        Col::GpuMem => cell(ui, p.gpu_mem.map(fmt_bytes).unwrap_or_else(|| "-".into())),
        Col::Disk => cell(ui, fmt_rate(p.disk_read + p.disk_write)),
        // Some protected processes report nonsense run times; past boot time is unknown.
        Col::Runtime => cell(ui, runtime_text(p.run_time, uptime)),
        Col::User => cell(ui, p.user.as_str()),
        Col::Path => cell(ui, p.path.as_str()),
    }
}

/// The running process a startup command starts: the one whose executable the command begins
/// with. Shortcuts (.lnk) are not resolved, so they never match.
fn pid_for_command(procs: &[ProcRow], cmd: &str) -> Option<u32> {
    let c = cmd.trim().trim_start_matches('"').to_lowercase();
    if c.is_empty() || c.ends_with(".lnk") {
        return None;
    }
    procs
        .iter()
        .find(|p| !p.path.is_empty() && c.starts_with(&p.path.to_lowercase()))
        .map(|p| p.pid)
}

fn runtime_text(run_time: u64, uptime: u64) -> String {
    if run_time > uptime + 5 {
        "-".to_string()
    } else {
        fmt_duration(run_time)
    }
}

/// Details for the selected process: everything we know, plus local and lookup actions.
fn details(app: &mut App, ui: &mut Ui, actions: &mut Vec<Action>) {
    let Some(sel) = selected(app) else { return };
    let pid = sel.pid;
    let Some(p) = app.s.procs.iter().find(|r| r.pid == pid) else {
        ui.label("That process has exited.");
        return;
    };
    let parent = match p.parent {
        Some(pp) => app
            .s
            .procs
            .iter()
            .find(|r| r.pid == pp)
            .map(|r| format!("{} ({})", r.name, r.pid))
            .unwrap_or_else(|| format!("exited ({pp})")),
        None => "-".into(),
    };
    let kids: Vec<&ProcRow> = app
        .s
        .procs
        .iter()
        .filter(|r| r.parent == Some(pid))
        .collect();
    let kid_list = kids
        .iter()
        .take(12)
        .map(|k| format!("{} ({})", k.name, k.pid))
        .collect::<Vec<_>>()
        .join(", ");
    let kid_text = match kids.len() {
        0 => "none".to_string(),
        n if n > 12 => format!("{n}: {kid_list}, …"),
        n => format!("{n}: {kid_list}"),
    };
    let user = if p.user.is_empty() {
        "-".to_string()
    } else {
        p.user.clone()
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new(&p.name).strong().size(16.0));
        ui.label(RichText::new(format!("PID {}  ·  {}", p.pid, user)).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, Icon::Cancel, "End task", "Alt+Delete", true) {
                actions.push(Action::EndTask(pid, false));
            }
            if icon_button(ui, Icon::Tree, "End process tree", "Alt+Shift+Delete", true) {
                actions.push(Action::EndTask(pid, true));
            }
        });
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if icon_button(ui, Icon::Folder, "Open file location", "Ctrl+O", true) {
            actions.push(Action::OpenLocation(pid));
        }
        if icon_button(ui, Icon::Terminal, "Copy command line", "Ctrl+L", true) {
            actions.push(Action::Copy(p.cmd.clone()));
        }
        if icon_button(ui, Icon::Copy, "Copy path", "Ctrl+C", true) {
            actions.push(Action::Copy(p.path.clone()));
        }
        if icon_button(ui, Icon::Shield, "Check signature (local)", "", true) {
            actions.push(Action::Start(pid, Lookup::Signature, p.path.clone()));
        }
        if icon_button(ui, Icon::Hash, "Compute SHA-256 (local)", "", true) {
            actions.push(Action::Start(pid, Lookup::Hash, p.path.clone()));
        }
        if let Some(h) = app.results.get(&(pid, Lookup::Hash))
            && h.len() == 64
            && icon_button(ui, Icon::Link, "Look up hash on VirusTotal (opens browser)", "", true)
        {
            actions.push(Action::Url(lookup::virustotal_url(h)));
        }
        if icon_button(ui, Icon::Search, "Search what it is online (opens browser)", "Ctrl+S", true) {
            actions.push(Action::Url(lookup::search_url(&p.name)));
        }
    });
    for (kind, label) in [(Lookup::Signature, "Signature"), (Lookup::Hash, "SHA-256")] {
        if app.is_pending(pid, kind) {
            ui.label(RichText::new(format!("{label}: checking…")).weak());
        } else if let Some(text) = app.results.get(&(pid, kind)) {
            ui.label(format!("{label}: {text}"));
        }
    }
    ui.columns(2, |cols| {
        kv_grid(
            &mut cols[0],
            "details_left",
            vec![
                ("User", user),
                ("Parent", parent),
                ("Status", p.status.clone()),
                (
                    "Threads",
                    if p.threads == 0 {
                        "-".into()
                    } else {
                        p.threads.to_string()
                    },
                ),
                ("Child processes", kid_text),
                ("CPU", format!("{:.1}% of the machine", p.cpu)),
                ("Memory (working set)", fmt_bytes(p.mem)),
                ("Virtual memory", fmt_bytes(p.vmem)),
                ("Runtime", runtime_text(p.run_time, app.s.uptime)),
            ],
        );
        kv_grid(
            &mut cols[1],
            "details_right",
            vec![
                (
                    "GPU engine time",
                    p.gpu
                        .map(|g| format!("{g:.1}%"))
                        .unwrap_or_else(|| "-".into()),
                ),
                (
                    "GPU memory (dedicated)",
                    p.gpu_mem.map(fmt_bytes).unwrap_or_else(|| "-".into()),
                ),
                (
                    "Disk I/O",
                    format!(
                        "{} · {} total",
                        fmt_rate(p.disk_read + p.disk_write),
                        fmt_bytes(p.total_read + p.total_written)
                    ),
                ),
                (
                    "Current directory",
                    if p.cwd.is_empty() {
                        "-".into()
                    } else {
                        p.cwd.clone()
                    },
                ),
            ],
        );
    });

    ui.add_space(4.0);
    ui.label(RichText::new("Command line").weak());
    ui.add(
        egui::Label::new(
            RichText::new(if p.cmd.is_empty() {
                "-"
            } else {
                p.cmd.as_str()
            })
            .monospace(),
        )
        .wrap(),
    );
    ui.label(RichText::new("Executable").weak());
    ui.add(
        egui::Label::new(if p.path.is_empty() {
            "-"
        } else {
            p.path.as_str()
        })
        .wrap(),
    );

    ui.label(
        RichText::new(
            "Signature and hash checks run on this PC. A file hash or program name only leaves it when you click a lookup button.",
        )
        .weak()
        .small(),
    );
    // Keep the last line clear of the status bar when the panel is scrolled to the end.
    ui.add_space(12.0);
}

fn kv_grid(ui: &mut Ui, id: &str, rows: Vec<(&str, String)>) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([14.0, 3.0])
        .show(ui, |ui| {
            for (k, v) in rows {
                ui.label(RichText::new(k).weak());
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        });
}

// ---------------------------------------------------------------- Services

const SVC_WIDTHS: [f32; 7] = [250.0, 150.0, 100.0, 90.0, 60.0, 170.0, 400.0];

/// Text a service shows in column `i`, used for its filter and sort.
fn svc_text(s: &ServiceInfo, i: usize) -> String {
    match i {
        0 => s.display.clone(),
        1 => s.name.clone(),
        2 => s.state.to_string(),
        3 => s.start_type.to_string(),
        4 => {
            if s.pid == 0 {
                "-".into()
            } else {
                s.pid.to_string()
            }
        }
        5 => s.account.clone(),
        _ => s.binary.clone(),
    }
}

fn svc_sort_key(s: &ServiceInfo, i: usize) -> String {
    match i {
        4 => format!("{:010}", s.pid),
        _ => svc_text(s, i).to_lowercase(),
    }
}

fn services_tab(app: &mut App, ui: &mut Ui) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.add_space(4.0);

    const OPS: [(Op, &str, &str, Icon); 5] = [
        (Op::Start, "Start", "Ctrl+Shift+S", Icon::Play),
        (Op::Stop, "Stop", "Ctrl+Shift+X", Icon::Stop),
        (Op::Pause, "Pause", "Ctrl+Shift+P", Icon::Pause),
        (Op::Resume, "Resume", "Ctrl+Shift+R", Icon::Continue),
        (Op::Restart, "Restart", "Ctrl+Shift+T", Icon::Restart),
    ];
    let busy = app.svc_busy();
    let sel = app.svc_sel.clone();

    // Hotkeys: Ctrl+Shift combinations, checked before any plain key.
    for (op, _, _, _) in OPS {
        let key = match op {
            Op::Start => Key::S,
            Op::Stop => Key::X,
            Op::Pause => Key::P,
            Op::Resume => Key::R,
            Op::Restart => Key::T,
        };
        if take(ui, CTRL_SHIFT, key)
            && let Some(n) = &sel
            && !busy
        {
            actions.push(Action::Service(n.clone(), op));
        }
    }

    ui.horizontal(|ui| {
        let running = app.services.iter().filter(|s| s.state == "Running").count();
        ui.label(format!("{} services · {running} running", app.services.len()));
        if busy {
            ui.spinner();
        }
        ui.separator();
        for (op, label, keys, icon) in OPS {
            if icon_button(ui, icon, label, keys, sel.is_some() && !busy)
                && let Some(n) = &sel
            {
                actions.push(Action::Service(n.clone(), op));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("Tab moves between filters · click a heading to sort").weak());
        });
    });
    if !app.msg.is_empty() {
        ui.label(RichText::new(&app.msg).color(WARN_C));
    }
    ui.add_space(2.0);

    let base = ui.scope_id().with("svc_filter");
    let ids: Vec<Id> = (0..7).map(|i| base.with(i)).collect();
    let mut filters: Vec<String> = app.svc_filt.to_vec();
    let mut focus = app.svc_focus;
    filter_keys(ui, &mut filters, &mut focus, &ids);
    let filters_before: Vec<String> = app.svc_filt.to_vec();

    let (sort, desc) = (app.svc_sort, app.svc_desc);
    let mut rows: Vec<&ServiceInfo> = app
        .services
        .iter()
        .filter(|s| {
            (0..7).all(|i| {
                let f = filters[i].trim().to_lowercase();
                f.is_empty() || svc_text(s, i).to_lowercase().contains(&f)
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        let o = svc_sort_key(a, sort).cmp(&svc_sort_key(b, sort));
        if desc { o.reverse() } else { o }
    });

    // Arrow keys move the selection from any filter box.
    let mut moved: Option<(usize, usize)> = None;
    for key in NAV_KEYS {
        if take(ui, NONE, key) && !rows.is_empty() {
            let cur = sel
                .as_ref()
                .and_then(|n| rows.iter().position(|s| &s.name == n))
                .unwrap_or(0);
            let new = nav_index(key, cur, rows.len());
            app.svc_sel = Some(rows[new].name.clone());
            moved = Some((cur, new));
            break;
        }
    }
    let gap = ui.spacing().item_spacing.y;
    let (body_h, vis) = list_rows(ui);
    let steps = wheel_rows(ui, ui.available_rect_before_wrap());
    if steps != 0 && !rows.is_empty() {
        let cur = app
            .svc_sel
            .as_ref()
            .and_then(|n| rows.iter().position(|s| &s.name == n))
            .unwrap_or(0);
        let new = step_row(cur, steps, rows.len());
        app.svc_sel = Some(rows[new].name.clone());
        moved = Some((cur, new));
    }
    let scroll_to = moved.map(|(_, new)| edge_top(new, app.svc_top, vis));
    let enter = take(ui, NONE, Key::Enter);
    let mut open_pid: Option<u32> = None;
    let mut first_row: Option<usize> = None;

    // One service is always selected while any is shown.
    let still_shown = app
        .svc_sel
        .as_ref()
        .is_some_and(|n| rows.iter().any(|s| &s.name == n));
    if !still_shown {
        app.svc_sel = rows.first().map(|s| s.name.clone());
    }
    let sel = app.svc_sel.clone();

    let mut new_locals = filters.clone();
    let mut any_focus = false;
    let mut new_sort: Option<usize> = None;
    let ptr = ui.ctx().input(|i| i.pointer.latest_pos());
    let mut menu_at: Option<String> = None;

    let mut tb = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .max_scroll_height(body_h);
    if let Some(r) = scroll_to {
        tb = tb.vertical_scroll_offset(r as f32 * (ROW_H + gap));
    }
    for (i, w) in SVC_WIDTHS.iter().enumerate() {
        tb = tb.column(if i + 1 == SVC_WIDTHS.len() {
            Column::remainder().at_least(*w).clip(true)
        } else {
            Column::initial(*w).at_least(40.0).clip(true)
        });
    }
    tb.header(HEAD_H, |mut header| {
        for i in 0..7 {
            header.col(|ui| {
                if head_label(ui, SVC_COLS[i], sort_mark(sort == i, desc)) {
                    new_sort = Some(i);
                }
                let r = filter_edit(ui, ids[i], &mut new_locals[i]);
                if r.has_focus() {
                    focus = i;
                    any_focus = true;
                }
            });
        }
    })
    .body(|body| {
        body.rows(ROW_H, rows.len(), |mut row| {
            if first_row.is_none() {
                first_row = Some(row.index());
            }
            let s = rows[row.index()];
            row.set_selected(sel.as_deref() == Some(s.name.as_str()));
            for i in 0..7 {
                if i == 2 {
                    row.col(|ui| cell(ui, colored_state(s.state)));
                } else {
                    let text = svc_text(s, i);
                    row.col(|ui| cell(ui, text));
                }
            }
            let resp = row.response();
            if resp.clicked() || resp.secondary_clicked() {
                actions.push(Action::SelectService(s.name.clone()));
            }
            if resp.secondary_clicked() {
                menu_at = Some(s.name.clone());
            }
            if resp.double_clicked() && s.pid != 0 {
                open_pid = Some(s.pid);
            }
        });
    });

    if let Some(t) = first_row {
        app.svc_top = t;
    }
    // Dragging the scroll bar must not hide the selection: it moves to the nearest row shown.
    if scroll_to.is_none() && !rows.is_empty() {
        let top = app.svc_top;
        let last = (top + vis - 1).min(rows.len() - 1).max(top);
        if let Some(cur) = sel.as_ref().and_then(|n| rows.iter().position(|s| &s.name == n)) {
            let target = cur.clamp(top, last);
            if target != cur {
                app.svc_sel = Some(rows[target].name.clone());
            }
        }
    }
    // Enter or a double-click opens the process a running service lives in.
    if enter && let Some(s) = sel.as_ref().and_then(|n| rows.iter().find(|s| &s.name == n)) && s.pid != 0 {
        open_pid = Some(s.pid);
    }
    if let Some(pid) = open_pid {
        app.show_process(pid);
    }

    // Right-click radial menu with the service actions.
    if let Some(n) = menu_at {
        app.svc_menu = Some((ptr.unwrap_or(egui::Pos2::ZERO), n));
    }
    if let Some((at, name)) = app.svc_menu.clone() {
        let ctx = ui.ctx().clone();
        let items: Vec<kit_shell::radial::Item<Icon, Op>> = OPS
            .iter()
            .map(|(op, label, keys, icon)| {
                kit_shell::radial::Item::new(*icon, format!("{label}  ({keys})"), *op).disabled(
                    busy.then(|| "A service action is already running".to_string()),
                )
            })
            .collect();
        match kit_shell::radial::show(&ctx, at, None, items, Vec::new(), Vec::new(), |p, icon, rect, color| {
            draw_icon(p, rect.center(), *icon, color)
        }) {
            Some(kit_shell::radial::Outcome::Picked(op)) => {
                app.svc_menu = None;
                actions.push(Action::Service(name, op));
            }
            Some(kit_shell::radial::Outcome::Close) => app.svc_menu = None,
            None => {}
        }
    }
    if !any_focus && !modal() {
        ui.ctx().memory_mut(|m| m.request_focus(ids[focus]));
    }
    if new_locals != filters_before {
        app.svc_filt = new_locals.try_into().unwrap_or_default();
    }
    app.svc_focus = focus;
    if let Some(i) = new_sort {
        if app.svc_sort == i {
            app.svc_desc = !app.svc_desc;
        } else {
            app.svc_sort = i;
            app.svc_desc = false;
        }
    }
    actions
}

// ----------------------------------------------------------------- Startup

/// Startup sources that have an enable/disable switch (scheduled tasks and RunOnce do not).
const SWITCHABLE: [&str; 3] = ["Registry Run", "Registry Run (32-bit)", "Startup folder"];

/// Starts a startup command: a shortcut opens through Explorer, anything else runs directly.
fn launch(cmd: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let c = cmd.trim();
    if c.to_lowercase().ends_with(".lnk") {
        return std::process::Command::new("explorer")
            .arg(c.trim_matches('"'))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start: {e}"));
    }
    let (exe, args) = if let Some(rest) = c.strip_prefix('"') {
        match rest.find('"') {
            Some(end) => (&rest[..end], rest[end + 1..].trim()),
            None => (rest, ""),
        }
    } else {
        match c.to_lowercase().find(".exe") {
            Some(p) => (&c[..p + 4], c[p + 4..].trim()),
            None => (c, ""),
        }
    };
    let mut command = std::process::Command::new(exe);
    if !args.is_empty() {
        command.raw_arg(args);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start {exe}: {e}"))
}

/// Whether a startup command's program is running now. Shortcuts (.lnk) are not resolved.
fn running_state(cmd: &str, paths: &[String]) -> &'static str {
    let c = cmd.trim().trim_start_matches('"').to_lowercase();
    if c.is_empty() || c.ends_with(".lnk") {
        return "-";
    }
    if paths.iter().any(|p| c.starts_with(p.as_str())) {
        "Running"
    } else {
        "Stopped"
    }
}

const STARTUP_COLS: [(&str, f32); 6] = [
    ("Name", 230.0),
    ("State", 80.0),
    ("Enabled", 70.0),
    ("Started by", 150.0),
    ("Scope", 90.0),
    ("Command", 500.0),
];

fn startup_tab(app: &mut App, ui: &mut Ui) {
    ui.add_space(4.0);
    let base = ui.scope_id().with("startup_filter");
    let ids: Vec<Id> = (0..6).map(|i| base.with(i)).collect();
    let mut filters: Vec<String> = app.startup_filt.to_vec();
    let mut focus = app.startup_focus;
    filter_keys(ui, &mut filters, &mut focus, &ids);
    let before: Vec<String> = app.startup_filt.to_vec();

    // The selected entry, and what its switches can do with it right now.
    let sel_item: Option<StartupItem> = app.startup_sel.as_ref().and_then(|k| {
        app.startup_items
            .iter()
            .chain(app.startup_tasks.iter())
            .find(|s| format!("{}|{}", s.name, s.command) == *k)
            .cloned()
    });
    let running = sel_item
        .as_ref()
        .and_then(|s| pid_for_command(&app.s.procs, s.program()));
    let switchable = sel_item
        .as_ref()
        .is_some_and(|s| SWITCHABLE.contains(&s.source));
    if take(ui, NONE, Key::F5) {
        app.reload_startup();
    }
    // What the right-click menu picked last frame is carried out here, with the toolbar's.
    let picked = app.startup_do.take();
    if picked == Some(StartPick::Refresh) {
        app.reload_startup();
    }
    let mut toggle = (take(ui, CTRL_SHIFT, Key::E) || picked == Some(StartPick::Toggle)) && switchable;
    let mut start = (take(ui, CTRL_SHIFT, Key::S) || picked == Some(StartPick::Start))
        && sel_item.is_some()
        && running.is_none();
    let mut stop = (take(ui, CTRL_SHIFT, Key::X) || picked == Some(StartPick::Stop)) && running.is_some();
    ui.horizontal(|ui| {
        if icon_button(ui, Icon::Restart, "Refresh", "F5", true) {
            app.reload_startup();
        }
        ui.separator();
        let on = sel_item.as_ref().is_some_and(|s| s.enabled);
        toggle |= icon_button(
            ui,
            Icon::Power,
            if on {
                "Disable at sign-in"
            } else {
                "Enable at sign-in"
            },
            "Ctrl+Shift+E",
            switchable,
        );
        start |= icon_button(
            ui,
            Icon::Play,
            "Start now",
            "Ctrl+Shift+S",
            sel_item.is_some() && running.is_none(),
        );
        stop |= icon_button(ui, Icon::Stop, "Stop now", "Ctrl+Shift+X", running.is_some());
        if app.tasks_loading() {
            ui.spinner();
            ui.label(RichText::new("Refreshing scheduled tasks…").weak());
        }
    });
    if toggle && let Some(s) = &sel_item && switchable {
        app.msg = match crate::startup::set_enabled(s, !s.enabled) {
            Ok(()) => {
                app.startup_items = crate::startup::quick_items();
                if s.enabled {
                    format!("{} will not start at sign-in.", s.name)
                } else {
                    format!("{} will start at sign-in.", s.name)
                }
            }
            Err(e) => e,
        };
    }
    if start && let Some(s) = &sel_item {
        app.msg = match launch(&s.command) {
            Ok(()) => format!("Started {}", s.name),
            Err(e) => e,
        };
    }
    if stop && let Some(pid) = running {
        app.msg = app.s.kill(pid, false);
    }
    if !app.msg.is_empty() {
        ui.label(RichText::new(&app.msg).color(WARN_C));
    }
    ui.add_space(2.0);

    let paths: Vec<String> = app
        .s
        .procs
        .iter()
        .filter(|p| !p.path.is_empty())
        .map(|p| p.path.to_lowercase())
        .collect();
    let items: Vec<(&StartupItem, &'static str)> = app
        .startup_items
        .iter()
        .chain(app.startup_tasks.iter())
        .map(|s| (s, running_state(s.program(), &paths)))
        .collect();
    let row_text = |s: &StartupItem, st: &str, i: usize| -> String {
        match i {
            0 => s.name.clone(),
            1 => st.to_string(),
            2 => if s.enabled { "Yes" } else { "No" }.to_string(),
            3 => s.source.to_string(),
            4 => s.scope.to_string(),
            _ => s.program().to_string(),
        }
    };
    let rows: Vec<(&StartupItem, &'static str)> = items
        .into_iter()
        .filter(|(s, st)| {
            (0..6).all(|i| {
                let f = filters[i].trim().to_lowercase();
                f.is_empty() || row_text(s, st, i).to_lowercase().contains(&f)
            })
        })
        .collect();
    let running = rows.iter().filter(|(_, st)| *st == "Running").count();
    ui.label(
        RichText::new(format!(
            "{} entries · {running} running · {} stopped",
            rows.len(),
            rows.iter().filter(|(_, st)| *st == "Stopped").count()
        ))
        .weak(),
    );
    ui.add_space(2.0);

    // Selection: arrows move it, Enter or double-click opens the running program's process.
    let keyof = |s: &StartupItem| format!("{}|{}", s.name, s.command);
    let enter = take(ui, NONE, Key::Enter);
    let cur_idx = app
        .startup_sel
        .as_ref()
        .and_then(|k| rows.iter().position(|(s, _)| &keyof(s) == k))
        .unwrap_or(0);
    let mut moved: Option<(usize, usize)> = None;
    for key in NAV_KEYS {
        if take(ui, NONE, key) && !rows.is_empty() {
            let new = nav_index(key, cur_idx, rows.len());
            moved = Some((cur_idx, new));
            break;
        }
    }
    let gap = ui.spacing().item_spacing.y;
    let (body_h, vis) = list_rows(ui);
    let steps = wheel_rows(ui, ui.available_rect_before_wrap());
    if steps != 0 && !rows.is_empty() {
        moved = Some((cur_idx, step_row(cur_idx, steps, rows.len())));
    }
    if let Some((_, new)) = moved {
        app.startup_sel = Some(keyof(rows[new].0));
    }
    let scroll_to = moved.map(|(_, new)| edge_top(new, app.startup_top, vis));
    let mut first_row: Option<usize> = None;
    if app
        .startup_sel
        .as_ref()
        .is_none_or(|k| !rows.iter().any(|(s, _)| &keyof(s) == k))
    {
        app.startup_sel = rows.first().map(|(s, _)| keyof(s));
    }
    let sel = app.startup_sel.clone();
    let sel_idx = rows.iter().position(|(s, _)| Some(keyof(s)) == sel);
    let row_pids: Vec<Option<u32>> = rows
        .iter()
        .map(|(s, _)| pid_for_command(&app.s.procs, s.program()))
        .collect();
    let mut pick: Option<String> = None;
    let mut dbl: Option<usize> = None;
    let mut menu_row: Option<usize> = None;
    let ptr = ui.ctx().input(|i| i.pointer.latest_pos());

    let mut new_locals = filters.clone();
    let mut any_focus = false;
    let mut tb = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .max_scroll_height(body_h);
    if let Some(r) = scroll_to {
        tb = tb.vertical_scroll_offset(r as f32 * (ROW_H + gap));
    }
    for (i, (_, w)) in STARTUP_COLS.iter().enumerate() {
        tb = tb.column(if i + 1 == STARTUP_COLS.len() {
            Column::remainder().at_least(*w).clip(true)
        } else {
            Column::initial(*w).at_least(40.0).clip(true)
        });
    }
    tb.header(HEAD_H, |mut header| {
        for i in 0..6 {
            header.col(|ui| {
                ui.strong(STARTUP_COLS[i].0);
                let r = filter_edit(ui, ids[i], &mut new_locals[i]);
                if r.has_focus() {
                    focus = i;
                    any_focus = true;
                }
            });
        }
    })
    .body(|body| {
        body.rows(ROW_H, rows.len(), |mut row| {
            let i = row.index();
            if first_row.is_none() {
                first_row = Some(i);
            }
            let (s, st) = rows[i];
            row.set_selected(sel.as_deref() == Some(keyof(s).as_str()));
            row.col(|ui| cell(ui, s.name.as_str()));
            row.col(|ui| {
                let t = match st {
                    "Running" => RichText::new(st).color(RX_C),
                    "Stopped" => RichText::new(st).weak(),
                    _ => RichText::new(st),
                };
                cell(ui, t);
            });
            row.col(|ui| cell(ui, if s.enabled { "Yes" } else { "No" }));
            row.col(|ui| cell(ui, s.source));
            row.col(|ui| cell(ui, s.scope));
            row.col(|ui| cell(ui, s.command.as_str()));
            let resp = row.response();
            if resp.clicked() || resp.secondary_clicked() {
                pick = Some(keyof(s));
            }
            if resp.secondary_clicked() {
                menu_row = Some(i);
            }
            if resp.double_clicked() {
                dbl = Some(i);
            }
        });
    });

    if let Some(t) = first_row {
        app.startup_top = t;
    }
    if scroll_to.is_none() && !rows.is_empty() && let Some(cur) = sel_idx {
        let top = app.startup_top;
        let last = (top + vis - 1).min(rows.len() - 1).max(top);
        let target = cur.clamp(top, last);
        if target != cur {
            app.startup_sel = Some(keyof(rows[target].0));
        }
    }
    if let Some(k) = pick {
        app.startup_sel = Some(k);
    }
    // Right-click radial menu for the entry under the pointer.
    if let Some(i) = menu_row {
        app.startup_menu = Some((ptr.unwrap_or(Pos2::ZERO), i));
    }
    if let Some((at, i)) = app.startup_menu {
        match rows.get(i) {
            None => app.startup_menu = None,
            Some((item, _)) => {
                let (victim_cmd, victim_name) = (item.command.clone(), item.name.clone());
                use kit_shell::radial::Item;
                let live = row_pids[i].is_some();
                let can_switch = SWITCHABLE.contains(&item.source);
                let no = |ok: bool, why: &str| if ok { None } else { Some(why.to_string()) };
                let items: Vec<Item<Icon, StartPick>> = vec![
                    Item::new(
                        Icon::Power,
                        if item.enabled {
                            "Disable at sign-in   (Ctrl+Shift+E)"
                        } else {
                            "Enable at sign-in   (Ctrl+Shift+E)"
                        },
                        StartPick::Toggle,
                    )
                    .disabled(no(can_switch, "This kind of entry has no switch here")),
                    Item::new(Icon::Play, "Start now   (Ctrl+Shift+S)", StartPick::Start)
                        .disabled(no(!live, "Already running")),
                    Item::new(Icon::Stop, "Stop now   (Ctrl+Shift+X)", StartPick::Stop)
                        .disabled(no(live, "Not running")),
                    Item::new(Icon::Link, "Show its process   (Enter)", StartPick::Open)
                        .disabled(no(live, "Not running")),
                    Item::new(Icon::Restart, "Refresh the list   (F5)", StartPick::Refresh),
                    Item::new(Icon::Trash, "Delete from startup", StartPick::Delete)
                        .disabled(no(item.source == "Startup folder", "Only Startup folder shortcuts can be deleted here")),
                ];
                let ctx = ui.ctx().clone();
                match kit_shell::radial::show(&ctx, at, None, items, Vec::new(), Vec::new(), |p, icon, rect, color| {
                    draw_icon(p, rect.center(), *icon, color)
                }) {
                    Some(kit_shell::radial::Outcome::Picked(StartPick::Delete)) => {
                        app.startup_menu = None;
                        app.msg = match std::fs::remove_file(&victim_cmd) {
                            Ok(()) => format!("Removed {victim_name} from startup."),
                            Err(e) => format!("Could not remove {victim_name}: {e}"),
                        };
                        app.reload_startup();
                    }
                    Some(kit_shell::radial::Outcome::Picked(StartPick::Open)) => {
                        app.startup_menu = None;
                        dbl = Some(i);
                    }
                    Some(kit_shell::radial::Outcome::Picked(p)) => {
                        app.startup_menu = None;
                        app.startup_do = Some(p);
                    }
                    Some(kit_shell::radial::Outcome::Close) => app.startup_menu = None,
                    None => {}
                }
            }
        }
    }
    // Open the process for a running entry; stopped entries have nothing to show.
    if let Some(i) = dbl.or(if enter { sel_idx } else { None })
        && let Some(pid) = row_pids[i]
    {
        app.show_process(pid);
    }
    if !any_focus && !modal() {
        ui.ctx().memory_mut(|m| m.request_focus(ids[focus]));
    }
    if new_locals != before {
        app.startup_filt = new_locals.try_into().unwrap_or_default();
    }
    app.startup_focus = focus;
}

// ----------------------------------------------------------------- Performance

/// Performance sections, in list order.
const SECTIONS: [&str; 5] = ["CPU", "Memory", "GPU", "Disk", "Network"];

/// Indices of the sections whose name matches the filter.
fn section_list(filter: &str) -> Vec<usize> {
    let f = filter.trim().to_lowercase();
    (0..SECTIONS.len())
        .filter(|&i| f.is_empty() || SECTIONS[i].to_lowercase().contains(&f))
        .collect()
}

/// Headline, graph series and graph scale for a section's card and its big graph.
fn section_summary(app: &App, i: usize) -> (String, Vec<(&History, Color32)>, f32) {
    let s = &app.s;
    match i {
        0 => (
            format!(
                "{:.0}% · {} cores · {:.2} GHz",
                s.cpu_total,
                s.cores,
                s.cpu_mhz as f64 / 1000.0
            ),
            vec![(&app.h_cpu, CPU_C)],
            100.0,
        ),
        1 => (
            format!(
                "{:.0}% · {} of {}",
                pct(s.mem_used as f64, s.mem_total as f64),
                fmt_bytes(s.mem_used),
                fmt_bytes(s.mem_total)
            ),
            vec![(&app.h_mem, MEM_C)],
            100.0,
        ),
        2 => (
            format!(
                "{:.0}% engine use · {} GPU memory",
                app.gpu_total.min(100.0),
                fmt_bytes(app.gpu_mem_total)
            ),
            vec![(&app.h_gpu, GPU_C)],
            100.0,
        ),
        3 => (
            format!("{} read + write", fmt_rate(s.disk_bps)),
            vec![(&app.h_disk, DISK_C)],
            app.h_disk.max().max(1024.0 * 1024.0),
        ),
        _ => match s.nets.first().and_then(|n| app.h_net.get(&n.name).map(|h| (n, h))) {
            Some((n, h)) => (
                format!("▼ {}   ▲ {}", fmt_rate(n.rx), fmt_rate(n.tx)),
                vec![(&h.rx, RX_C), (&h.tx, TX_C)],
                h.rx.max().max(h.tx.max()).max(1024.0),
            ),
            None => ("no network interface".into(), Vec::new(), 1.0),
        },
    }
}

fn performance(app: &mut App, ui: &mut Ui) {
    // Up/Down, Home/End and paging move through the sections that the filter shows.
    let listed = section_list(&app.perf_filter);
    let cur = listed.iter().position(|&i| i == app.perf_sel).unwrap_or(0);
    for key in NAV_KEYS {
        if take(ui, NONE, key) && !listed.is_empty() {
            app.perf_sel = listed[nav_index(key, cur, listed.len())];
            break;
        }
    }

    egui::Panel::left("perf_list")
        .resizable(true)
        .default_size(250.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.perf_filter)
                    .hint_text("filter sections")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);
            let shown = section_list(&app.perf_filter);
            if !shown.contains(&app.perf_sel)
                && let Some(&first) = shown.first()
            {
                app.perf_sel = first;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for i in shown {
                        if thumbnail(app, ui, i, app.perf_sel == i) {
                            app.perf_sel = i;
                        }
                    }
                });
        });

    egui::CentralPanel::default().show(ui, |ui| {
        let i = app.perf_sel.min(SECTIONS.len() - 1);
        ui.horizontal(|ui| {
            ui.label(RichText::new(SECTIONS[i]).strong().size(18.0));
            if i == 0 {
                ui.add_space(12.0);
                if icon_toggle(ui, Icon::Summary, "Summary graph", "Alt+V", !app.cpu_cores_view) {
                    app.cpu_cores_view = false;
                }
                if icon_toggle(ui, Icon::Grid, "Graph per core", "Alt+V", app.cpu_cores_view) {
                    app.cpu_cores_view = true;
                }
            }
        });
        let (head, series, max) = section_summary(app, i);
        ui.label(RichText::new(head).weak());
        let w = ui.available_width();
        if i == 0 && app.cpu_cores_view {
            // Per-core graphs take the whole rest of the panel and scroll on their own.
            per_core_grid(app, ui, w, ui.available_height());
        } else {
            let h = (ui.available_height() * 0.5).max(160.0);
            let step = INTERVALS[app.interval_idx].1 as f32 / 1000.0;
            let mem_total = app.s.mem_total as f64;
            match i {
                // Memory is tracked as a share of the total; the axis shows it in bytes.
                1 => chart(ui, Vec2::new(w, h), &series, 100.0, step, &|v| {
                    fmt_bytes((v as f64 / 100.0 * mem_total) as u64)
                }),
                3 | 4 => chart(ui, Vec2::new(w, h), &series, nice_ceil(max), step, &|v| fmt_rate(v as f64)),
                _ => chart(ui, Vec2::new(w, h), &series, 100.0, step, &|v| format!("{v:.0}%")),
            }
            ui.add_space(8.0);
            let mut open_pid = None;
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    match i {
                        0 => open_pid = process_bar(app, ui, |p| p.cpu as f64, |v| format!("{v:.1}% of CPU")),
                        1 => open_pid = process_bar(app, ui, |p| p.mem as f64, |v| fmt_bytes(v as u64)),
                        3 => open_pid = process_bar(app, ui, |p| p.disk_read + p.disk_write, fmt_rate),
                        4 => {
                            adapter_bar(app, ui);
                        }
                        _ => {}
                    }
                    if i <= 4 {
                        ui.add_space(8.0);
                    }
                    section_details(app, ui, i);
                });
            // A click on a memory segment opens that program in the Processes tab.
            if let Some(pid) = open_pid {
                app.show_process(pid);
            }
        }
    });
}

/// One section as a card in the left list: name, headline and a small graph. True when clicked.
fn thumbnail(app: &App, ui: &mut Ui, i: usize, selected: bool) -> bool {
    let (head, series, max) = section_summary(app, i);
    let w = ui.available_width();
    let fill = if selected {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let resp = egui::Frame::new()
        .fill(fill)
        .corner_radius(6.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(w - 16.0);
            ui.label(RichText::new(SECTIONS[i]).strong());
            ui.label(RichText::new(head).small().weak());
            graph(ui, Vec2::new(w - 16.0, 44.0), &series, max);
        })
        .response
        .interact(Sense::click());
    ui.add_space(6.0);
    resp.clicked()
}

/// Every core's graph in a grid, for the CPU section's Per core view.
fn per_core_grid(app: &App, ui: &mut Ui, w: f32, h: f32) {
    let cols = ((w / 150.0).floor() as usize).max(1);
    let cw = (w - (cols as f32 - 1.0) * 8.0) / cols as f32;
    egui::ScrollArea::vertical()
        .max_height(h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("core_grid")
                .num_columns(cols)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    for (i, hist) in app.h_cores.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(format!("Core {i}  {:.0}%", hist.latest())).small());
                            graph(ui, Vec2::new(cw, 80.0), &[(hist, CPU_C)], 100.0);
                        });
                        if (i + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
}

/// Narrowest a segment may be, in pixels, before it is folded into "Other".
const MIN_SEG_PX: f32 = 8.0;

/// A stacked bar that is 100% of its items. Each item is (name, value, the pid to open when
/// its segment is clicked). Items narrower than `MIN_SEG_PX` at the current width are folded
/// into one "Other" segment, so a wider window shows more programs. Returns a clicked pid.
fn stacked_bar(
    ui: &mut Ui,
    mut items: Vec<(String, f64, Option<u32>)>,
    fmt: fn(f64) -> String,
) -> Option<u32> {
    const PALETTE: [Color32; 10] = [
        CPU_C,
        MEM_C,
        DISK_C,
        GPU_C,
        RX_C,
        TX_C,
        HOT_C,
        Color32::from_rgb(0xe0, 0x7a, 0xc0),
        Color32::from_rgb(0x8f, 0xb8, 0x4a),
        Color32::from_rgb(0x6f, 0x9f, 0xd8),
    ];
    items.retain(|(_, v, _)| *v > 0.0);
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f64 = items.iter().map(|(_, v, _)| v).sum();

    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    if total <= 0.0 {
        return None;
    }

    let min_frac = (MIN_SEG_PX / rect.width().max(1.0)) as f64;
    let mut segs: Vec<(String, f64, Option<u32>)> = Vec::new();
    let mut other = 0.0;
    for (name, v, pid) in items {
        if v / total >= min_frac {
            segs.push((name, v, pid));
        } else {
            other += v;
        }
    }
    if other > 0.0 {
        segs.push(("Other".into(), other, None));
    }

    let mut clicked = None;
    let mut x = rect.left();
    for (k, (name, v, pid)) in segs.iter().enumerate() {
        let frac = *v / total;
        let seg = egui::Rect::from_min_max(
            Pos2::new(x, rect.top()),
            Pos2::new(x + frac as f32 * rect.width(), rect.bottom()),
        );
        x = seg.right();
        let color = if pid.is_some() {
            PALETTE[k % PALETTE.len()]
        } else {
            Color32::from_gray(90)
        };
        painter.rect_filled(seg, 0.0, color);
        if seg.width() > 90.0 {
            painter.text(
                seg.left_center() + Vec2::new(6.0, 0.0),
                Align2::LEFT_CENTER,
                name.as_str(),
                FontId::proportional(12.0),
                Color32::BLACK,
            );
        }
        let resp = ui
            .interact(seg, ui.scope_id().with(("bar_seg", k)), Sense::click())
            .on_hover_text(format!(
                "{name} · {} · {:.1}%{}",
                fmt(*v),
                frac * 100.0,
                if pid.is_some() {
                    "\nClick to open it in Processes"
                } else {
                    ""
                }
            ));
        if resp.clicked() {
            clicked = *pid;
        }
    }
    clicked
}

/// Programs as one stacked bar (100% = the sum over all processes). Programs are grouped by
/// name, and the pid of a group is its largest process.
fn process_bar(
    app: &App,
    ui: &mut Ui,
    value: impl Fn(&ProcRow) -> f64,
    fmt: fn(f64) -> String,
) -> Option<u32> {
    // name -> (total, pid of its largest process, that process's value)
    let mut groups: HashMap<&str, (f64, u32, f64)> = HashMap::new();
    for p in &app.s.procs {
        let v = value(p);
        let e = groups.entry(p.name.as_str()).or_insert((0.0, p.pid, 0.0));
        e.0 += v;
        if v > e.2 {
            e.1 = p.pid;
            e.2 = v;
        }
    }
    let items = groups
        .into_iter()
        .map(|(name, (v, pid, _))| (name.to_string(), v, Some(pid)))
        .collect();
    stacked_bar(ui, items, fmt)
}

/// Network as one stacked bar with a segment per adapter. Windows does not report traffic per
/// process, so these segments do not open a process.
fn adapter_bar(app: &App, ui: &mut Ui) -> Option<u32> {
    let items = app
        .s
        .nets
        .iter()
        .map(|n| (n.name.clone(), n.rx + n.tx, None))
        .collect();
    stacked_bar(ui, items, fmt_rate)
}

/// Figures under the big graph for the selected section.
fn section_details(app: &App, ui: &mut Ui, i: usize) {
    let s = &app.s;
    let hw = match i {
        0 => &app.hw.cpu,
        1 => &app.hw.mem,
        2 => &app.hw.gpu,
        3 => &app.hw.disk,
        _ => &app.hw.net,
    };
    ui.label(RichText::new("Hardware").strong());
    if !app.hw.loaded {
        ui.label(RichText::new("Reading hardware details…").weak());
    }
    for line in hw {
        ui.label(line.as_str());
    }
    ui.add_space(6.0);
    match i {
        0 => {
            ui.label(format!(
                "{} logical cores · {:.2} GHz · {} processes · {} threads · {} handles",
                s.cores,
                s.cpu_mhz as f64 / 1000.0,
                s.perf.processes,
                s.perf.threads,
                s.perf.handles
            ));
            ui.label(format!("Up {}", fmt_duration(s.uptime)));
        }
        1 => {
            egui::Grid::new("mem_grid")
                .num_columns(4)
                .spacing([28.0, 4.0])
                .show(ui, |ui| {
                    stat(ui, "In use", fmt_bytes(s.mem_used));
                    stat(ui, "Available", fmt_bytes(s.mem_avail));
                    stat(ui, "Cached", fmt_bytes(s.perf.cached));
                    stat(
                        ui,
                        "Free",
                        fmt_bytes(s.mem_total.saturating_sub(s.mem_used)),
                    );
                    ui.end_row();
                    stat(
                        ui,
                        "Committed",
                        format!(
                            "{} / {}",
                            fmt_bytes(s.perf.commit_total),
                            fmt_bytes(s.perf.commit_limit)
                        ),
                    );
                    stat(ui, "Paged pool", fmt_bytes(s.perf.kernel_paged));
                    stat(ui, "Non-paged pool", fmt_bytes(s.perf.kernel_nonpaged));
                    stat(
                        ui,
                        "Swap used",
                        format!("{} / {}", fmt_bytes(s.swap_used), fmt_bytes(s.swap_total)),
                    );
                    ui.end_row();
                });
        }
        2 => {
            ui.label(format!(
                "{:.0}% engine use, summed over processes",
                app.gpu_total.min(100.0)
            ));
            ui.label(format!(
                "{} dedicated GPU memory in use by processes",
                fmt_bytes(app.gpu_mem_total)
            ));
            ui.label(RichText::new("Per-process GPU figures are on the Processes tab.").weak());
        }
        3 => {
            ui.label(RichText::new("Volumes").strong());
            let w = ui.available_width();
            for d in &s.disks {
                let used = d.total.saturating_sub(d.avail);
                let frac = if d.total > 0 {
                    used as f32 / d.total as f32
                } else {
                    0.0
                };
                ui.label(format!(
                    "{}{}  ·  {}  ·  {}   —   {} free of {}",
                    d.mount,
                    if d.name.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", d.name)
                    },
                    d.fs,
                    d.kind,
                    fmt_bytes(d.avail),
                    fmt_bytes(d.total)
                ));
                ui.add(egui::ProgressBar::new(frac).desired_width(w.min(600.0)));
                ui.add_space(4.0);
            }
        }
        _ => {
            let w = ui.available_width();
            if s.nets.is_empty() {
                ui.label(RichText::new("No network interfaces reported.").weak());
            }
            for n in &s.nets {
                let Some(h) = app.h_net.get(&n.name) else {
                    continue;
                };
                let max = h.rx.max().max(h.tx.max()).max(1024.0);
                ui.label(RichText::new(&n.name).strong());
                ui.label(format!(
                    "▼ {}   ▲ {}   ·   total received {}, sent {}{}",
                    fmt_rate(n.rx),
                    fmt_rate(n.tx),
                    fmt_bytes(n.total_rx),
                    fmt_bytes(n.total_tx),
                    if n.errors > 0 {
                        format!("   ·   errors {}", n.errors)
                    } else {
                        String::new()
                    }
                ));
                let step = INTERVALS[app.interval_idx].1 as f32 / 1000.0;
                chart(ui, Vec2::new(w, 130.0), &[(&h.rx, RX_C), (&h.tx, TX_C)], nice_ceil(max), step, &|v| {
                    fmt_rate(v as f64)
                });
                ui.add_space(6.0);
            }
        }
    }
}

fn stat(ui: &mut Ui, label: &str, value: String) {
    ui.label(RichText::new(label).weak());
    ui.label(value);
}

/// A byte rate rounded up to a round figure (1, 2 or 5 times a power of ten, in B, KB, MB…),
/// so the axis of a rate graph reads in whole steps.
fn nice_ceil(v: f32) -> f32 {
    let mut unit = 1.0f32;
    while v / unit >= 1024.0 {
        unit *= 1024.0;
    }
    let m = v / unit;
    // Only figures whose quarters are also round, since the axis is marked in quarters.
    let step = [1.0, 4.0, 8.0, 20.0, 40.0, 80.0, 100.0, 200.0, 400.0, 800.0, 1024.0]
        .into_iter()
        .find(|s| *s >= m)
        .unwrap_or(1024.0);
    step * unit
}

/// The time of day now, in seconds, by the PC's own clock.
fn clock_secs() -> f64 {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    t.wHour as f64 * 3600.0 + t.wMinute as f64 * 60.0 + t.wSecond as f64 + t.wMilliseconds as f64 / 1000.0
}

/// A full graph with axes: values up the left side in their own unit (`label` turns a value
/// into text), and the time of day under each vertical grid line. `step` is the seconds
/// between samples, which is what places the time lines.
fn chart(
    ui: &mut Ui,
    size: Vec2,
    series: &[(&History, Color32)],
    max: f32,
    step: f32,
    label: &dyn Fn(f32) -> String,
) {
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let weak = ui.visuals().weak_text_color();
    let font = FontId::proportional(11.0);
    let grid = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.8));
    let p = ui.painter_at(outer);
    // Room for the widest value on the left and one line of times underneath.
    let gutter = (0..=4)
        .map(|k| p.layout_no_wrap(label(max * k as f32 / 4.0), font.clone(), weak).size().x)
        .fold(0.0, f32::max)
        + 10.0;
    let rect = egui::Rect::from_min_max(
        Pos2::new(outer.left() + gutter, outer.top() + 6.0),
        Pos2::new(outer.right(), outer.bottom() - 18.0),
    );
    p.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);

    // Values: a line and a figure at each quarter.
    for k in 0..=4 {
        let y = rect.bottom() - rect.height() * k as f32 / 4.0;
        if k > 0 && k < 4 {
            p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], grid);
        }
        p.text(
            Pos2::new(rect.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            label(max * k as f32 / 4.0),
            font.clone(),
            weak,
        );
    }

    // Time: lines on round clock times, so they travel left with the data.
    let per_px = step.max(0.05) * (HIST as f32 - 1.0) / rect.width();
    let span = per_px * rect.width();
    let every = [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0]
        .into_iter()
        .find(|e| span / e <= (rect.width() / 110.0).max(2.0))
        .unwrap_or(3600.0) as f64;
    let now = clock_secs();
    let mut t = (now / every).floor() * every;
    while now - t <= span as f64 {
        let x = rect.right() - (now - t) as f32 / per_px;
        p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], grid);
        let day = t.rem_euclid(86_400.0) as u32;
        let text = if every >= 60.0 {
            format!("{:02}:{:02}", day / 3600, day % 3600 / 60)
        } else {
            format!("{:02}:{:02}:{:02}", day / 3600, day % 3600 / 60, day % 60)
        };
        let w = p.layout_no_wrap(text.clone(), font.clone(), weak).size().x;
        // A label that would run off either end is left out, not cut.
        if x - w / 2.0 >= rect.left() && x + w / 2.0 <= rect.right() {
            p.text(Pos2::new(x, rect.bottom() + 3.0), Align2::CENTER_TOP, text, font.clone(), weak);
        }
        t -= every;
    }

    plot(&ui.painter_at(rect), rect, series, max);
}

/// Draws series as lines against `max`, newest sample on the right. No axes: for the small
/// graphs, where the headline beside them gives the figure.
fn graph(ui: &mut Ui, size: Vec2, series: &[(&History, Color32)], max: f32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    for k in 1..4 {
        let y = rect.top() + rect.height() * k as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, GRID_C),
        );
    }
    plot(&painter, rect, series, max);
}

/// The lines themselves, with a soft fill under each.
fn plot(painter: &egui::Painter, rect: egui::Rect, series: &[(&History, Color32)], max: f32) {
    let step = rect.width() / (HIST as f32 - 1.0);
    let max = max.max(f32::EPSILON);
    for (h, color) in series {
        let n = h.len();
        if n < 2 {
            continue;
        }
        let pts: Vec<Pos2> = h
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = rect.right() - (n - 1 - i) as f32 * step;
                let y = rect.bottom() - (v.clamp(0.0, max) / max) * rect.height();
                Pos2::new(x, y)
            })
            .collect();
        // A soft fill under the line makes the level readable at a glance.
        let fill = color.gamma_multiply(0.16);
        let mut mesh = egui::Mesh::default();
        for (i, p) in pts.iter().enumerate() {
            mesh.colored_vertex(*p, fill);
            mesh.colored_vertex(Pos2::new(p.x, rect.bottom()), fill);
            if i > 0 {
                let b = i as u32 * 2;
                mesh.add_triangle(b - 2, b - 1, b);
                mesh.add_triangle(b - 1, b, b + 1);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(pts, Stroke::new(1.6, *color)));
    }
}

// ----------------------------------------------------------------- helpers

/// One non-wrapping table cell: long text is truncated so rows keep the same height.
fn cell(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).truncate().selectable(false));
}

fn colored_state(state: &'static str) -> RichText {
    let t = RichText::new(state);
    match state {
        "Running" => t.color(RX_C),
        "Stopped" => t.weak(),
        _ => t,
    }
}

fn colored_text(text: String, value: f32) -> RichText {
    let t = RichText::new(text);
    if value >= 50.0 {
        t.color(HOT_C)
    } else if value >= 20.0 {
        t.color(WARN_C)
    } else {
        t
    }
}

fn pct(part: f64, whole: f64) -> f64 {
    if whole > 0.0 {
        part / whole * 100.0
    } else {
        0.0
    }
}

pub fn fmt_bytes(b: u64) -> String {
    const K: f64 = 1024.0;
    let b = b as f64;
    if b >= K * K * K {
        format!("{:.1} GB", b / (K * K * K))
    } else if b >= K * K {
        format!("{:.0} MB", b / (K * K))
    } else if b >= K {
        format!("{:.0} KB", b / K)
    } else {
        format!("{b:.0} B")
    }
}

fn fmt_rate(bps: f64) -> String {
    if bps < 1.0 {
        "0 B/s".into()
    } else {
        format!("{}/s", fmt_bytes(bps as u64))
    }
}

pub fn fmt_duration(secs: u64) -> String {
    let (d, h, m, s) = (
        secs / 86_400,
        secs % 86_400 / 3600,
        secs % 3600 / 60,
        secs % 60,
    );
    if d > 0 {
        format!("{d}d {h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

// ------------------------------------------------------------ Help and About

/// True while Help or About is open: the tab underneath then leaves the keyboard alone.
static MODAL: AtomicBool = AtomicBool::new(false);

fn modal() -> bool {
    MODAL.load(Ordering::Relaxed)
}

/// Loads the icon once, for the title bar and the About box.
fn load_icon(app: &mut App, ctx: &egui::Context) {
    if app.icon_tried {
        return;
    }
    app.icon_tried = true;
    if let Some((w, h, rgba)) = crate::icon::rgba() {
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        app.icon_tex = Some(ctx.load_texture("hawgtie-icon", img, egui::TextureOptions::LINEAR));
    }
}

fn icon_image(app: &App, size: f32) -> Option<egui::Image<'static>> {
    app.icon_tex.as_ref().map(|t| {
        egui::Image::new(egui::load::SizedTexture::new(t.id(), Vec2::splat(size)))
    })
}

/// A small rounded label, for the version and platform in the About box.
fn chip(ui: &mut Ui, text: impl Into<String>) {
    egui::Frame::new()
        .fill(ui.visuals().widgets.inactive.bg_fill)
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small());
        });
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).small().weak());
    ui.add_space(2.0);
}

/// The About box photographs, loaded the first time the box opens.
pub struct Art {
    arena: egui::TextureHandle,
    hog_run: egui::TextureHandle,
    hog_tied: egui::TextureHandle,
    wrangler: egui::TextureHandle,
}

fn load_art(ctx: &egui::Context) -> Option<Art> {
    let tex = |name: &str, bytes: &[u8]| -> Option<egui::TextureHandle> {
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let img = egui::ColorImage::from_rgba_unmultiplied(size, &img);
        Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR))
    };
    Some(Art {
        arena: tex("about-arena", include_bytes!("../assets/about/arena.jpg"))?,
        hog_run: tex("about-hog-run", include_bytes!("../assets/about/hog_run.png"))?,
        hog_tied: tex("about-hog-tied", include_bytes!("../assets/about/hog_tied.png"))?,
        wrangler: tex("about-wrangler", include_bytes!("../assets/about/wrangler.png"))?,
    })
}

/// Smooth 0..1 ramp of `x` between `a` and `b`.
fn ramp(x: f32, a: f32, b: f32) -> f32 {
    let u = ((x - a) / (b - a)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
}

/// Paints a photo `width` wide, centred on `center`.
fn sprite(ui: &Ui, tex: &egui::TextureHandle, center: Pos2, width: f32, stretch: Vec2, angle: f32, alpha: f32) {
    let sz = tex.resolution_vec2();
    let size = Vec2::new(width * stretch.x, width * sz.y / sz.x * stretch.y);
    egui::Image::new(tex)
        .rotate(angle, Vec2::splat(0.5))
        .tint(fade(Color32::WHITE, alpha))
        .paint_at(ui, egui::Rect::from_center_size(center, size));
}

/// A lariat: a dark core with a tan strand over it.
fn rope(p: &egui::Painter, pts: Vec<Pos2>, alpha: f32) {
    p.add(Shape::line(pts.clone(), Stroke::new(3.6, fade(Color32::from_rgb(0x4a, 0x35, 0x1c), alpha))));
    p.add(Shape::line(pts, Stroke::new(2.0, fade(Color32::from_rgb(0xdd, 0xbb, 0x7e), alpha))));
}

/// A rope hanging from `a` to `b` with `sag` pixels of slack.
fn hanging(a: Pos2, b: Pos2, sag: f32) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let u = i as f32 / 24.0;
            let p = a + (b - a) * u;
            Pos2::new(p.x, p.y + sag * 4.0 * u * (1.0 - u))
        })
        .collect()
}

fn ellipse(c: Pos2, rx: f32, ry: f32) -> Vec<Pos2> {
    (0..=40)
        .map(|i| {
            let a = i as f32 / 40.0 * std::f32::consts::TAU;
            Pos2::new(c.x + rx * a.cos(), c.y + ry * a.sin())
        })
        .collect()
}

/// The runaway program: a little window with its CPU pinned, before it shows its true shape.
fn runaway_window(p: &egui::Painter, c: Pos2, size: Vec2, alpha: f32) {
    let r = egui::Rect::from_center_size(c, size);
    p.rect_filled(r.translate(Vec2::new(3.0, 5.0)), 7.0, fade(Color32::from_black_alpha(110), alpha));
    p.rect_filled(r, 7.0, fade(Color32::from_rgb(0xf4, 0xf5, 0xf7), alpha));
    let bar = egui::Rect::from_min_size(r.min, Vec2::new(r.width(), r.height() * 0.24));
    p.rect_filled(bar, egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, fade(Color32::from_rgb(0x2b, 0x33, 0x40), alpha));
    for (i, col) in [BAD_C, WARN_C, RX_C].into_iter().enumerate() {
        p.circle_filled(Pos2::new(bar.left() + 10.0 + i as f32 * 9.0, bar.center().y), 2.6, fade(col, alpha));
    }
    p.text(
        Pos2::new(r.center().x, r.top() + r.height() * 0.44),
        Align2::CENTER_CENTER,
        "runaway.exe",
        FontId::proportional(r.height() * 0.15),
        fade(Color32::from_rgb(0x2a, 0x2f, 0x38), alpha),
    );
    let meter = egui::Rect::from_min_size(
        Pos2::new(r.left() + 10.0, r.top() + r.height() * 0.60),
        Vec2::new(r.width() - 20.0, r.height() * 0.13),
    );
    p.rect_filled(meter, 3.0, fade(BAD_C, alpha));
    p.text(
        Pos2::new(r.center().x, r.top() + r.height() * 0.86),
        Align2::CENTER_CENTER,
        "CPU 100% · Not responding",
        FontId::proportional(r.height() * 0.11),
        fade(BAD_C, alpha),
    );
}

const HERO: Vec2 = Vec2::new(660.0, 280.0);
/// Seconds for one telling of the story before it starts again.
const STORY: f32 = 15.0;

/// The About box's moving picture: a runaway program bolts into the arena, shows itself to be a
/// hog, and the wrangler ropes and ties it. `t` is seconds since the box opened.
fn hero(ui: &mut Ui, art: &Art, t: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(HERO, Sense::click());
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    inner.set_clip_rect(rect.intersect(ui.clip_rect()));
    let ui = &inner;
    let p = ui.painter();
    let t = t % STORY;

    egui::Image::new(&art.arena)
        .corner_radius(egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 })
        .paint_at(ui, rect);

    let ground = rect.bottom() - 44.0;
    let (t_morph, t_hog, t_throw, t_catch) = (1.7, 2.4, 2.9, 3.6);
    let catch_x = rect.left() + rect.width() * 0.63;

    // Dust motes drifting in the low sun, all the time.
    for i in 0..22 {
        let f = i as f32;
        let seed = (f * 12.9898).sin() * 43758.547;
        let rnd = seed - seed.floor();
        let x = rect.left() + ((rnd * rect.width() + t * (6.0 + rnd * 10.0)) % rect.width());
        let y = rect.top() + 70.0 + ((f * 37.0) % 150.0) + (t * 0.7 + f).sin() * 6.0;
        let a = 0.12 + 0.16 * (t * 1.3 + f * 2.1).sin().abs();
        p.circle_filled(Pos2::new(x, y), 1.0 + rnd * 1.6, fade(Color32::from_rgb(0xff, 0xd9, 0x9a), a));
    }

    // The wrangler, breathing a little, and the point the rope leaves the hand.
    let wr_w = 172.0;
    let wr_h = wr_w * art.wrangler.resolution_vec2().y / art.wrangler.resolution_vec2().x;
    let lean = if t < t_catch { (t * 5.0).sin() * 0.012 } else { -0.03 * ramp(t, t_catch, t_catch + 0.3) };
    let wr_c = Pos2::new(rect.left() + 112.0, ground + 22.0 - wr_h / 2.0);
    let hand = Pos2::new(wr_c.x - wr_w / 2.0 + wr_w * 0.90, wr_c.y - wr_h / 2.0 + wr_h * 0.21);

    // The runaway: where it is now. It bolts in from the right and slows as the rope bites.
    let run = ramp(t, 0.0, t_catch + 0.2);
    let x = rect.right() + 150.0 + (catch_x - rect.right() - 150.0) * (t / t_catch).min(1.0).powf(0.85);
    let gallop = -((t * 12.0).sin().abs()) * 9.0 * (1.0 - ramp(t, t_catch - 0.1, t_catch));
    let hog_w = 196.0;
    let run_c = Pos2::new(x, ground - 34.0 + gallop);
    let tied_c = Pos2::new(catch_x, ground - 22.0);
    let _ = run;

    // Dust kicked up behind it while it runs.
    if t < t_catch + 0.5 {
        for k in 0..7 {
            let age = (t * 2.6 + k as f32 / 7.0).fract();
            let c = Pos2::new(x + 70.0 + age * 70.0, ground + 8.0 - age * 26.0);
            let a = (1.0 - age) * 0.30 * (1.0 - ramp(t, t_catch, t_catch + 0.5));
            p.circle_filled(c, 5.0 + age * 16.0, fade(Color32::from_rgb(0xc9, 0x9a, 0x62), a));
        }
    }

    sprite(ui, &art.wrangler, wr_c, wr_w, Vec2::splat(1.0), lean, 1.0);

    // Act 1: the program, shaking with effort. Act 2: it turns into the hog it always was.
    let m = ramp(t, t_morph, t_hog);
    if m < 1.0 {
        let shake = Vec2::new((t * 61.0).sin() * 2.0, (t * 47.0).cos() * 2.0);
        let squish = Vec2::new(1.0 + 0.45 * (m * std::f32::consts::PI).sin(), 1.0 - 0.25 * m);
        runaway_window(p, run_c + shake, Vec2::new(132.0, 92.0) * squish, 1.0 - m);
    }
    if m > 0.0 && m < 1.0 {
        let glow = (m * std::f32::consts::PI).sin();
        p.circle_filled(run_c, 30.0 + m * 70.0, fade(Color32::from_rgb(0xff, 0xe6, 0xb0), glow * 0.45));
        for k in 0..12 {
            let a = k as f32 / 12.0 * std::f32::consts::TAU + t * 3.0;
            let d = Vec2::new(a.cos(), a.sin());
            p.line_segment(
                [run_c + d * (30.0 + m * 60.0), run_c + d * (44.0 + m * 90.0)],
                Stroke::new(2.0, fade(Color32::WHITE, glow * 0.8)),
            );
        }
    }
    if m > 0.0 && t < t_catch {
        let pop = 0.55 + 0.45 * m + 0.12 * (m * std::f32::consts::PI).sin();
        let tilt = (t * 12.0).sin() * 0.05;
        sprite(ui, &art.hog_run, run_c, hog_w * pop, Vec2::splat(1.0), tilt, m);
    }

    // The lasso: spinning overhead, thrown, then drawn tight.
    if t < t_throw {
        let c = hand + Vec2::new(-6.0, -46.0);
        let spin = t * 9.0;
        let ring = ellipse(c, 40.0, 9.0 + 5.0 * spin.sin().abs());
        let hold = Pos2::new(c.x + 40.0 * spin.cos(), c.y + 12.0 * spin.sin());
        rope(p, hanging(hand, hold, 4.0), 1.0);
        rope(p, ring, 1.0);
    } else if t < t_catch {
        let u = ramp(t, t_throw, t_catch);
        let from = hand + Vec2::new(-6.0, -46.0);
        let mut c = from + (run_c - from) * u;
        c.y -= 70.0 * (u * std::f32::consts::PI).sin();
        rope(p, hanging(hand, c, 26.0 * (1.0 - u)), 1.0);
        rope(p, ellipse(c, 40.0 + 14.0 * u, 12.0 + 20.0 * u), 1.0);
    } else {
        let u = t - t_catch;
        // The hog lands on its side and settles with a bounce.
        let bounce = (-5.0 * u).exp() * (u * 17.0).cos();
        let stretch = Vec2::new(1.0 + 0.10 * bounce, 1.0 - 0.16 * bounce);
        let c = tied_c + Vec2::new(0.0, 8.0 * bounce);
        let burst = 1.0 - ramp(u, 0.0, 0.55);
        if burst > 0.0 {
            p.circle_filled(tied_c, 40.0 + u * 190.0, fade(Color32::WHITE, burst * 0.35));
            for k in 0..10 {
                let a = k as f32 / 10.0 * std::f32::consts::PI + std::f32::consts::PI;
                let d = Vec2::new(a.cos() * 1.5, a.sin() * 0.6);
                p.circle_filled(
                    tied_c + Vec2::new(0.0, 28.0) + d * (30.0 + u * 120.0),
                    8.0 + u * 26.0,
                    fade(Color32::from_rgb(0xc9, 0x9a, 0x62), burst * 0.45),
                );
            }
        }
        sprite(ui, &art.hog_tied, c, hog_w, stretch, 0.0, 1.0);
        let knot = c + Vec2::new(-18.0, 32.0);
        let sway = (t * 2.2).sin() * 2.0;
        rope(p, hanging(hand, knot, 10.0 + sway + 22.0 * (-3.0 * u).exp()), 1.0);
    }

    // The name arrives once the job is done.
    let top = egui::Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + 120.0));
    let mut shade = egui::Mesh::default();
    let dark = Color32::from_black_alpha(150);
    shade.colored_vertex(top.left_top(), dark);
    shade.colored_vertex(top.right_top(), dark);
    shade.colored_vertex(top.right_bottom(), Color32::TRANSPARENT);
    shade.colored_vertex(top.left_bottom(), Color32::TRANSPARENT);
    shade.add_triangle(0, 1, 2);
    shade.add_triangle(0, 2, 3);
    let title = ramp(t, t_catch + 0.25, t_catch + 0.95);
    if title > 0.0 {
        let mut shade = shade;
        for v in &mut shade.vertices {
            v.color = fade(v.color, title);
        }
        p.add(Shape::mesh(shade));
        let at = Pos2::new(rect.center().x + 60.0, rect.top() + 52.0 + (1.0 - title) * 14.0);
        for (off, col) in [(Vec2::new(0.0, 3.0), Color32::from_black_alpha(200)), (Vec2::ZERO, Color32::WHITE)] {
            p.text(at + off, Align2::CENTER_CENTER, "hawgtie", FontId::proportional(58.0), fade(col, title));
        }
        let sub = ramp(t, t_catch + 0.8, t_catch + 1.5);
        p.text(
            at + Vec2::new(0.0, 40.0),
            Align2::CENTER_CENTER,
            "Every runaway program, roped and tied.",
            FontId::proportional(15.5),
            fade(Color32::from_rgb(0xff, 0xe9, 0xc4), sub),
        );
    } else if t < t_morph {
        let a = ramp(t, 0.1, 0.5);
        p.text(
            Pos2::new(rect.center().x + 60.0, rect.top() + 34.0),
            Align2::CENTER_CENTER,
            "A program is running away with your PC…",
            FontId::proportional(15.5),
            fade(Color32::WHITE, a),
        );
    }

    // Fade out and in where the story starts over.
    let black = (1.0 - ramp(t, 0.0, 0.4)).max(ramp(t, STORY - 0.7, STORY));
    if black > 0.0 {
        p.rect_filled(rect, egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, fade(Color32::BLACK, black));
    }
    resp
}

/// One live figure in the About box.
fn stat_tile(ui: &mut Ui, width: f32, label: &str, value: String, level: Option<(f32, Color32)>) {
    egui::Frame::new()
        .fill(ui.visuals().widgets.inactive.bg_fill)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                ui.label(RichText::new(label.to_uppercase()).small().weak());
                ui.label(RichText::new(value).size(20.0).strong());
                let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
                if let Some((frac, color)) = level {
                    ui.painter().rect_filled(bar, 2.0, ui.visuals().widgets.inactive.bg_fill);
                    let mut on = bar;
                    on.set_width(bar.width() * frac.clamp(0.0, 1.0));
                    ui.painter().rect_filled(on, 2.0, color);
                }
            });
        });
}

/// What hawgtie does, for the About box: a colour, one word, one line.
const FEATURES: [(Color32, &str, &str); 5] = [
    (CPU_C, "See", "Every process, service and startup entry, with its owner."),
    (MEM_C, "Understand", "Live graphs, and bars that show which program uses what."),
    (RX_C, "Act", "End tasks, control services and switch startup entries."),
    (DISK_C, "Verify", "Signature and fingerprint checks that stay on this PC."),
    (GPU_C, "Automate", "A built-in MCP server, so Claude can investigate for you."),
];

/// The About box: the story of the name, live figures, what hawgtie does, and where to go next.
fn about_window(app: &mut App, ctx: &egui::Context) {
    if !app.about_open {
        app.about_t0 = -1.0;
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.about_open = false;
        return;
    }
    if !app.art_tried {
        app.art_tried = true;
        app.art = load_art(ctx);
    }
    let now = ctx.input(|i| i.time);
    if app.about_t0 < 0.0 {
        app.about_t0 = now;
    }
    let t = (now - app.about_t0) as f32;
    ctx.request_repaint();

    let version = env!("CARGO_PKG_VERSION");
    let s = &app.s;
    let os = if s.os.is_empty() { "Windows".to_string() } else { s.os.clone() };
    let details = format!(
        "hawgtie {version}\nWindows: {os}\nComputer: {}\nProcessor: {} · {} logical cores\nMemory: {}\nUp time: {}",
        s.host,
        s.cpu_brand.trim(),
        s.cores,
        fmt_bytes(s.mem_total),
        fmt_duration(s.uptime)
    );
    let mem_frac = s.mem_used as f32 / s.mem_total.max(1) as f32;
    let (mut close, mut help, mut licenses, mut copy, mut replay) = (false, false, false, false, false);
    let frame = egui::Frame::window(&ctx.global_style()).inner_margin(0.0);
    egui::Window::new("About hawgtie")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .frame(frame)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(HERO.x);
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(art) = &app.art {
                replay = hero(ui, art, t).on_hover_text("Click to play again").clicked();
            }
            egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    if let Some(img) = icon_image(app, 30.0) {
                        ui.add(img);
                    }
                    ui.label(RichText::new("hawgtie").size(22.0).strong());
                    ui.add_space(4.0);
                    chip(ui, format!("Version {version}"));
                    chip(ui, "Windows");
                    chip(ui, "Rust + egui");
                });
                ui.add_space(10.0);

                // This PC, right now.
                let tile = (ui.available_width() - 3.0 * 8.0) / 4.0 - 24.0;
                ui.horizontal(|ui| {
                    stat_tile(ui, tile, "CPU", format!("{:.0}%", s.cpu_total), Some((s.cpu_total / 100.0, CPU_C)));
                    stat_tile(
                        ui,
                        tile,
                        "Memory",
                        format!("{:.0}%", mem_frac * 100.0),
                        Some((mem_frac, MEM_C)),
                    );
                    stat_tile(ui, tile, "Processes", s.procs.len().to_string(), None);
                    stat_tile(ui, tile, "Up time", fmt_duration(s.uptime), None);
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} · {os} · {} · {} · {} logical cores",
                        s.host,
                        s.cpu_brand.trim(),
                        fmt_bytes(s.mem_total),
                        s.cores
                    ))
                    .small()
                    .weak(),
                );
                ui.add_space(12.0);

                egui::Grid::new("about_features").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                    for (color, title, text) in FEATURES {
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 4.5, color);
                            ui.label(RichText::new(title).strong());
                        });
                        ui.label(text);
                        ui.end_row();
                    }
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new(
                        "hawgtie makes no network connection of its own. A file fingerprint or a program name only leaves this PC when you click a lookup button.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    help = ui.button("Help   F1").clicked();
                    licenses = ui
                        .button("Licenses")
                        .on_hover_text("The open-source components hawgtie is built from")
                        .clicked();
                    copy = ui
                        .button("Copy details")
                        .on_hover_text("Copies the version and this PC's details, for a bug report")
                        .clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("Close   Esc").clicked();
                    });
                });
            });
        });
    if replay {
        app.about_t0 = now;
    }
    if copy {
        ctx.copy_text(details);
    }
    if help || licenses {
        app.about_open = false;
        app.help_open = true;
        app.help_focus = true;
        if licenses && let Some(i) = help::topic_for_link("licenses.md") {
            app.help_filter.clear();
            app.help_topic = i;
        }
    }
    if close {
        app.about_open = false;
    }
}

/// Gives the help pages their built-in screenshots. They are stored light; on a dark page
/// their lightness is flipped (hues kept) so they sit in the page instead of glaring out of it.
struct HelpPics<'a>(&'a mut HashMap<String, egui::TextureHandle>);

impl kit_shell::markdown::Host for HelpPics<'_> {
    fn picture(&mut self, ctx: &egui::Context, path: &std::path::Path) -> kit_shell::markdown::Picture {
        use kit_shell::markdown::Picture;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let dark = ctx.global_style().visuals.dark_mode;
        let key = format!("{name}{}", if dark { "#dark" } else { "" });
        if !self.0.contains_key(&key) {
            let Some(img) = help::picture(name).and_then(|b| image::load_from_memory(b).ok()) else {
                return Picture::Failed("Picture not found".into());
            };
            let mut img = img.to_rgba8();
            // Photographs stay as they are; only screenshots follow the theme.
            if dark && !help::is_photo(name) {
                for px in img.pixels_mut() {
                    let [r, g, b, _] = px.0;
                    let shift = 255 - r.max(g).max(b) as i32 - r.min(g).min(b) as i32;
                    // The lightest tone lands on the page colour, not on pure black.
                    let lift = |c: u8, base: i32| (base + (c as i32 + shift) * (255 - base) / 255).clamp(0, 255) as u8;
                    px.0[0] = lift(r, 0x14);
                    px.0[1] = lift(g, 0x17);
                    px.0[2] = lift(b, 0x1c);
                }
            }
            let size = [img.width() as usize, img.height() as usize];
            let img = egui::ColorImage::from_rgba_unmultiplied(size, &img);
            self.0.insert(key.clone(), ctx.load_texture(&key, img, egui::TextureOptions::LINEAR));
        }
        let tex = &self.0[&key];
        Picture::Ready(tex.id(), tex.resolution_vec2())
    }
}

/// The Help window: a searchable list of topics on the left, the chosen one on the right.
fn help_window(app: &mut App, ctx: &egui::Context) {
    if !app.help_open {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.help_open = false;
        return;
    }
    let f = app.help_filter.trim().to_lowercase();
    let shown: Vec<usize> = (0..help::TOPICS.len())
        .filter(|&i| {
            let t = &help::TOPICS[i];
            f.is_empty() || t.title.to_lowercase().contains(&f) || t.text.to_lowercase().contains(&f)
        })
        .collect();
    // Up and Down step through the listed topics, also while typing in the search box.
    let step: i32 = ctx.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            1
        } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            -1
        } else {
            0
        }
    });
    if !shown.is_empty() && (step != 0 || !shown.contains(&app.help_topic)) {
        let next = match shown.iter().position(|&i| i == app.help_topic) {
            Some(cur) => (cur as i32 + step).clamp(0, shown.len() as i32 - 1) as usize,
            None => 0,
        };
        app.help_topic = shown[next];
    }
    if app.help_shown != Some(app.help_topic) {
        app.help_view.set_markdown(help::TOPICS[app.help_topic].text);
        // A new scroll position for every visit, so a topic always opens at its top.
        app.help_visit += 1;
        app.help_view.set_id_salt(("help page", app.help_visit));
        // Any folder will do: it only lets a page's `../img/…` picture links resolve.
        app.help_view.set_base(Some("help/pages/page.md".into()));
        app.help_shown = Some(app.help_topic);
    }

    let mut open = true;
    let mut link = None;
    egui::Window::new("hawgtie Help")
        .open(&mut open)
        .collapsible(false)
        .default_size([940.0, 620.0])
        .show(ctx, |ui| {
            egui::Panel::left("help_topics")
                .resizable(true)
                .default_size(270.0)
                .show(ui, |ui| {
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut app.help_filter)
                            .hint_text("Search help")
                            .desired_width(f32::INFINITY),
                    );
                    if app.help_focus {
                        search.request_focus();
                        app.help_focus = false;
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.with_layout(
                                egui::Layout::top_down_justified(egui::Align::LEFT),
                                |ui| {
                                    let mut group = "";
                                    for &i in &shown {
                                        let t = &help::TOPICS[i];
                                        if t.group != group {
                                            group = t.group;
                                            ui.add_space(8.0);
                                            caption(ui, group);
                                        }
                                        if ui.selectable_label(app.help_topic == i, t.title).clicked() {
                                            app.help_topic = i;
                                        }
                                    }
                                    if shown.is_empty() {
                                        ui.label(RichText::new("No topic matches.").weak());
                                    }
                                },
                            );
                        });
                });
            egui::CentralPanel::default().show(ui, |ui| {
                link = app.help_view.show_with(ui, &mut HelpPics(&mut app.help_pics));
            });
        });
    if let Some(l) = link {
        if l.starts_with("http") {
            ctx.open_url(egui::OpenUrl::new_tab(l));
        } else if let Some(i) = help::topic_for_link(&l) {
            app.help_topic = i;
        }
    }
    if !open {
        app.help_open = false;
    }
}

// ------------------------------------------------------------------ Overview

/// One program on the Overview map: every process of that name, added together.
struct Orb {
    name: String,
    /// Its largest process: the one a click selects.
    pid: u32,
    mem: u64,
    cpu: f32,
    count: usize,
}

/// A program's body on the map. Samples arrive about once a second; everything drawn
/// eases towards the newest one, so nothing jumps when it lands.
struct OrbView {
    orb: Orb,
    /// Its orbit: a program keeps the one it was first given.
    slot: usize,
    /// How far it has faded in. A program that has left fades out before it is dropped.
    fade: f32,
    gone: bool,
    /// Radius, colour and CPU use as drawn now.
    r: f32,
    col: [f32; 3],
    cpu: f32,
    /// How far its electrons and sparks have run. They are advanced a little each frame,
    /// so a change of speed never moves them.
    spin: f64,
    spark: f32,
}

/// The figures on the Services and Startup cards, counted once per sampling pass.
#[derive(Default)]
struct OvCounts {
    svc_run: usize,
    svc_all: usize,
    auto_stopped: usize,
    st_on: usize,
    st_all: usize,
    st_run: usize,
    st_on_run: usize,
}

/// Everything the Overview keeps between frames.
#[derive(Default)]
pub struct OvState {
    views: Vec<OrbView>,
    /// The process list and filter `views` was built from.
    built: Option<u64>,
    needle: String,
    programs: usize,
    matching: usize,
    top_mem: f32,
    /// The sampling pass `counts` was made from.
    counted: Option<u64>,
    counts: OvCounts,
    // Values as drawn now, each easing towards the latest sample.
    cpu: f32,
    core_col: [f32; 3],
    core_spin: f64,
    beat: f32,
    mem: f32,
    cores: Vec<f32>,
    svc: [f32; 2],
    start: [f32; 2],
    net_max: f32,
    disk_max: f32,
}

impl OvState {
    /// Groups the processes into programs and matches them to the bodies already on the
    /// map: the largest thirty-six that pass the filter stay or fade in, the rest fade out.
    fn rebuild(&mut self, procs: &[ProcRow], needle: &str) {
        let mut by_name: HashMap<&str, (Orb, u64)> = HashMap::new();
        for pr in procs {
            if pr.pid == 0 {
                continue;
            }
            let e = by_name.entry(pr.name.as_str()).or_insert_with(|| {
                (Orb { name: pr.name.clone(), pid: pr.pid, mem: 0, cpu: 0.0, count: 0 }, 0)
            });
            e.0.mem += pr.mem;
            e.0.cpu += pr.cpu;
            e.0.count += 1;
            if pr.mem >= e.1 {
                e.1 = pr.mem;
                e.0.pid = pr.pid;
            }
        }
        self.programs = by_name.len();
        let mut orbs: Vec<Orb> = by_name
            .into_values()
            .map(|x| x.0)
            .filter(|o| needle.is_empty() || o.name.to_lowercase().contains(needle))
            .collect();
        self.matching = orbs.len();
        // Ordered by memory. A busy program outside the largest thirty-six takes the place of
        // the smallest.
        orbs.sort_by(|a, b| b.mem.cmp(&a.mem).then_with(|| a.name.cmp(&b.name)));
        let busy: Vec<Orb> = if orbs.len() > 36 {
            orbs.split_off(36).into_iter().filter(|o| o.cpu >= 5.0).take(4).collect()
        } else {
            Vec::new()
        };
        orbs.truncate(36 - busy.len());
        orbs.extend(busy);
        self.top_mem = orbs.iter().map(|o| o.mem).max().unwrap_or(1).max(1) as f32;

        let mut old: HashMap<String, OrbView> =
            self.views.drain(..).map(|v| (v.orb.name.clone(), v)).collect();
        let mut taken: HashSet<usize> = old.values().map(|v| v.slot).collect();
        for (index, orb) in orbs.into_iter().enumerate() {
            match old.remove(&orb.name) {
                Some(mut v) => {
                    v.orb = orb;
                    v.gone = false;
                    self.views.push(v);
                }
                None => {
                    let slot = (0..).find(|i| !taken.contains(i)).unwrap_or(index);
                    taken.insert(slot);
                    self.views.push(OrbView {
                        slot,
                        fade: 0.0,
                        gone: false,
                        r: 0.0,
                        col: rgb(heat(orb.cpu)),
                        cpu: orb.cpu,
                        spin: 0.0,
                        spark: 0.0,
                        orb,
                    });
                }
            }
        }
        // Programs that left stay, after the live ones, until they have faded out.
        let mut left: Vec<OrbView> = old.into_values().collect();
        left.sort_by_key(|v| v.slot);
        for mut v in left {
            v.gone = true;
            self.views.push(v);
        }
    }
}

/// A program's colour by how hard it is working: calm blue through violet and amber to red.
fn heat(cpu: f32) -> Color32 {
    if cpu >= 20.0 {
        HOT_C
    } else if cpu >= 5.0 {
        TX_C
    } else if cpu >= 1.0 {
        MEM_C
    } else {
        Color32::from_rgb(0x4f, 0xc8, 0xff)
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn rgb(c: Color32) -> [f32; 3] {
    [c.r() as f32, c.g() as f32, c.b() as f32]
}

fn color3(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)
}

/// Moves a colour part of the way (`g`) towards `to`.
fn ease3(cur: &mut [f32; 3], to: Color32, g: f32) {
    for (c, t) in cur.iter_mut().zip(rgb(to)) {
        *c += (t - *c) * g;
    }
}

/// A point on a tilted circular orbit: `incl` tips it out of the flat plane, `node` turns
/// it about the vertical, `a` is the place along it.
fn orbit_point(r: f32, incl: f32, node: f32, a: f32) -> [f32; 3] {
    let (x, z) = (r * a.cos(), r * a.sin());
    let (y, z) = (-z * incl.sin(), z * incl.cos());
    let (sn, cn) = node.sin_cos();
    [x * cn + z * sn, y, -x * sn + z * cn]
}

/// A ring gauge: a track and an arc for `frac` of it, starting at the top.
fn ring(p: &egui::Painter, c: Pos2, r: f32, frac: f32, color: Color32, track: Color32, width: f32) {
    p.circle_stroke(c, r, Stroke::new(width, track));
    let n = (frac.clamp(0.0, 1.0) * 64.0).ceil() as usize;
    if n > 0 {
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2
                    + (i as f32 / 64.0).min(frac.clamp(0.0, 1.0)) * std::f32::consts::TAU;
                Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(width, color)));
    }
}

/// A glass card on the Overview: title, headline, and a body drawn by `body` in the space
/// left. True when clicked.
fn ov_card(
    ui: &mut Ui,
    rect: egui::Rect,
    key: &str,
    title: &str,
    headline: &str,
    accent: Color32,
    body: impl FnOnce(&egui::Painter, egui::Rect),
) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("ov_card", key)), Sense::click());
    let v = ui.visuals();
    let p = ui.painter_at(rect);
    let fill = v.window_fill.gamma_multiply(if v.dark_mode { 0.86 } else { 0.94 });
    p.rect_filled(rect, 10.0, fill);
    let edge = if resp.hovered() { accent } else { v.widgets.noninteractive.bg_stroke.color };
    p.rect_stroke(rect, 10.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    // A short accent bar marks the card's subject.
    p.rect_filled(
        egui::Rect::from_min_size(rect.min + Vec2::new(12.0, 13.0), Vec2::new(3.0, 11.0)),
        1.5,
        accent,
    );
    p.text(
        rect.min + Vec2::new(21.0, 11.0),
        Align2::LEFT_TOP,
        title.to_uppercase(),
        FontId::proportional(11.0),
        v.weak_text_color(),
    );
    p.text(
        Pos2::new(rect.right() - 12.0, rect.top() + 9.0),
        Align2::RIGHT_TOP,
        headline,
        FontId::proportional(14.5),
        v.strong_text_color(),
    );
    let inner = egui::Rect::from_min_max(rect.min + Vec2::new(12.0, 34.0), rect.max - Vec2::new(12.0, 12.0));
    if inner.height() > 8.0 {
        body(&p, inner);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The body of the Services and Startup cards: a line of text, a beam split into the
/// given shares, and a second, quieter line.
fn ov_beam(
    p: &egui::Painter,
    r: egui::Rect,
    parts: &[(f32, Color32)],
    track: Color32,
    text: &str,
    note: &str,
    ink: Color32,
    weak: Color32,
) {
    p.text(r.left_top(), Align2::LEFT_TOP, text, FontId::proportional(12.0), ink);
    let h = (r.height() - 42.0).clamp(14.0, 26.0);
    let beam = egui::Rect::from_min_size(Pos2::new(r.left(), r.top() + 20.0), Vec2::new(r.width(), h));
    beam3d(p, beam, parts, track);
    p.text(Pos2::new(r.left(), beam.bottom() + 6.0), Align2::LEFT_TOP, note, FontId::proportional(12.0), weak);
}

/// The Overview tab: every program as a glowing body round the PC's core, sized by memory
/// and coloured by CPU, with a card for each part of the PC down both sides.
fn overview(app: &mut App, ui: &mut Ui, actions: &mut Vec<Action>) {
    let mut ov = std::mem::take(&mut app.ov);
    overview_draw(app, &mut ov, ui, actions);
    app.ov = ov;
}

fn overview_draw(app: &mut App, ov: &mut OvState, ui: &mut Ui, actions: &mut Vec<Action>) {
    let full = ui.available_rect_before_wrap();
    ui.allocate_rect(full, Sense::hover());
    let v = ui.visuals().clone();
    let dark = v.dark_mode;
    // The map moves, so it redraws about thirty times a second while it is on screen.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    let tau = std::f32::consts::TAU;
    // How far a value moves towards its target this frame: sizes glide, the rest eases a
    // little faster.
    let glide = 1.0 - (-3.0 * dt).exp();
    let ease = 1.0 - (-5.0 * dt).exp();
    // How far through the sampling interval this frame is: the history ribbons slide by it.
    let interval = INTERVALS[app.interval_idx].1 as f32 / 1000.0;
    let phase = ((app.now - app.data_at) as f32 / interval).clamp(0.0, 1.0);

    // ---- backdrop
    let p = ui.painter_at(full);
    p.rect_filled(full, 0.0, v.extreme_bg_color);
    let c = full.center();
    let glow = if dark { Color32::from_rgb(0x1b, 0x3a, 0x6b) } else { Color32::from_rgb(0xcf, 0xe3, 0xff) };
    for k in 0..7 {
        let r = full.height() * (0.62 - k as f32 * 0.075);
        p.circle_filled(c, r, glow.gamma_multiply(0.10));
    }

    let s = &app.s;

    // ---- the figures behind the cards: counted when a sampling pass lands, then eased to
    if ov.counted != Some(app.data_gen) {
        ov.counted = Some(app.data_gen);
        let starts = || app.startup_items.iter().chain(app.startup_tasks.iter());
        let running = |x: &StartupItem| pid_for_command(&s.procs, x.program()).is_some();
        ov.counts = OvCounts {
            svc_run: app.services.iter().filter(|x| x.state == "Running").count(),
            svc_all: app.services.len(),
            auto_stopped: app
                .services
                .iter()
                .filter(|x| x.state == "Stopped" && svc_text(x, 3).starts_with("Automatic"))
                .count(),
            st_on: starts().filter(|x| x.enabled).count(),
            st_all: starts().count(),
            st_run: starts().filter(|x| running(x)).count(),
            st_on_run: starts().filter(|x| x.enabled && running(x)).count(),
        };
    }
    let n = &ov.counts;
    let share = |part: usize, whole: usize| part as f32 / whole.max(1) as f32;
    let svc_to = [share(n.svc_run, n.svc_all), share(n.auto_stopped, n.svc_all)];
    let start_to = [share(n.st_on_run, n.st_all), share(n.st_on - n.st_on_run, n.st_all)];
    for k in 0..2 {
        ov.svc[k] += (svc_to[k] - ov.svc[k]) * ease;
        ov.start[k] += (start_to[k] - ov.start[k]) * ease;
    }
    ov.cpu += (s.cpu_total - ov.cpu) * ease;
    ease3(&mut ov.core_col, heat(s.cpu_total), ease);
    ov.core_spin += (dt * (2.2 + ov.cpu / 10.0)) as f64;
    ov.beat = (ov.beat + dt * (1.5 + ov.cpu / 25.0)) % tau;
    let mem_frac = s.mem_used as f32 / s.mem_total.max(1) as f32;
    ov.mem += (mem_frac - ov.mem) * ease;
    ov.cores.resize(s.cpu_cores.len(), 0.0);
    for (shown, &load) in ov.cores.iter_mut().zip(&s.cpu_cores) {
        *shown += (load - *shown) * ease;
    }
    // A graph's scale eases too, so a peak leaving the history does not snap it.
    let scale = |shown: &mut f32, to: f32| {
        *shown = if *shown <= 0.0 { to } else { *shown + (to - *shown) * ease };
        *shown
    };
    let net = s.nets.first();
    let net_hist = net.and_then(|n| app.h_net.get(&n.name));
    let net_max = scale(&mut ov.net_max, net_hist.map_or(0.0, |h| h.rx.max().max(h.tx.max())).max(1024.0));
    let disk_max = scale(&mut ov.disk_max, app.h_disk.max().max(1024.0 * 1024.0));

    // ---- cards down both sides
    let gap = 10.0;
    let cw = if full.width() < 980.0 { 208.0 } else { 252.0 };
    let ch = (full.height() - gap * 5.0) / 4.0;
    let slot = |right: bool, k: usize| {
        let x = if right { full.right() - gap - cw } else { full.left() + gap };
        egui::Rect::from_min_size(Pos2::new(x, full.top() + gap + k as f32 * (ch + gap)), Vec2::new(cw, ch))
    };
    let track = v.widgets.inactive.bg_fill;
    let ink = v.text_color();
    let weak = v.weak_text_color();
    let grid3 = v.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.7);
    let mut go: Option<(Tab, usize)> = None;
    let mut cores_view = false;

    if ov_card(ui, slot(false, 0), "cpu", "CPU", &format!("{:.0}%", s.cpu_total), CPU_C, |p, r| {
        plot3d(&p.with_clip_rect(r), r, &[(&app.h_cpu, CPU_C)], 100.0, grid3, phase)
    }) {
        go = Some((Tab::Performance, 0));
    }
    let n_cores = s.cpu_cores.len().max(1);
    if ov_card(ui, slot(false, 1), "cores", "Cores", &format!("{n_cores}"), CPU_C, |p, r| {
        cores3d(p, r, &ov.cores, track);
    }) {
        go = Some((Tab::Performance, 0));
        cores_view = true;
    }
    if ov_card(ui, slot(false, 2), "gpu", "GPU", &format!("{:.0}%", app.gpu_total.min(100.0)), GPU_C, |p, r| {
        plot3d(&p.with_clip_rect(r), r, &[(&app.h_gpu, GPU_C)], 100.0, grid3, phase)
    }) {
        go = Some((Tab::Performance, 2));
    }
    let net_head = net.map_or("no adapter".to_string(), |n| format!("▼ {}  ▲ {}", fmt_rate(n.rx), fmt_rate(n.tx)));
    if ov_card(ui, slot(false, 3), "net", "Network", &net_head, RX_C, |p, r| {
        if let Some(h) = net_hist {
            plot3d(&p.with_clip_rect(r), r, &[(&h.rx, RX_C), (&h.tx, TX_C)], net_max, grid3, phase);
        }
    }) {
        go = Some((Tab::Performance, 4));
    }

    if ov_card(ui, slot(true, 0), "mem", "Memory", &format!("{:.0}%", mem_frac * 100.0), MEM_C, |p, r| {
        let rad = (r.height() / 2.0 - 2.0).min(44.0);
        let at = Pos2::new(r.left() + rad + 6.0, r.center().y - rad * 0.10);
        donut3d(p, at, rad, ov.mem, MEM_C, track, 9.0);
        let x = at.x + rad + 16.0;
        p.text(Pos2::new(x, r.center().y - 9.0), Align2::LEFT_CENTER, fmt_bytes(s.mem_used), FontId::proportional(17.0), v.strong_text_color());
        p.text(
            Pos2::new(x, r.center().y + 11.0),
            Align2::LEFT_CENTER,
            format!("of {}", fmt_bytes(s.mem_total)),
            FontId::proportional(12.0),
            weak,
        );
    }) {
        go = Some((Tab::Performance, 1));
    }
    if ov_card(ui, slot(true, 1), "disk", "Disk", &fmt_rate(s.disk_bps), DISK_C, |p, r| {
        plot3d(&p.with_clip_rect(r), r, &[(&app.h_disk, DISK_C)], disk_max, grid3, phase)
    }) {
        go = Some((Tab::Performance, 3));
    }
    // Services: the running share, then the automatic ones that are stopped.
    if ov_card(ui, slot(true, 2), "svc", "Services", &format!("{} running", n.svc_run), DISK_C, |p, r| {
        ov_beam(
            p,
            r,
            &[(ov.svc[0], RX_C), (ov.svc[1], WARN_C)],
            track,
            &format!("{} of {} running", n.svc_run, n.svc_all),
            &format!("{} automatic but stopped", n.auto_stopped),
            ink,
            weak,
        );
    }) {
        go = Some((Tab::Services, 0));
    }
    // Startup: the enabled entries that are running now, then the enabled ones that are not.
    if ov_card(ui, slot(true, 3), "start", "Startup", &format!("{} enabled", n.st_on), RX_C, |p, r| {
        ov_beam(
            p,
            r,
            &[(ov.start[0], GPU_C), (ov.start[1], mix(track, GPU_C, 0.45))],
            track,
            &format!("{} of {} start at sign-in", n.st_on, n.st_all),
            &format!("{} running now", n.st_run),
            ink,
            weak,
        );
    }) {
        go = Some((Tab::Startup, 0));
    }

    // ---- the map
    let scene = egui::Rect::from_min_max(
        Pos2::new(full.left() + cw + gap * 2.0, full.top()),
        Pos2::new(full.right() - cw - gap * 2.0, full.bottom()),
    );
    let scene_resp = ui.interact(scene, ui.scope_id().with("ov_scene"), Sense::click_and_drag());
    let filter_id = ui.scope_id().with("ov_filter");
    let p = ui.painter_at(scene);
    let c = scene.center() + Vec2::new(0.0, 16.0);
    let unit = (scene.width().min(scene.height()) / 520.0).clamp(0.55, 1.6);

    // Programs: grouped again only when a new process list arrives or the filter changes.
    let needle = app.ov_filter.trim().to_lowercase();
    if ov.built != Some(app.proc_gen) || ov.needle != needle {
        ov.rebuild(&s.procs, &needle);
        ov.built = Some(app.proc_gen);
        ov.needle.clone_from(&needle);
    }

    // The camera: drag the map to turn it.
    if scene_resp.dragged() {
        let d = scene_resp.drag_delta();
        app.ov_yaw -= d.x * 0.008;
        app.ov_pitch = (app.ov_pitch + d.y * 0.006).clamp(0.10, 1.30);
    }
    let (sy, cy) = app.ov_yaw.sin_cos();
    let (sp, cp) = app.ov_pitch.sin_cos();
    let reach = (scene.width().min(scene.height()) / 2.0 - 44.0 * unit).max(60.0);
    // World point to screen: the place, the scale at that depth, and the depth (towards you
    // is positive).
    let project = |w: [f32; 3]| -> (Pos2, f32, f32) {
        let (x, z) = (w[0] * cy + w[2] * sy, -w[0] * sy + w[2] * cy);
        let (y, z) = (w[1] * cp - z * sp, w[1] * sp + z * cp);
        let k = 3.4 / (3.4 - z);
        (Pos2::new(c.x + x * reach * k, c.y - y * reach * k), k, z)
    };
    // The orbits stop while you point at a body, and slow while one is selected, so a
    // target holds still. Electrons keep going.
    let selected_now = app.ov_sel.is_some();
    let pace = if app.ov_hover || app.frozen || scene_resp.dragged() {
        0.0
    } else if selected_now {
        0.25
    } else {
        1.0
    };
    app.ov_speed += (pace - app.ov_speed) * (1.0 - (-6.0 * dt).exp());
    app.ov_t += dt * app.ov_speed;
    let ot = app.ov_t;
    let line = if dark { Color32::from_rgb(0x4f, 0xc8, 0xff) } else { Color32::from_rgb(0x2f, 0x6f, 0xde) };
    // The part of a tilted ring in front of the core, or the part behind it, as one stroke.
    let ring3 = |radius: f32, incl: f32, node: f32, col: Color32, front: bool, width: f32| {
        let stroke = Stroke::new(width, col.gamma_multiply(if front { 1.0 } else { 0.4 }));
        let mut run: Vec<Pos2> = Vec::new();
        let mut prev: Option<(Pos2, f32)> = None;
        for i in 0..=72 {
            let q = project(orbit_point(radius, incl, node, i as f32 / 72.0 * tau));
            if let Some((pp, pz)) = prev {
                if ((pz + q.2) / 2.0 >= 0.0) == front {
                    if run.is_empty() {
                        run.push(pp);
                    }
                    run.push(q.0);
                } else if !run.is_empty() {
                    p.add(Shape::line(std::mem::take(&mut run), stroke));
                }
            }
            prev = Some((q.0, q.2));
        }
        if run.len() > 1 {
            p.add(Shape::line(run, stroke));
        }
    };

    // Where every body is now. Each one eases towards its program's latest figures.
    struct Body {
        pos: Pos2,
        r: f32,
        z: f32,
        k: f32,
    }
    ov.views.retain(|b| !b.gone || b.fade > 0.02);
    let top_mem = ov.top_mem.max(1.0);
    let mut bodies: Vec<Body> = Vec::with_capacity(ov.views.len());
    for b in ov.views.iter_mut() {
        // A program keeps the orbit it was first given: its radius, tilt and place on it.
        let fs = b.slot as f32;
        let rr = (0.36 + 0.64 * ((fs + 0.5) / 36.5).sqrt()).min(1.04);
        let incl = ((fs * 0.618_034).fract() - 0.5) * 0.95;
        let a = fs * 1.713 + ot * 0.10 / rr.powf(1.5);
        let want = (6.0 + 17.0 * (b.orb.mem as f32 / top_mem).sqrt().min(1.0)) * unit;
        if b.r <= 0.0 {
            b.r = want * 0.4;
        }
        b.r += (want - b.r) * glide;
        b.fade += (if b.gone { 0.0 } else { 1.0 } - b.fade) * glide;
        b.cpu += (b.orb.cpu - b.cpu) * ease;
        ease3(&mut b.col, heat(b.orb.cpu), ease);
        b.spin += (dt * (1.5 + (b.cpu / 8.0).min(5.0))) as f64;
        b.spark = (b.spark + dt * (0.18 + (b.cpu / 30.0).min(1.2))).fract();
        let (pos, k, z) = project(orbit_point(rr, incl, fs * 2.399_963, a));
        let grown = if b.gone { b.fade } else { b.fade.max(0.05) };
        bodies.push(Body { pos, r: b.r * k * grown, z, k });
    }
    // Only programs still running can be pointed at, selected or named. They come first.
    let ov = &*ov;
    let views = &ov.views;
    let live = views.iter().take_while(|b| !b.gone).count();
    let is_sel = |i: usize| i < live && app.ov_sel.as_deref() == Some(views[i].orb.name.as_str());

    // The body under the pointer: the nearest one to you where they overlap.
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|q| scene.contains(*q) && !scene_resp.dragged());
    let mut hovered: Option<usize> = None;
    if let Some(q) = pointer {
        for (i, b) in bodies.iter().enumerate().take(live) {
            if q.distance(b.pos) <= b.r + 4.0 && hovered.is_none_or(|h| b.z > bodies[h].z) {
                hovered = Some(i);
            }
        }
    }
    app.ov_hover = hovered.is_some();

    // Keys: arrows move to the next body that way, Enter shows it, Esc clears.
    let cur = (0..live).find(|&i| is_sel(i));
    let keys_ok = !MODAL.load(Ordering::Relaxed) && ui.memory(|m| m.focused().is_none_or(|f| f == filter_id));
    let mut pick: Option<usize> = None;
    let (mut enter, mut escape) = (false, false);
    if keys_ok {
        let none = egui::Modifiers::NONE;
        let dir = ui.input_mut(|i| {
            let mut d = Vec2::ZERO;
            if i.consume_key(none, Key::ArrowLeft) {
                d.x -= 1.0;
            }
            if i.consume_key(none, Key::ArrowRight) {
                d.x += 1.0;
            }
            if i.consume_key(none, Key::ArrowUp) {
                d.y -= 1.0;
            }
            if i.consume_key(none, Key::ArrowDown) {
                d.y += 1.0;
            }
            enter = i.consume_key(none, Key::Enter);
            escape = i.consume_key(none, Key::Escape);
            d
        });
        if dir != Vec2::ZERO && live > 0 {
            pick = match cur {
                None => Some(0),
                Some(ci) => {
                    let from = bodies[ci].pos;
                    let mut best: Option<(usize, f32)> = None;
                    for (j, b) in bodies.iter().enumerate().take(live) {
                        let d = b.pos - from;
                        let along = d.dot(dir);
                        if j == ci || along <= 1.0 {
                            continue;
                        }
                        let score = along + 2.0 * (d - dir * along).length();
                        if best.is_none_or(|(_, sc)| score < sc) {
                            best = Some((j, score));
                        }
                    }
                    best.map(|x| x.0)
                }
            };
        }
    }
    let mut new_sel: Option<Option<String>> = None;
    if scene_resp.clicked() {
        match hovered {
            Some(k) => pick = Some(k),
            None => new_sel = Some(None),
        }
    }
    if let Some(k) = pick {
        new_sel = Some(Some(views[k].orb.name.clone()));
        actions.push(Action::Select(views[k].orb.pid));
    }
    if let Some(sel) = new_sel {
        app.ov_sel = sel;
    }
    let is_sel = |i: usize| i < live && app.ov_sel.as_deref() == Some(views[i].orb.name.as_str());

    // ---- drawing, far to near
    // The floor: three faint rings in the plane of the system.
    for f in [0.45f32, 0.72, 1.0] {
        ring3(f, 0.0, 0.0, line.gamma_multiply(0.16), false, 1.0);
        ring3(f, 0.0, 0.0, line.gamma_multiply(0.07), true, 1.0);
    }
    // Threads to the core, with a spark running in while the program works.
    let core_col = color3(ov.core_col);
    let core_r = 30.0 * unit * (1.0 + 0.05 * ov.beat.sin());
    for (o, b) in views.iter().zip(&bodies) {
        let col = color3(o.col);
        p.line_segment([c, b.pos], Stroke::new(1.0, col.gamma_multiply(0.13 * o.fade)));
        // The sparks come and go by degrees as the program starts and stops working.
        let lit = ((o.cpu - 0.1) / 0.4).clamp(0.0, 1.0) * o.fade;
        if lit > 0.0 {
            for j in 0..2 {
                let u = (o.spark + o.slot as f32 * 0.37 + j as f32 * 0.5).fract();
                let fade = (1.0 - (u - 0.5).abs() * 1.6).max(0.0);
                p.circle_filled(c + (b.pos - c) * (1.0 - u), 1.8 * unit, col.gamma_multiply(0.9 * fade * lit));
            }
        }
    }
    let white = Color32::WHITE;
    let sphere = |at: Pos2, r: f32, col: Color32, depth: f32, gloss: bool| {
        let lit = 0.55 + 0.45 * depth;
        for g in 1..4 {
            p.circle_filled(at, r * (1.0 + g as f32 * 0.28), col.gamma_multiply(0.06 * lit));
        }
        let base = mix(v.extreme_bg_color, col, 0.26 + 0.26 * depth);
        p.circle_filled(at, r, base);
        // Lit from the upper left, so it reads as a ball.
        p.circle_filled(at - Vec2::splat(r * 0.16), r * 0.74, mix(base, col, 0.38));
        if gloss {
            p.circle_filled(at - Vec2::splat(r * 0.30), r * 0.40, mix(col, white, 0.30).gamma_multiply(0.85 * lit));
            p.circle_filled(at - Vec2::splat(r * 0.40), (r * 0.13).max(1.0), white.gamma_multiply(0.85 * lit));
        }
        p.circle_stroke(at, r, Stroke::new(1.2, col.gamma_multiply(lit)));
    };
    // Electrons: one per process, up to six, each on its own tilted ring round the body.
    // They speed up as the program works.
    let tau64 = std::f64::consts::TAU;
    let draw_body = |i: usize| {
        let (o, b) = (&views[i], &bodies[i]);
        let col = color3(o.col);
        let depth = ((b.z + 1.0) / 2.0).clamp(0.0, 1.0);
        let lit = 0.55 + 0.45 * depth;
        let bright = if dark { mix(col, white, 0.5) } else { mix(col, Color32::BLACK, 0.30) };
        let electrons = |front: bool| {
            for j in 0..o.orb.count.min(6) {
                let fj = j as f32 + o.slot as f32 * 0.7;
                let turn = ((o.spin * (1.0 + j as f64 * 0.13)) % tau64) as f32 + fj * 1.9;
                for tail in (0..5).rev() {
                    let e = orbit_point(1.0, 0.5 + fj * 0.9, fj * 2.1, turn - tail as f32 * 0.13);
                    if (e[2] >= 0.0) != front {
                        continue;
                    }
                    let q = b.pos + Vec2::new(e[0], -e[1]) * (b.r + 7.0 * unit * b.k);
                    let fade = (1.0 - tail as f32 * 0.22) * o.fade;
                    p.circle_filled(q, (2.2 - tail as f32 * 0.32) * unit * b.k, bright.gamma_multiply(fade * lit));
                }
            }
        };
        electrons(false);
        sphere(b.pos, b.r, col, depth, true);
        electrons(true);
        if is_sel(i) || hovered == Some(i) {
            p.circle_stroke(b.pos, b.r + 5.0 * unit, Stroke::new(2.0, v.selection.stroke.color));
        }
    };
    let mut order: Vec<usize> = (0..bodies.len()).collect();
    order.sort_by(|a, b| bodies[*a].z.partial_cmp(&bodies[*b].z).unwrap_or(std::cmp::Ordering::Equal));
    for &i in order.iter().filter(|i| bodies[**i].z < 0.0) {
        draw_body(i);
    }
    // The core: the PC itself, an atom whose electrons speed up with the load.
    let shells = [(0.17f32, 1.15f32, 0.0f32), (0.21, 1.15, 2.09), (0.25, 1.15, 4.19)];
    let core_bright = if dark { mix(core_col, white, 0.6) } else { mix(core_col, Color32::BLACK, 0.25) };
    let core_electrons = |front: bool| {
        for (n, (radius, incl, node)) in shells.into_iter().enumerate() {
            ring3(radius, incl, node, mix(line, MEM_C, n as f32 / 2.0).gamma_multiply(0.55), front, 1.2);
            let turn = ((ov.core_spin * (1.0 + n as f64 * 0.21)) % tau64) as f32;
            for e in 0..2 {
                for tail in (0..6).rev() {
                    let a = turn + e as f32 * 3.14 - tail as f32 * 0.11;
                    let (q, k, z) = project(orbit_point(radius, incl, node, a));
                    if (z >= 0.0) == front {
                        let fade = 1.0 - tail as f32 * 0.17;
                        p.circle_filled(q, (2.6 - tail as f32 * 0.3) * unit * k, core_bright.gamma_multiply(fade));
                    }
                }
            }
        }
    };
    core_electrons(false);
    sphere(c, core_r, core_col, 0.7, false);
    ring(&p, c, core_r, ov.cpu / 100.0, core_col, core_col.gamma_multiply(0.25), 3.0);
    p.text(c - Vec2::new(0.0, 3.0), Align2::CENTER_CENTER, format!("{:.0}%", s.cpu_total), FontId::proportional(17.0 * unit), v.strong_text_color());
    p.text(c + Vec2::new(0.0, 12.0 * unit), Align2::CENTER_CENTER, "CPU", FontId::proportional(9.0 * unit), weak);
    core_electrons(true);
    for &i in order.iter().filter(|i| bodies[**i].z >= 0.0) {
        draw_body(i);
    }
    // Names last, so no body covers one.
    let name_all = !needle.is_empty() && live <= 14;
    for (i, o) in views.iter().enumerate().take(live) {
        let b = &bodies[i];
        if name_all || i < 8 || o.orb.cpu >= 5.0 || is_sel(i) || hovered == Some(i) {
            let name = o.orb.name.trim_end_matches(".exe");
            let font = FontId::proportional(11.5);
            let size = p.layout_no_wrap(name.to_string(), font.clone(), ink).size();
            let at = Pos2::new(b.pos.x, b.pos.y + b.r + 11.0 * unit + size.y / 2.0);
            let pill = egui::Rect::from_center_size(at, size + Vec2::new(12.0, 4.0));
            p.rect_filled(pill, 6.0, v.window_fill.gamma_multiply(0.82));
            p.text(at, Align2::CENTER_CENTER, name, font, ink);
        }
    }
    if live == 0 && ov.built.is_some_and(|g| g > 0) {
        p.text(
            Pos2::new(c.x, scene.bottom() - 60.0),
            Align2::CENTER_CENTER,
            "No program matches the filter",
            FontId::proportional(13.0),
            weak,
        );
    }

    // ---- heading, hover card and the selected program's actions
    p.text(
        Pos2::new(c.x, scene.top() + 12.0),
        Align2::CENTER_TOP,
        "LIVE PROCESS MAP",
        FontId::proportional(12.0),
        weak,
    );
    p.text(
        Pos2::new(c.x, scene.top() + 28.0),
        Align2::CENTER_TOP,
        if needle.is_empty() {
            format!("{} programs · {} processes · size is memory · colour is CPU", ov.programs, s.procs.len())
        } else {
            format!("{} of {} programs match", ov.matching, ov.programs)
        },
        FontId::proportional(11.0),
        weak,
    );
    let describe = |o: &Orb| {
        format!(
            "{}   ·   {}   ·   {}   ·   {:.1}% CPU",
            o.name,
            if o.count == 1 { "1 process".to_string() } else { format!("{} processes", o.count) },
            fmt_bytes(o.mem),
            o.cpu
        )
    };
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    } else if scene_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    // A card beside the pointer for the body under it.
    if let (Some(k), Some(at)) = (hovered, pointer) {
        let o = &views[k].orb;
        let col = heat(o.cpu);
        let tip = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("ov_tip")));
        let rows = [
            ("Processes", o.count.to_string()),
            ("Memory", format!("{}  ·  {:.1}% of memory in use", fmt_bytes(o.mem), o.mem as f64 / s.mem_used.max(1) as f64 * 100.0)),
            ("CPU", format!("{:.1}% of the machine", o.cpu)),
            ("Largest process", format!("PID {}", o.pid)),
        ];
        let (name_f, row_f, small_f) = (FontId::proportional(15.0), FontId::proportional(12.5), FontId::proportional(11.0));
        let hint = "Click to select  ·  Enter shows its details";
        let label_w = 104.0;
        let width = rows
            .iter()
            .map(|(_, val)| label_w + tip.layout_no_wrap(val.clone(), row_f.clone(), ink).size().x)
            .fold(tip.layout_no_wrap(o.name.clone(), name_f.clone(), ink).size().x + 22.0, f32::max)
            + 28.0;
        let size = Vec2::new(width, 34.0 + rows.len() as f32 * 19.0 + 40.0);
        // Beside the pointer, flipped to stay inside the window.
        let mut min = at + Vec2::new(18.0, 18.0);
        if min.x + size.x > full.right() {
            min.x = at.x - 18.0 - size.x;
        }
        if min.y + size.y > full.bottom() {
            min.y = at.y - 18.0 - size.y;
        }
        let card = egui::Rect::from_min_size(min, size);
        tip.rect_filled(card.translate(Vec2::new(0.0, 4.0)).expand(2.0), 12.0, Color32::from_black_alpha(if dark { 90 } else { 35 }));
        tip.rect_filled(card, 10.0, v.window_fill);
        tip.rect_stroke(card, 10.0, Stroke::new(1.0, col), egui::StrokeKind::Inside);
        tip.circle_filled(card.min + Vec2::new(20.0, 21.0), 5.0, col);
        tip.text(card.min + Vec2::new(34.0, 21.0), Align2::LEFT_CENTER, &o.name, name_f, v.strong_text_color());
        let mut y = card.top() + 44.0;
        for (label, val) in rows {
            tip.text(Pos2::new(card.left() + 14.0, y), Align2::LEFT_CENTER, label, row_f.clone(), weak);
            tip.text(Pos2::new(card.left() + 14.0 + label_w, y), Align2::LEFT_CENTER, val, row_f.clone(), ink);
            y += 19.0;
        }
        tip.line_segment(
            [Pos2::new(card.left() + 14.0, y + 2.0), Pos2::new(card.right() - 14.0, y + 2.0)],
            Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color),
        );
        tip.text(Pos2::new(card.left() + 14.0, y + 15.0), Align2::LEFT_CENTER, hint, small_f, weak);
    }
    let shown = (0..live).find(|&i| is_sel(i));
    if let Some(k) = shown {
        let o = &views[k].orb;
        let text = describe(o);
        let font = FontId::proportional(13.0);
        let size = p.layout_no_wrap(text.clone(), font.clone(), ink).size();
        let at = Pos2::new(c.x, scene.bottom() - 66.0);
        let pill = egui::Rect::from_center_size(at, size + Vec2::new(24.0, 12.0));
        p.rect_filled(pill, 8.0, v.window_fill.gamma_multiply(0.92));
        p.rect_stroke(pill, 8.0, Stroke::new(1.0, heat(o.cpu)), egui::StrokeKind::Inside);
        p.text(at, Align2::CENTER_CENTER, text, font, v.strong_text_color());
    }
    if let Some(k) = shown {
        let (pid, w, h) = (views[k].orb.pid, 150.0, 28.0);
        let y = scene.bottom() - 42.0;
        let show = egui::Rect::from_min_size(Pos2::new(c.x - w - 5.0, y), Vec2::new(w, h));
        let end = egui::Rect::from_min_size(Pos2::new(c.x + 5.0, y), Vec2::new(w, h));
        if ui.put(show, egui::Button::new("Show in Processes")).clicked() {
            app.show_process(pid);
        }
        if ui
            .put(end, egui::Button::new(RichText::new("End task").color(HOT_C)))
            .on_hover_text("Ends this program's largest process at once. Unsaved work in it is lost.")
            .clicked()
        {
            actions.push(Action::EndTask(pid, false));
            app.ov_sel = None;
        }
    }

    // The filter: ready for typing whenever you arrive here, and whenever nothing else is.
    let field = egui::Rect::from_center_size(Pos2::new(c.x, scene.top() + 62.0), Vec2::new(250.0, 26.0));
    let fr = ui.put(
        field,
        egui::TextEdit::singleline(&mut app.ov_filter).id(filter_id).hint_text("filter programs"),
    );
    let frame_nr = ui.ctx().cumulative_frame_nr();
    let arrived = frame_nr > app.ov_frame + 1;
    app.ov_frame = frame_nr;
    if !MODAL.load(Ordering::Relaxed) && (arrived || ui.memory(|m| m.focused().is_none())) {
        fr.request_focus();
    }
    if app.ov_sel.is_none() {
        ui.painter_at(scene).text(
            Pos2::new(c.x, scene.bottom() - 14.0),
            Align2::CENTER_CENTER,
            "Type to filter  ·  arrows move  ·  Enter shows details  ·  drag to turn",
            FontId::proportional(11.0),
            weak,
        );
    }
    if escape {
        if app.ov_filter.is_empty() {
            app.ov_sel = None;
        } else {
            app.ov_filter.clear();
        }
    }
    if enter
        && let Some(o) = cur.or((live > 0).then_some(0)).map(|k| &views[k].orb)
    {
        app.show_process(o.pid);
    }

    if let Some((tab, section)) = go {
        if tab == Tab::Performance {
            app.perf_sel = section;
            app.cpu_cores_view = cores_view;
        }
        app.set_tab(tab);
    }
}

/// A bar with depth lying along the card, lit from above. `parts` are lengths of it, as
/// shares of the whole and in order from the left; what they leave is bare track.
fn beam3d(p: &egui::Painter, rect: egui::Rect, parts: &[(f32, Color32)], track: Color32) {
    let depth = (rect.height() * 0.42).clamp(5.0, 11.0);
    let lean = Vec2::new(depth, -depth * 0.55);
    // The front face; the back is the same shape moved by `lean`.
    let front = egui::Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() - lean.y),
        Pos2::new(rect.right() - lean.x, rect.bottom()),
    );
    let length = |x0: f32, x1: f32, col: Color32| {
        let (a, b) = (Pos2::new(x0, front.top()), Pos2::new(x1, front.top()));
        let (d, e) = (Pos2::new(x0, front.bottom()), Pos2::new(x1, front.bottom()));
        p.add(Shape::convex_polygon(vec![a, b, b + lean, a + lean], mix(col, Color32::WHITE, 0.22), Stroke::NONE));
        // The front darkens towards the floor.
        let mut face = egui::Mesh::default();
        face.colored_vertex(a, col);
        face.colored_vertex(b, col);
        face.colored_vertex(d, mix(col, Color32::BLACK, 0.30));
        face.colored_vertex(e, mix(col, Color32::BLACK, 0.30));
        face.add_triangle(0, 1, 2);
        face.add_triangle(1, 2, 3);
        p.add(Shape::mesh(face));
        p.add(Shape::convex_polygon(vec![b, b + lean, e + lean, e], mix(col, Color32::BLACK, 0.48), Stroke::NONE));
    };
    length(front.left(), front.right(), track);
    let mut x = front.left();
    for &(share, col) in parts {
        let w = front.width() * share.clamp(0.0, 1.0);
        let to = (x + w).min(front.right());
        if to - x > 0.5 {
            length(x, to, col);
        }
        x = to;
    }
}

/// A history drawn as a ribbon with depth, standing in a box with a floor and a back wall.
/// With two series the first stands behind the second. `phase` is how far the current
/// sampling interval has run (0 to 1): the ribbon slides left by it and its newest end grows
/// towards the latest sample, so a new sample is taken in without a jump.
fn plot3d(p: &egui::Painter, rect: egui::Rect, series: &[(&History, Color32)], max: f32, grid: Color32, phase: f32) {
    let depth = (rect.height() * 0.24).clamp(8.0, 20.0);
    let lean = Vec2::new(depth, -depth * 0.55);
    // The front face of the box; the back wall is the same shape moved by `lean`.
    let front = egui::Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() - lean.y),
        Pos2::new(rect.right() - lean.x, rect.bottom()),
    );
    let line = Stroke::new(1.0, grid);
    for k in 0..=2 {
        let y = front.bottom() - front.height() * k as f32 / 2.0;
        p.line_segment([Pos2::new(front.left(), y) + lean, Pos2::new(front.right(), y) + lean], line);
    }
    for k in 0..=4 {
        let x = front.left() + front.width() * k as f32 / 4.0;
        let foot = Pos2::new(x, front.bottom());
        p.line_segment([foot, foot + lean], line);
        p.line_segment([foot + lean, Pos2::new(x, front.top()) + lean], line);
    }
    p.line_segment([front.left_bottom(), front.right_bottom()], line);

    let max = max.max(f32::EPSILON);
    let step = front.width() / (HIST as f32 - 1.0);
    let lanes = series.len().max(1) as f32;
    for (lane, (h, color)) in series.iter().enumerate() {
        let n = h.len();
        if n < 2 {
            continue;
        }
        // Each series has its own lane of the depth, the first one furthest back.
        let near = lean * ((lanes - 1.0 - lane as f32) / lanes);
        let far = lean * ((lanes - lane as f32) / lanes);
        // The newest sample starts one step beyond the right edge and slides in.
        let ahead = (1.0 - phase) * step;
        let mut pts: Vec<Pos2> = h
            .iter()
            .enumerate()
            .map(|(i, v)| {
                Pos2::new(
                    front.right() + ahead - (n - 1 - i) as f32 * step,
                    front.bottom() - (v.clamp(0.0, max) / max) * front.height(),
                )
            })
            .collect();
        // Cut the ribbon at the edge: its end is on the way from the sample before.
        pts[n - 1] = pts[n - 2] + (pts[n - 1] - pts[n - 2]) * phase;
        let mut top = egui::Mesh::default();
        let mut face = egui::Mesh::default();
        for (i, q) in pts.iter().enumerate() {
            // The top catches more light where the line climbs.
            let rise = if i > 0 { (pts[i - 1].y - q.y) / step } else { 0.0 };
            let shade = mix(*color, Color32::WHITE, (0.12 + rise * 0.25).clamp(0.0, 0.45)).gamma_multiply(0.80);
            top.colored_vertex(*q + near, shade);
            top.colored_vertex(*q + far, shade.gamma_multiply(0.75));
            face.colored_vertex(*q + near, color.gamma_multiply(0.42));
            face.colored_vertex(Pos2::new(q.x, front.bottom()) + near, color.gamma_multiply(0.06));
            if i > 0 {
                let b = i as u32 * 2;
                for m in [&mut top, &mut face] {
                    m.add_triangle(b - 2, b - 1, b);
                    m.add_triangle(b - 1, b, b + 1);
                }
            }
        }
        p.add(Shape::mesh(top));
        p.add(Shape::mesh(face));
        // The cut end at the newest moment.
        if let Some(last) = pts.last() {
            let foot = Pos2::new(last.x, front.bottom());
            p.add(Shape::convex_polygon(
                vec![*last + near, *last + far, foot + far, foot + near],
                color.gamma_multiply(0.30),
                Stroke::NONE,
            ));
        }
        p.add(Shape::line(pts.iter().map(|q| *q + far).collect(), Stroke::new(1.0, color.gamma_multiply(0.55))));
        p.add(Shape::line(pts.iter().map(|q| *q + near).collect(), Stroke::new(1.6, *color)));
    }
}

/// One tower per logical core on a tilted board: height and colour are its load.
fn cores3d(p: &egui::Painter, rect: egui::Rect, cores: &[f32], track: Color32) {
    let n = cores.len().max(1);
    let cols = ((n as f32 * 2.0).sqrt().ceil() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let span = (cols + rows) as f32;
    let tall = rect.height() * 0.30;
    let hw = (rect.width() / span).min((rect.height() - tall) / (span * 0.42));
    let hh = hw * 0.42;
    // The board's back corner, so the whole diamond is centred in the card.
    let origin = Pos2::new(
        rect.center().x + (rows as f32 - cols as f32) * hw / 2.0,
        rect.bottom() - span * hh,
    );
    let at = |i: f32, j: f32| Pos2::new(origin.x + (i - j) * hw, origin.y + (i + j) * hh);
    let mut order: Vec<usize> = (0..cores.len()).collect();
    order.sort_by_key(|k| k % cols + k / cols);
    for k in order {
        let (i, j) = ((k % cols) as f32, (k / cols) as f32);
        let load = cores[k].clamp(0.0, 100.0);
        let col = mix(track, heat(load), 0.30 + load / 100.0 * 0.70);
        let up = Vec2::new(0.0, -(3.0 + load / 100.0 * tall));
        let inset = 0.12;
        let (a, b, c, d) = (
            at(i + inset, j + inset),
            at(i + 1.0 - inset, j + inset),
            at(i + 1.0 - inset, j + 1.0 - inset),
            at(i + inset, j + 1.0 - inset),
        );
        let dark = |f: f32| mix(col, Color32::BLACK, f);
        p.add(Shape::convex_polygon(vec![d, c, c + up, d + up], dark(0.30), Stroke::NONE));
        p.add(Shape::convex_polygon(vec![b, c, c + up, b + up], dark(0.48), Stroke::NONE));
        p.add(Shape::convex_polygon(
            vec![a + up, b + up, c + up, d + up],
            mix(col, Color32::WHITE, 0.12),
            Stroke::NONE,
        ));
    }
}

/// A ring gauge lying back, with thickness: the lit arc is `frac` of the way round.
fn donut3d(p: &egui::Painter, c: Pos2, rx: f32, frac: f32, color: Color32, track: Color32, width: f32) {
    let ry = rx * 0.52;
    let thick = (rx * 0.24).round().max(3.0) as i32;
    let frac = frac.clamp(0.0, 1.0);
    let arc = |from: f32, to: f32, drop: f32| -> Vec<Pos2> {
        let n = (((to - from) * 72.0).ceil() as usize).max(1);
        (0..=n)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + (from + (to - from) * i as f32 / n as f32) * std::f32::consts::TAU;
                Pos2::new(c.x + rx * a.cos(), c.y + ry * a.sin() + drop)
            })
            .collect()
    };
    // The wall first, from the bottom up, then the lit top.
    for layer in (0..=thick).rev() {
        let side = layer > 0;
        let shade = |col: Color32| if side { mix(col, Color32::BLACK, 0.45) } else { col };
        p.add(Shape::line(arc(0.0, 1.0, layer as f32), Stroke::new(width, shade(track))));
        if frac > 0.0 {
            p.add(Shape::line(arc(0.0, frac, layer as f32), Stroke::new(width, shade(color))));
        }
    }
}

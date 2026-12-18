//! Rendering. Immediate-mode egui: cheap to redraw, and the big tables are
//! virtualised so only visible rows are laid out.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Key, Modifiers, Pos2, RichText, Sense,
    Shape, Stroke, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};

const TITLE_H: f32 = 38.0;

use crate::app::{ALL_COLS, App, Col, HIST, INTERVALS, LOCKED_COLS, Lookup, PROC_FILTERS, SVC_COLS, Tab};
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
const HOT_C: Color32 = Color32::from_rgb(0xff, 0x55, 0x55);
const GRID_C: Color32 = Color32::from_rgba_premultiplied(128, 128, 128, 30);
const ROW_H: f32 = 20.0;
/// Height of a table heading with its filter box underneath.
const HEAD_H: f32 = 46.0;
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
}

fn stroke_line(p: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
    p.line_segment([a, b], Stroke::new(1.6, color));
}

fn stroke_box(p: &egui::Painter, r: egui::Rect, color: Color32) {
    let (tl, tr, bl, br) = (r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom());
    stroke_line(p, tl, tr, color);
    stroke_line(p, tr, br, color);
    stroke_line(p, br, bl, color);
    stroke_line(p, bl, tl, color);
}

/// Hand-drawn 16px-ish glyphs, so the buttons need no icon font.
fn draw_icon(p: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    let r = 6.5;
    let at = |dx: f32, dy: f32| Pos2::new(c.x + dx, c.y + dy);
    match icon {
        Icon::Plus => {
            stroke_line(p, at(-r, 0.0), at(r, 0.0), color);
            stroke_line(p, at(0.0, -r), at(0.0, r), color);
        }
        Icon::Columns => {
            stroke_box(p, egui::Rect::from_center_size(c, Vec2::splat(2.0 * r)), color);
            stroke_line(p, at(-r / 3.0, -r), at(-r / 3.0, r), color);
            stroke_line(p, at(r / 3.0, -r), at(r / 3.0, r), color);
        }
        Icon::All => {
            for dy in [-r * 0.6, 0.0, r * 0.6] {
                stroke_line(p, at(-r, dy), at(r, dy), color);
            }
        }
        Icon::User => {
            p.circle_stroke(at(0.0, -r * 0.45), r * 0.45, Stroke::new(1.6, color));
            let pts: Vec<Pos2> = (0..=12)
                .map(|k| {
                    let a = std::f32::consts::PI + std::f32::consts::PI * k as f32 / 12.0;
                    at(r * 0.8 * a.cos(), r * 0.9 + r * 0.8 * a.sin())
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.6, color)));
        }
        Icon::Summary => {
            let pts = vec![at(-r, r * 0.3), at(-r * 0.4, -r * 0.2), at(r * 0.2, r * 0.5), at(r, -r)];
            p.add(Shape::line(pts, Stroke::new(1.6, color)));
        }
        Icon::Grid => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let centre = at(dx * r * 0.5, dy * r * 0.5);
                stroke_box(p, egui::Rect::from_center_size(centre, Vec2::splat(r * 0.9)), color);
            }
        }
        Icon::Cancel => {
            p.circle_stroke(c, r, Stroke::new(1.6, color));
            let k = r * 0.55;
            stroke_line(p, at(-k, -k), at(k, k), color);
            stroke_line(p, at(-k, k), at(k, -k), color);
        }
        Icon::Tree => {
            let s = egui::Rect::from_center_size(at(0.0, -r * 0.6), Vec2::splat(4.5));
            stroke_box(p, s, color);
            let a = egui::Rect::from_center_size(at(-r * 0.7, r * 0.7), Vec2::splat(4.5));
            let b = egui::Rect::from_center_size(at(r * 0.7, r * 0.7), Vec2::splat(4.5));
            stroke_box(p, a, color);
            stroke_box(p, b, color);
            stroke_line(p, at(0.0, -r * 0.35), at(0.0, 0.0), color);
            stroke_line(p, at(-r * 0.7, 0.0), at(r * 0.7, 0.0), color);
            stroke_line(p, at(-r * 0.7, 0.0), at(-r * 0.7, r * 0.45), color);
            stroke_line(p, at(r * 0.7, 0.0), at(r * 0.7, r * 0.45), color);
        }
        Icon::Folder => {
            let body = egui::Rect::from_min_max(at(-r, -r * 0.4), at(r, r));
            stroke_box(p, body, color);
            stroke_line(p, at(-r, -r * 0.4), at(-r * 0.3, -r * 0.4), color);
            stroke_line(p, at(-r * 0.3, -r * 0.4), at(-r * 0.1, -r * 0.8), color);
            stroke_line(p, at(-r * 0.1, -r * 0.8), at(-r, -r * 0.8), color);
        }
        Icon::Copy => {
            let a = egui::Rect::from_min_max(at(-r, -r), at(r * 0.4, r * 0.4));
            let b = egui::Rect::from_min_max(at(-r * 0.4, -r * 0.4), at(r, r));
            stroke_box(p, a, color);
            stroke_box(p, b, color);
        }
        Icon::Terminal => {
            stroke_line(p, at(-r, -r * 0.6), at(-r * 0.2, 0.0), color);
            stroke_line(p, at(-r * 0.2, 0.0), at(-r, r * 0.6), color);
            stroke_line(p, at(0.0, r * 0.7), at(r, r * 0.7), color);
        }
        Icon::Shield => {
            let pts = vec![
                at(-r * 0.8, -r),
                at(r * 0.8, -r),
                at(r * 0.8, 0.0),
                at(0.0, r),
                at(-r * 0.8, 0.0),
            ];
            p.add(Shape::closed_line(pts, Stroke::new(1.6, color)));
        }
        Icon::Hash => {
            stroke_line(p, at(-r * 0.3, -r), at(-r * 0.5, r), color);
            stroke_line(p, at(r * 0.5, -r), at(r * 0.3, r), color);
            stroke_line(p, at(-r, -r * 0.3), at(r, -r * 0.3), color);
            stroke_line(p, at(-r, r * 0.3), at(r, r * 0.3), color);
        }
        Icon::Search => {
            p.circle_stroke(at(-r * 0.25, -r * 0.25), r * 0.7, Stroke::new(1.6, color));
            stroke_line(p, at(r * 0.3, r * 0.3), at(r, r), color);
        }
        Icon::Play | Icon::Continue => {
            let pts = vec![at(-r * 0.7, -r), at(r, 0.0), at(-r * 0.7, r)];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            if matches!(icon, Icon::Continue) {
                stroke_line(p, at(r * 0.85, -r), at(r * 0.85, r), color);
            }
        }
        Icon::Stop => {
            p.rect_filled(egui::Rect::from_center_size(c, Vec2::splat(r * 1.6)), 1.0, color);
        }
        Icon::Pause => {
            p.rect_filled(
                egui::Rect::from_min_max(at(-r * 0.7, -r), at(-r * 0.2, r)),
                1.0,
                color,
            );
            p.rect_filled(
                egui::Rect::from_min_max(at(r * 0.2, -r), at(r * 0.7, r)),
                1.0,
                color,
            );
        }
        Icon::Restart => {
            let pts: Vec<Pos2> = (0..=28)
                .map(|k| {
                    let a = (k as f32 / 28.0) * std::f32::consts::TAU * 0.85 + 0.3;
                    at(r * a.cos(), r * a.sin())
                })
                .collect();
            let end = *pts.last().unwrap_or(&c);
            p.add(Shape::line(pts, Stroke::new(1.6, color)));
            stroke_line(p, end, at(end.x - c.x + 3.0, end.y - c.y - 3.0), color);
        }
        Icon::Link => {
            stroke_box(p, egui::Rect::from_min_max(at(-r, -r * 0.6), at(r * 0.4, r)), color);
            stroke_line(p, at(-r * 0.2, r * 0.2), at(r, -r), color);
            stroke_line(p, at(r * 0.2, -r), at(r, -r), color);
            stroke_line(p, at(r, -r), at(r, -r * 0.2), color);
        }
    }
}

/// A 26px button that shows whether it is on (filled background).
fn icon_toggle(ui: &mut Ui, icon: Icon, tip: &str, keys: &str, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let color = ui.style().interact(&resp).fg_stroke.color;
    if on {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    draw_icon(ui.painter(), rect.center(), icon, color);
    resp.on_hover_ui(|ui| {
        ui.strong(tip);
        ui.weak(format!("Shortcut: {keys}"));
    })
    .clicked()
}

/// A 26px icon button. The hover text says what it does and its shortcut. The hover text says what it does and its shortcut.
fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, keys: &str, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), sense);
    let color = if enabled {
        ui.style().interact(&resp).fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    if enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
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
        Tab::Processes => actions.extend(processes(app, ui)),
        Tab::Performance => performance(app, ui),
        Tab::Services => actions.extend(services_tab(app, ui)),
        Tab::Startup => startup_tab(app, ui),
    });

    about_window(app, &ctx);
    for a in actions {
        apply(app, a, &ctx);
    }
}

/// The window's title bar, from kit-shell: the name, tabs and update speed on the left, the
/// window buttons on the right, and the empty middle drags the window (double-click maximizes).
fn title_bar(app: &mut App, ui: &mut Ui) {
    let mut chrome = std::mem::take(&mut app.chrome);
    kit_shell::frame::title_bar(ui, TITLE_H, &mut chrome, |ui, _| {
        ui.strong("hogtie");
        ui.add_space(10.0);
        let mut tab = app.tab;
        for (t, label) in [
            (Tab::Processes, "Processes"),
            (Tab::Performance, "Performance"),
            (Tab::Services, "Services"),
            (Tab::Startup, "Startup"),
        ] {
            if ui
                .selectable_label(tab == t, label)
                .on_hover_text("Shortcut: F6 / Shift+F6 change tab")
                .clicked()
            {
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
        if ui.button("About").clicked() {
            app.about_open = true;
        }
    });
    app.chrome = chrome;
}

fn apply(app: &mut App, action: Action, ctx: &egui::Context) {
    match action {
        Action::Select(pid) => app.selected = Some(pid),
        Action::EndTask(pid, tree) => {
            app.msg = app.s.kill(pid, tree);
            app.view_dirty = true;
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
                    "This monitor: {:.1}% CPU · {}",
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
            let vis = app.table_vis.max(1);
            let top = app.table_top;
            let top_max = n.saturating_sub(vis);
            let slot = cur.saturating_sub(top);
            let mut new_top = new.saturating_sub(slot).min(top_max);
            if new < new_top {
                new_top = new;
            }
            if new >= new_top + vis {
                new_top = new + 1 - vis;
            }
            app.scroll_req = Some(new_top);
            break;
        }
    }
}

fn processes(app: &mut App, ui: &mut Ui) -> Vec<Action> {
    let mut actions = Vec::new();

    if !app.show_columns && app.new_proc.is_none() {
        process_keys(app, ui, &mut actions);
    }
    if app.show_columns {
        columns_popup(app, ui);
    }
    if app.new_proc.is_some() {
        new_process_dialog(app, ui);
    }
    let dialog_open = app.show_columns || app.new_proc.is_some();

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
        .filter_map(|s| pid_for_command(&app.s.procs, &s.command))
        .collect();
    let view = &app.view;
    let procs = &app.s.procs;
    let selected_pid = app.selected;
    let uptime = app.s.uptime;
    let (sort, desc) = (app.sort, app.sort_desc);
    let scroll_to = app.scroll_req.take();
    let mut first_row: Option<usize> = None;
    let mut visible_rows = 0usize;

    // Whole rows only: the body is a multiple of the row height, so no row is cut off at the
    // bottom edge of the panel.
    let body_h = ((ui.available_height() - HEAD_H) / ROW_H).floor().max(1.0) * ROW_H;
    let mut tb = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .max_scroll_height(body_h);
    if let Some(r) = scroll_to {
        tb = tb.scroll_to_row(r, Some(egui::Align::TOP));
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
            visible_rows += 1;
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
    // Rows that are fully on screen: the last one drawn may be cut off by the panel edge.
    app.table_vis = visible_rows.saturating_sub(1).max(1);

    // Keep the selection on screen. If a wheel scroll moved it out of view, it moves to the
    // nearest row still shown. Skipped on the frame a key moved it, which has its own scroll.
    if scroll_to.is_none() && !view.is_empty() {
        let top = app.table_top;
        let last = (top + app.table_vis - 1).min(view.len() - 1).max(top);
        if let Some(cur) = selected_pid.and_then(|p| view.iter().position(|&(i, _)| procs[i].pid == p)) {
            let target = cur.clamp(top, last);
            if target != cur {
                app.selected = Some(procs[view[target].0].pid);
            }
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
                    ui.label(RichText::new("startup").small().color(RX_C));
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
                        "{}/s · {} total",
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
    let mut moved: Option<usize> = None;
    for key in NAV_KEYS {
        if take(ui, NONE, key) && !rows.is_empty() {
            let cur = sel
                .as_ref()
                .and_then(|n| rows.iter().position(|s| &s.name == n))
                .unwrap_or(0);
            let new = nav_index(key, cur, rows.len());
            app.svc_sel = Some(rows[new].name.clone());
            moved = Some(new);
            break;
        }
    }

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
        .sense(Sense::click());
    if let Some(r) = moved {
        tb = tb.scroll_to_row(r, None);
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
        });
    });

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
    if !any_focus {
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
        .and_then(|s| pid_for_command(&app.s.procs, &s.command));
    let switchable = sel_item
        .as_ref()
        .is_some_and(|s| SWITCHABLE.contains(&s.source));
    let mut toggle = take(ui, CTRL_SHIFT, Key::E) && switchable;
    let mut start = take(ui, CTRL_SHIFT, Key::S) && sel_item.is_some() && running.is_none();
    let mut stop = take(ui, CTRL_SHIFT, Key::X) && running.is_some();
    ui.horizontal(|ui| {
        if icon_button(ui, Icon::Restart, "Refresh", "F5", true) {
            app.reload_startup();
        }
        ui.separator();
        let on = sel_item.as_ref().is_some_and(|s| s.enabled);
        toggle |= icon_button(
            ui,
            Icon::Shield,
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
        .map(|s| (s, running_state(&s.command, &paths)))
        .collect();
    let row_text = |s: &StartupItem, st: &str, i: usize| -> String {
        match i {
            0 => s.name.clone(),
            1 => st.to_string(),
            2 => if s.enabled { "Yes" } else { "No" }.to_string(),
            3 => s.source.to_string(),
            4 => s.scope.to_string(),
            _ => s.command.clone(),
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
    let mut cur_idx = app
        .startup_sel
        .as_ref()
        .and_then(|k| rows.iter().position(|(s, _)| &keyof(s) == k))
        .unwrap_or(0);
    for key in NAV_KEYS {
        if take(ui, NONE, key) && !rows.is_empty() {
            cur_idx = nav_index(key, cur_idx, rows.len());
            app.startup_sel = Some(keyof(rows[cur_idx].0));
            break;
        }
    }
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
        .map(|(s, _)| pid_for_command(&app.s.procs, &s.command))
        .collect();
    let mut pick: Option<String> = None;
    let mut dbl: Option<usize> = None;

    let mut new_locals = filters.clone();
    let mut any_focus = false;
    let mut tb = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click());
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
            if resp.clicked() {
                pick = Some(keyof(s));
            }
            if resp.double_clicked() {
                dbl = Some(i);
            }
        });
    });

    if let Some(k) = pick {
        app.startup_sel = Some(k);
    }
    // Open the process for a running entry; stopped entries have nothing to show.
    if let Some(i) = dbl.or(if enter { sel_idx } else { None })
        && let Some(pid) = row_pids[i]
    {
        app.selected = Some(pid);
        app.set_tab(Tab::Processes);
        app.view_dirty = true;
    }
    if !any_focus {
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
            format!("{}/s read + write", fmt_rate(s.disk_bps)),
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
            graph(ui, Vec2::new(w, h), &series, max);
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
                app.selected = Some(pid);
                app.set_tab(Tab::Processes);
                app.view_dirty = true;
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
                graph(ui, Vec2::new(w, 90.0), &[(&h.rx, RX_C), (&h.tx, TX_C)], max);
                ui.add_space(6.0);
            }
        }
    }
}

fn stat(ui: &mut Ui, label: &str, value: String) {
    ui.label(RichText::new(label).weak());
    ui.label(value);
}

/// Draws series as lines against `max`, newest sample on the right.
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
        painter.add(Shape::line(pts, Stroke::new(1.5, *color)));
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

/// The About box: the icon, the name and the version.
fn about_window(app: &mut App, ctx: &egui::Context) {
    if !app.about_open {
        return;
    }
    if app.about_icon.is_none()
        && let Some((w, h, rgba)) = crate::icon::rgba()
    {
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        app.about_icon = Some(ctx.load_texture("hogtie-icon", img, Default::default()));
    }
    let mut open = true;
    egui::Window::new("About hogtie")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(t) = &app.about_icon {
                    ui.add(egui::Image::new(egui::load::SizedTexture::new(
                        t.id(),
                        Vec2::splat(64.0),
                    )));
                }
                ui.vertical(|ui| {
                    ui.heading("hogtie");
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.label("A lightweight task manager for Windows, with a built-in MCP server.");
                });
            });
        });
    app.about_open = open;
}

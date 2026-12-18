//! Rendering. Immediate-mode egui: cheap to redraw, and the big tables are
//! virtualised so only visible rows are laid out.

use eframe::egui::{self, Color32, Pos2, RichText, Sense, Shape, Stroke, Ui, Vec2};
use egui_extras::{Column, TableBuilder, TableRow};

use crate::app::{ALL_COLS, App, Col, HIST, INTERVALS, Lookup, Tab};
use crate::history::History;
use crate::lookup;
use crate::sampler::ProcRow;
use crate::services::ServiceInfo;
use crate::startup::StartupItem;

const CPU_C: Color32 = Color32::from_rgb(0x4c, 0xa8, 0xff);
const MEM_C: Color32 = Color32::from_rgb(0xb0, 0x6c, 0xff);
const RX_C: Color32 = Color32::from_rgb(0x4c, 0xc9, 0x8f);
const TX_C: Color32 = Color32::from_rgb(0xff, 0x9f, 0x43);
const WARN_C: Color32 = Color32::from_rgb(0xff, 0xa0, 0x30);
const HOT_C: Color32 = Color32::from_rgb(0xff, 0x55, 0x55);
const GRID_C: Color32 = Color32::from_rgba_premultiplied(128, 128, 128, 30);
const ROW_H: f32 = 20.0;

/// Something the user asked for, applied after drawing.
enum Action {
    Select(u32),
    EndTask(u32, bool),
    OpenLocation(u32),
    Copy(String),
    Start(u32, Lookup, String),
    Url(String),
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let mut actions = Vec::new();

    egui::Panel::top("tabs").show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut tab = app.tab;
            for (t, label) in [
                (Tab::Processes, "  Processes  "),
                (Tab::Performance, "  Performance  "),
                (Tab::Services, "  Services  "),
                (Tab::Startup, "  Startup  "),
            ] {
                if ui.selectable_label(tab == t, label).clicked() {
                    tab = t;
                }
            }
            app.set_tab(tab);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("interval")
                    .selected_text(INTERVALS[app.interval_idx].0)
                    .show_ui(ui, |ui| {
                        for (i, (label, _)) in INTERVALS.iter().enumerate() {
                            ui.selectable_value(&mut app.interval_idx, i, *label);
                        }
                    });
                ui.label("Update speed");
            });
        });
        ui.add_space(4.0);
    });

    egui::Panel::bottom("status").show(ui, |ui| footer(app, ui));

    if app.tab == Tab::Processes && app.selected.is_some() {
        egui::Panel::bottom("details")
            .resizable(true)
            .default_size(270.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| details(&*app, ui, &mut actions));
            });
    }

    egui::CentralPanel::default().show(ui, |ui| match app.tab {
        Tab::Processes => actions.extend(processes(app, ui)),
        Tab::Performance => performance(app, ui),
        Tab::Services => services_tab(app, ui),
        Tab::Startup => startup_tab(app, ui),
    });

    for a in actions {
        apply(app, a, &ctx);
    }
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
        Col::DiskRead => ("Disk read/s", 95.0),
        Col::DiskWrite => ("Disk write/s", 95.0),
        Col::Runtime => ("Runtime", 90.0),
        Col::User => ("User", 130.0),
        Col::Path => ("Path", 300.0),
    }
}

fn processes(app: &mut App, ui: &mut Ui) -> Vec<Action> {
    let mut actions = Vec::new();
    let mut filter_changed = false;

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Search");
        if ui
            .add(
                egui::TextEdit::singleline(&mut app.filter)
                    .hint_text("name, path, command line or PID")
                    .desired_width(240.0),
            )
            .changed()
        {
            filter_changed = true;
        }
        if ui.checkbox(&mut app.tree, "Tree view").changed() {
            filter_changed = true;
        }
        ui.menu_button("Columns", |ui| {
            for c in ALL_COLS {
                let mut on = app.visible.contains(&c);
                if ui.checkbox(&mut on, col_spec(c).0).changed() {
                    if on {
                        app.visible.insert(c);
                    } else {
                        app.visible.remove(&c);
                    }
                }
            }
        });
        ui.separator();

        let sel = app.selected;
        if ui
            .add_enabled(sel.is_some(), egui::Button::new("End task"))
            .clicked()
            && let Some(p) = sel
        {
            actions.push(Action::EndTask(p, false));
        }
        if ui
            .add_enabled(sel.is_some(), egui::Button::new("End process tree"))
            .clicked()
            && let Some(p) = sel
        {
            actions.push(Action::EndTask(p, true));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{} shown", app.view.len())).weak());
        });
    });

    // Delete ends the selected task, unless the user is typing in the search box.
    if !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.key_pressed(egui::Key::Delete))
        && let Some(p) = app.selected
    {
        actions.push(Action::EndTask(p, false));
    }
    if !app.msg.is_empty() {
        ui.label(RichText::new(&app.msg).color(WARN_C));
    }
    ui.add_space(2.0);

    if filter_changed {
        app.rebuild_view();
    }

    let shown: Vec<Col> = ALL_COLS
        .iter()
        .copied()
        .filter(|c| app.visible.contains(c))
        .collect();
    let view = &app.view;
    let procs = &app.s.procs;
    let selected = app.selected;
    let uptime = app.s.uptime;
    let (sort, desc) = (app.sort, app.sort_desc);
    let mut new_sort: Option<Col> = None;

    let mut tb = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click());
    for (i, c) in shown.iter().enumerate() {
        let w = col_spec(*c).1;
        tb = tb.column(if i + 1 == shown.len() {
            Column::remainder().at_least(w).clip(true)
        } else {
            Column::initial(w).at_least(40.0).clip(true)
        });
    }
    tb.header(22.0, |mut header| {
        for c in &shown {
            let (label, _) = col_spec(*c);
            header.col(|ui| {
                let arrow = match (sort == *c, desc) {
                    (true, true) => " ▼",
                    (true, false) => " ▲",
                    _ => "",
                };
                if ui
                    .selectable_label(sort == *c, format!("{label}{arrow}"))
                    .clicked()
                {
                    new_sort = Some(*c);
                }
            });
        }
    })
    .body(|body| {
        body.rows(ROW_H, view.len(), |mut row| {
            let (pi, depth) = view[row.index()];
            let p: &ProcRow = &procs[pi];
            row.set_selected(selected == Some(p.pid));
            for c in &shown {
                row.col(|ui| proc_cell(ui, *c, p, depth, uptime));
            }
            let resp = row.response();
            if resp.clicked() {
                actions.push(Action::Select(p.pid));
            }
            resp.context_menu(|ui| {
                actions.push(Action::Select(p.pid));
                if ui.button("End task").clicked() {
                    actions.push(Action::EndTask(p.pid, false));
                    ui.close();
                }
                if ui.button("End process tree").clicked() {
                    actions.push(Action::EndTask(p.pid, true));
                    ui.close();
                }
                ui.separator();
                if ui.button("Open file location").clicked() {
                    actions.push(Action::OpenLocation(p.pid));
                    ui.close();
                }
                if ui.button("Copy path").clicked() {
                    actions.push(Action::Copy(p.path.clone()));
                    ui.close();
                }
                if ui.button("Copy command line").clicked() {
                    actions.push(Action::Copy(p.cmd.clone()));
                    ui.close();
                }
            });
        });
    });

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

fn proc_cell(ui: &mut Ui, c: Col, p: &ProcRow, depth: u16, uptime: u64) {
    match c {
        Col::Name => {
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 12.0);
                let tip = if p.cmd.is_empty() {
                    p.name.as_str()
                } else {
                    p.cmd.as_str()
                };
                ui.add(egui::Label::new(&p.name).truncate())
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
        Col::DiskRead => cell(ui, fmt_rate(p.disk_read)),
        Col::DiskWrite => cell(ui, fmt_rate(p.disk_write)),
        // Some protected processes report nonsense run times; past boot time is unknown.
        Col::Runtime => cell(ui, runtime_text(p.run_time, uptime)),
        Col::User => cell(ui, p.user.as_str()),
        Col::Path => cell(ui, p.path.as_str()),
    }
}

fn runtime_text(run_time: u64, uptime: u64) -> String {
    if run_time > uptime + 5 {
        "-".to_string()
    } else {
        fmt_duration(run_time)
    }
}

/// Details for the selected process: everything we know, plus local and lookup actions.
fn details(app: &App, ui: &mut Ui, actions: &mut Vec<Action>) {
    let Some(pid) = app.selected else { return };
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

    ui.horizontal(|ui| {
        ui.label(RichText::new(&p.name).strong().size(16.0));
        let user = if p.user.is_empty() {
            "-"
        } else {
            p.user.as_str()
        };
        ui.label(RichText::new(format!("PID {}  ·  {}", p.pid, user)).weak());
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button("Open file location").clicked() {
            actions.push(Action::OpenLocation(pid));
        }
        if ui.button("Copy command line").clicked() {
            actions.push(Action::Copy(p.cmd.clone()));
        }
        if ui.button("Copy path").clicked() {
            actions.push(Action::Copy(p.path.clone()));
        }
        if ui.button("Check signature").clicked() {
            actions.push(Action::Start(pid, Lookup::Signature, p.path.clone()));
        }
        if ui.button("Compute SHA-256").clicked() {
            actions.push(Action::Start(pid, Lookup::Hash, p.path.clone()));
        }
        if let Some(h) = app.results.get(&(pid, Lookup::Hash))
            && h.len() == 64
            && ui.button("Look up hash on VirusTotal").clicked()
        {
            actions.push(Action::Url(lookup::virustotal_url(h)));
        }
        if ui.button("Search what it is online").clicked() {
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
                    "Disk read",
                    format!(
                        "{}/s · {} total",
                        fmt_rate(p.disk_read),
                        fmt_bytes(p.total_read)
                    ),
                ),
                (
                    "Disk write",
                    format!(
                        "{}/s · {} total",
                        fmt_rate(p.disk_write),
                        fmt_bytes(p.total_written)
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

// ---------------------------------------------------------- Services/Startup

/// A simple virtualised table with fixed headers. The last column takes the remaining width.
fn plain_table(
    ui: &mut Ui,
    widths: &[(&str, f32)],
    n: usize,
    cell: impl Fn(&mut TableRow<'_, '_>, usize),
) {
    let mut tb = TableBuilder::new(ui).striped(true).resizable(true);
    for (i, (_, w)) in widths.iter().enumerate() {
        tb = tb.column(if i + 1 == widths.len() {
            Column::remainder().at_least(*w).clip(true)
        } else {
            Column::initial(*w).at_least(40.0).clip(true)
        });
    }
    tb.header(22.0, |mut h| {
        for (label, _) in widths {
            h.col(|ui| {
                ui.strong(*label);
            });
        }
    })
    .body(|body| {
        body.rows(ROW_H, n, |mut row| {
            let i = row.index();
            cell(&mut row, i);
        });
    });
}

fn services_tab(app: &mut App, ui: &mut Ui) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Search");
        ui.add(
            egui::TextEdit::singleline(&mut app.list_filter)
                .hint_text("service name, display name or binary")
                .desired_width(300.0),
        );
        let running = app.services.iter().filter(|s| s.state == "Running").count();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{} services · {running} running · read-only",
                    app.services.len()
                ))
                .weak(),
            );
        });
    });
    ui.add_space(4.0);

    let f = app.list_filter.trim().to_lowercase();
    let rows: Vec<&ServiceInfo> = app
        .services
        .iter()
        .filter(|s| {
            f.is_empty()
                || s.name.to_lowercase().contains(&f)
                || s.display.to_lowercase().contains(&f)
                || s.binary.to_lowercase().contains(&f)
        })
        .collect();
    plain_table(
        ui,
        &[
            ("Display name", 250.0),
            ("Service", 150.0),
            ("State", 100.0),
            ("Start type", 90.0),
            ("PID", 60.0),
            ("Account", 170.0),
            ("Binary path", 400.0),
        ],
        rows.len(),
        |row, i| {
            let s = rows[i];
            let pid = if s.pid == 0 {
                "-".to_string()
            } else {
                s.pid.to_string()
            };
            cell_row(row, s.display.as_str());
            cell_row(row, s.name.as_str());
            cell_row(row, colored_state(s.state));
            cell_row(row, s.start_type);
            cell_row(row, pid);
            cell_row(row, s.account.as_str());
            cell_row(row, s.binary.as_str());
        },
    );
}

fn startup_tab(app: &mut App, ui: &mut Ui) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Search");
        ui.add(
            egui::TextEdit::singleline(&mut app.list_filter)
                .hint_text("name or command")
                .desired_width(300.0),
        );
        if ui.button("Refresh").clicked() {
            app.reload_startup();
        }
        if app.tasks_loading() {
            ui.label(RichText::new("Loading scheduled tasks…").weak());
        }
    });
    ui.add_space(4.0);

    let f = app.list_filter.trim().to_lowercase();
    let rows: Vec<&StartupItem> = app
        .startup_items
        .iter()
        .chain(app.startup_tasks.iter())
        .filter(|s| {
            f.is_empty()
                || s.name.to_lowercase().contains(&f)
                || s.command.to_lowercase().contains(&f)
        })
        .collect();
    ui.label(RichText::new(format!("{} startup entries", rows.len())).weak());
    plain_table(
        ui,
        &[
            ("Name", 230.0),
            ("Enabled", 70.0),
            ("Started by", 150.0),
            ("Scope", 90.0),
            ("Command", 500.0),
        ],
        rows.len(),
        |row, i| {
            let s = rows[i];
            cell_row(row, s.name.as_str());
            cell_row(row, if s.enabled { "Yes" } else { "No" });
            cell_row(row, s.source);
            cell_row(row, s.scope);
            cell_row(row, s.command.as_str());
        },
    );
}

// ----------------------------------------------------------------- Performance

fn performance(app: &App, ui: &mut Ui) {
    let s = &app.s;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{} · {} · uptime {} · {} processes · {} threads · {} handles",
                    if s.os.is_empty() {
                        "Windows"
                    } else {
                        s.os.as_str()
                    },
                    if s.host.is_empty() {
                        "this PC"
                    } else {
                        s.host.as_str()
                    },
                    fmt_duration(s.uptime),
                    s.perf.processes,
                    s.perf.threads,
                    s.perf.handles,
                ))
                .weak(),
            );

            section(ui, "CPU");
            ui.label(format!(
                "{:.1}%   {}   ·   {} logical cores   ·   {:.2} GHz",
                s.cpu_total,
                s.cpu_brand,
                s.cores,
                s.cpu_mhz as f64 / 1000.0
            ));
            let w = ui.available_width();
            graph(ui, Vec2::new(w, 150.0), &[(&app.h_cpu, CPU_C)], 100.0);
            ui.add_space(4.0);
            let cols = ((w / 180.0).floor() as usize).max(1);
            let cw = (w - (cols as f32 - 1.0) * 8.0) / cols as f32;
            egui::Grid::new("core_grid")
                .num_columns(cols)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    for (i, h) in app.h_cores.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("Core {i}  {:.0}%", h.latest())).small(),
                            );
                            graph(ui, Vec2::new(cw, 50.0), &[(h, CPU_C)], 100.0);
                        });
                        if (i + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });

            section(ui, "Memory");
            ui.label(format!(
                "{:.0}%   {} in use of {}",
                pct(s.mem_used as f64, s.mem_total as f64),
                fmt_bytes(s.mem_used),
                fmt_bytes(s.mem_total)
            ));
            graph(ui, Vec2::new(w, 120.0), &[(&app.h_mem, MEM_C)], 100.0);
            ui.add_space(4.0);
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

            section(ui, "Network");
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
                graph(ui, Vec2::new(w, 70.0), &[(&h.rx, RX_C), (&h.tx, TX_C)], max);
                ui.add_space(6.0);
            }

            section(ui, "Disks");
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
            ui.add_space(12.0);
        });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).strong().size(17.0));
    ui.separator();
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
    ui.add(egui::Label::new(text).truncate());
}

fn cell_row(row: &mut TableRow<'_, '_>, text: impl Into<egui::WidgetText>) {
    let text = text.into();
    row.col(|ui| cell(ui, text));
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

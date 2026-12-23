//! hawgtie: a lightweight, information-dense replacement for Windows Task Manager.
//!
//! Modes:
//!   hawgtie.exe            open the window
//!   hawgtie.exe --mcp      run as a headless MCP server on stdin/stdout (no window)
//!   hawgtie.exe --mcp --show   MCP server, and also open the window

// Release builds use the GUI subsystem, so launching the app never opens a console window.
// MCP mode still works: stdin/stdout are the pipes the client gives the process.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod hardware;
mod help;
mod icon;
mod history;
mod lookup;
mod mcp;
mod sampler;
mod services;
mod single;
mod startup;
mod theme;
mod ui;
mod winsys;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let mcp = args.iter().any(|a| a == "--mcp");
    let show = args.iter().any(|a| a == "--show");

    if mcp {
        if !show {
            mcp::run();
            return Ok(());
        }
        std::thread::spawn(mcp::run);
    }

    // Start-up options: --theme light|dark, --tab processes|performance|services|startup
    // (performance takes a section, as in performance:memory), and --background to open
    // without taking the keyboard.
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(|v| v.to_lowercase())
    };
    let theme_arg = value("--theme");
    let tab_arg = value("--tab");
    let background = args.iter().any(|a| a == "--background");

    // One window at a time: a second launch brings the first forward and exits. An MCP
    // server's window and a --background window are extra on purpose, so they are exempt.
    if !mcp && !background && !single::claim() {
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("hawgtie")
            .with_icon(std::sync::Arc::new(icon::window_icon()))
            .with_decorations(false)
            .with_active(!background)
            .with_inner_size([1150.0, 720.0])
            .with_min_inner_size([760.0, 420.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "hawgtie",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            match theme_arg.as_deref() {
                Some("light") => cc.egui_ctx.set_theme(egui::Theme::Light),
                Some("dark") => cc.egui_ctx.set_theme(egui::Theme::Dark),
                _ => {}
            }
            let mut app = app::App::new(&cc.egui_ctx);
            if let Some(tab) = &tab_arg {
                app.open_at(tab);
            }
            Ok(Box::new(app))
        }),
    )
}

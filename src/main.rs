//! Task Monitor: a lightweight, information-dense replacement for Windows Task Manager.
//!
//! Modes:
//!   taskmonitor.exe            open the window
//!   taskmonitor.exe --mcp      run as a headless MCP server on stdin/stdout (no window)
//!   taskmonitor.exe --mcp --show   MCP server, and also open the window

mod app;
mod history;
mod lookup;
mod mcp;
mod sampler;
mod services;
mod startup;
mod ui;
mod winsys;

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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Task Monitor")
            .with_inner_size([1150.0, 720.0])
            .with_min_inner_size([760.0, 420.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "taskmonitor",
        options,
        Box::new(|_cc| Ok(Box::new(app::App::new()))),
    )
}

//! The hawgtie icon, from hawgtie.ico (embedded in the program), for the window and the About box.

use eframe::egui::IconData;

const ICO: &[u8] = include_bytes!("../hawgtie.ico");

/// The icon's pixels as RGBA, or None if the file cannot be decoded.
pub fn rgba() -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory_with_format(ICO, image::ImageFormat::Ico)
        .ok()?
        .into_rgba8();
    let (w, h) = img.dimensions();
    Some((w, h, img.into_raw()))
}

/// The window's icon, for the title bar and taskbar.
pub fn window_icon() -> IconData {
    match rgba() {
        Some((width, height, rgba)) => IconData {
            rgba,
            width,
            height,
        },
        None => IconData::default(),
    }
}

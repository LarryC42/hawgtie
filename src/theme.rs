//! hawgtie's look: a slate dark theme and a matching light theme, applied once at start-up.
//! egui picks between them from the Windows app mode.

use eframe::egui::{self, Color32, CornerRadius, Stroke, TextStyle, Theme, Visuals};

/// The colours one theme is built from.
struct Pal {
    panel: Color32,
    window: Color32,
    /// Text boxes and graph backgrounds.
    extreme: Color32,
    /// Alternate table rows and cards.
    faint: Color32,
    text: Color32,
    strong: Color32,
    border: Color32,
    button: Color32,
    button_hover: Color32,
    button_active: Color32,
    selection: Color32,
    /// The focus ring, and the text of a selected tab.
    focus: Color32,
    link: Color32,
    accent: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const DARK: Pal = Pal {
    panel: rgb(0x14, 0x17, 0x1c),
    window: rgb(0x1a, 0x1e, 0x25),
    extreme: rgb(0x0c, 0x0f, 0x13),
    faint: rgb(0x1a, 0x1e, 0x25),
    text: rgb(0xc8, 0xcf, 0xd9),
    strong: rgb(0xf2, 0xf5, 0xf9),
    border: rgb(0x2a, 0x31, 0x3b),
    button: rgb(0x23, 0x2a, 0x34),
    button_hover: rgb(0x2d, 0x36, 0x44),
    button_active: rgb(0x38, 0x43, 0x56),
    selection: rgb(0x1c, 0x4a, 0x86),
    focus: rgb(0x9c, 0xc8, 0xff),
    link: rgb(0x6c, 0xb6, 0xff),
    accent: rgb(0x4c, 0x8d, 0xff),
};

const LIGHT: Pal = Pal {
    panel: rgb(0xf4, 0xf5, 0xf7),
    window: rgb(0xff, 0xff, 0xff),
    extreme: rgb(0xff, 0xff, 0xff),
    faint: rgb(0xea, 0xec, 0xf0),
    text: rgb(0x2a, 0x2f, 0x38),
    strong: rgb(0x0d, 0x11, 0x17),
    border: rgb(0xd3, 0xd8, 0xdf),
    button: rgb(0xe4, 0xe8, 0xee),
    button_hover: rgb(0xd6, 0xdc, 0xe5),
    button_active: rgb(0xc5, 0xcd, 0xd9),
    selection: rgb(0xcf, 0xe3, 0xff),
    focus: rgb(0x0b, 0x4f, 0xae),
    link: rgb(0x0b, 0x4f, 0xae),
    accent: rgb(0x2f, 0x6f, 0xde),
};

/// Installs both themes and the shared spacing and text sizes.
pub fn apply(ctx: &egui::Context) {
    // The icon font, as an outline and a filled cut, drawn one over the other.
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_font_bytes_as_family(&mut fonts, "ph", egui_phosphor::bytes::regular::FONT);
    egui_phosphor::add_font_bytes_as_family(&mut fonts, "ph-fill", egui_phosphor::bytes::fill::FONT);
    ctx.set_fonts(fonts);
    ctx.set_visuals_of(Theme::Dark, build(Visuals::dark(), &DARK));
    ctx.set_visuals_of(Theme::Light, build(Visuals::light(), &LIGHT));
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 4.0);
        // Lists jump straight to their place: an animated scroll makes the selection wander.
        s.scroll_animation = egui::style::ScrollAnimation::none();
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        for (style, size) in [
            (TextStyle::Body, 13.5),
            (TextStyle::Button, 13.5),
            (TextStyle::Small, 11.0),
            (TextStyle::Heading, 20.0),
            (TextStyle::Monospace, 13.0),
        ] {
            if let Some(font) = s.text_styles.get_mut(&style) {
                font.size = size;
            }
        }
    });
}

fn build(mut v: Visuals, p: &Pal) -> Visuals {
    let radius = CornerRadius::same(6);
    v.panel_fill = p.panel;
    v.window_fill = p.window;
    v.extreme_bg_color = p.extreme;
    v.faint_bg_color = p.faint;
    v.hyperlink_color = p.link;
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(2.0, p.focus);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);

    w.inactive.bg_fill = p.button;
    w.inactive.weak_bg_fill = p.button;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);

    w.hovered.bg_fill = p.button_hover;
    w.hovered.weak_bg_fill = p.button_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    w.hovered.fg_stroke = Stroke::new(1.5, p.strong);

    w.active.bg_fill = p.button_active;
    w.active.weak_bg_fill = p.button_active;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(2.0, p.strong);

    w.open.bg_fill = p.button;
    w.open.weak_bg_fill = p.button_hover;
    w.open.bg_stroke = Stroke::new(1.0, p.border);
    w.open.fg_stroke = Stroke::new(1.0, p.text);

    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = radius;
    }
    v
}

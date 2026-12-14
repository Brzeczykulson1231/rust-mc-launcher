//! Wygląd: kolory w klimacie Minecrafta.

use eframe::egui::{self, Color32, CornerRadius, Stroke};
use mc_launcher::settings::Settings;

pub const GREEN: Color32 = Color32::from_rgb(92, 184, 92);
pub const GREEN_DARK: Color32 = Color32::from_rgb(60, 133, 60);
pub const RED: Color32 = Color32::from_rgb(232, 96, 96);
pub const YELLOW: Color32 = Color32::from_rgb(230, 190, 80);
pub const BLUE: Color32 = Color32::from_rgb(110, 160, 235);

pub fn apply(ctx: &egui::Context, s: &Settings) {
    let mut v = if s.dark_theme { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = if s.dark_theme { GREEN_DARK } else { Color32::from_rgb(170, 220, 170) };
    v.selection.stroke = Stroke::new(1.0_f32, if s.dark_theme { Color32::WHITE } else { Color32::BLACK });
    v.hyperlink_color = if s.dark_theme { Color32::from_rgb(130, 200, 130) } else { GREEN_DARK };
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
        &mut v.widgets.noninteractive,
    ] {
        w.corner_radius = CornerRadius::same(6);
    }
    if s.dark_theme {
        v.panel_fill = Color32::from_rgb(30, 31, 34);
        v.window_fill = Color32::from_rgb(36, 37, 41);
        v.extreme_bg_color = Color32::from_rgb(22, 23, 25);
        v.faint_bg_color = Color32::from_rgb(40, 42, 46);
    }
    ctx.set_visuals(v);
    ctx.set_zoom_factor(s.ui_scale.clamp(0.75, 2.0));
    ctx.style_mut(|st| {
        st.spacing.item_spacing = egui::vec2(8.0, 6.0);
        st.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
}

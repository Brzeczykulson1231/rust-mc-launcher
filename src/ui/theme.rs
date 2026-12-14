//! Wygląd: czcionki, paleta i styl kontrolek.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle,
};
use mc_launcher::settings::Settings;

// Kolory w stylu burgera
/// Sałata – sukces / „gotowe”.
pub const GREEN: Color32 = Color32::from_rgb(124, 194, 66);
pub const GREEN_DARK: Color32 = Color32::from_rgb(92, 160, 46);
/// Ser – główny akcent (przyciski, zaznaczenia).
pub const ACCENT: Color32 = Color32::from_rgb(245, 184, 46);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(214, 148, 24);
/// Tekst na serowych przyciskach.
pub const ON_ACCENT: Color32 = Color32::from_rgb(58, 34, 16);
/// Bułka.
pub const BUN: Color32 = Color32::from_rgb(224, 160, 74);
pub const BUN_LIGHT: Color32 = Color32::from_rgb(244, 196, 122);
pub const BUN_DARK: Color32 = Color32::from_rgb(170, 108, 40);
pub const SESAME: Color32 = Color32::from_rgb(252, 240, 206);
/// Kotlet.
pub const PATTY: Color32 = Color32::from_rgb(92, 56, 32);
/// Ketchup / pomidor – błędy i „zatrzymaj”.
pub const RED: Color32 = Color32::from_rgb(229, 67, 47);
pub const YELLOW: Color32 = Color32::from_rgb(246, 196, 49);
pub const BLUE: Color32 = Color32::from_rgb(120, 180, 240);

/// Kolory powierzchni zależne od motywu.
#[derive(Clone, Copy)]
pub struct Palette {
    pub app: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub input: Color32,
}

/// Ciemny: palone drewno i kawa.
pub const DARK: Palette = Palette {
    app: Color32::from_rgb(26, 19, 16),
    sidebar: Color32::from_rgb(33, 24, 20),
    card: Color32::from_rgb(42, 31, 25),
    card_hover: Color32::from_rgb(53, 39, 31),
    border: Color32::from_rgb(69, 52, 42),
    text: Color32::from_rgb(247, 237, 226),
    dim: Color32::from_rgb(191, 165, 142),
    input: Color32::from_rgb(20, 14, 11),
};

/// Jasny: kremowy papier z baru.
pub const LIGHT: Palette = Palette {
    app: Color32::from_rgb(255, 246, 234),
    sidebar: Color32::from_rgb(248, 234, 214),
    card: Color32::from_rgb(255, 253, 249),
    card_hover: Color32::from_rgb(255, 245, 230),
    border: Color32::from_rgb(234, 215, 190),
    text: Color32::from_rgb(58, 36, 20),
    dim: Color32::from_rgb(138, 106, 80),
    input: Color32::from_rgb(255, 250, 242),
};

pub fn palette(ctx: &egui::Context) -> Palette {
    if ctx.style().visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

pub fn pal(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode {
        DARK
    } else {
        LIGHT
    }
}

/// Żółty czytelny w obu motywach.
pub fn warn(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        YELLOW
    } else {
        Color32::from_rgb(170, 110, 10)
    }
}

pub const SEMIBOLD: &str = "semibold";
pub const DISPLAY: &str = "display";
pub const PIXEL: &str = "pixel";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}
pub fn pixel(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(PIXEL.into()))
}

/// Czcionki: Inter (tekst), Inter Display (nagłówki), Press Start 2P (logo, GRAJ).
/// Ikony i emoji z wbudowanych czcionek egui jako zapas.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../../assets/fonts/Inter-Regular.otf"));
    add(&mut fonts, "inter-semibold", include_bytes!("../../assets/fonts/Inter-SemiBold.otf"));
    add(&mut fonts, "inter-display", include_bytes!("../../assets/fonts/InterDisplay-Bold.otf"));
    add(&mut fonts, "pixel", include_bytes!("../../assets/fonts/PressStart2P.ttf"));

    // Zapasowe czcionki egui (ikony, emoji) – wszystko poza Ubuntu-Light.
    let fallbacks: Vec<String> =
        fonts.families[&FontFamily::Proportional].iter().filter(|n| n.as_str() != "Ubuntu-Light").cloned().collect();
    let family = |first: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = first.iter().map(|s| s.to_string()).collect();
        v.extend(fallbacks.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, family(&["inter"]));
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), family(&["inter-semibold"]));
    fonts.families.insert(FontFamily::Name(DISPLAY.into()), family(&["inter-display"]));
    fonts.families.insert(FontFamily::Name(PIXEL.into()), family(&["pixel", "inter-semibold"]));
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, s: &Settings) {
    let p = if s.dark_theme { DARK } else { LIGHT };
    let mut v = if s.dark_theme { egui::Visuals::dark() } else { egui::Visuals::light() };

    v.panel_fill = p.app;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(14);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if s.dark_theme { 120 } else { 40 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if s.dark_theme { 110 } else { 35 }),
    };
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = p.input;
    v.faint_bg_color = p.card_hover;
    v.code_bg_color = p.input;
    v.hyperlink_color = if s.dark_theme { ACCENT } else { ACCENT_DARK };
    v.selection.bg_fill = if s.dark_theme { Color32::from_rgb(120, 82, 20) } else { Color32::from_rgb(252, 222, 150) };
    v.selection.stroke = Stroke::new(1.0_f32, if s.dark_theme { ACCENT } else { ACCENT_DARK });

    let (inactive, hovered, active) = if s.dark_theme {
        (Color32::from_rgb(58, 43, 34), Color32::from_rgb(72, 54, 42), Color32::from_rgb(86, 64, 49))
    } else {
        (Color32::from_rgb(246, 230, 206), Color32::from_rgb(240, 220, 190), Color32::from_rgb(232, 208, 174))
    };
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    for (st, fill) in
        [(&mut w.inactive, inactive), (&mut w.hovered, hovered), (&mut w.active, active), (&mut w.open, active)]
    {
        st.bg_fill = fill;
        st.weak_bg_fill = fill;
        st.bg_stroke = Stroke::NONE;
        st.fg_stroke = Stroke::new(1.0_f32, p.text);
        st.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.border);
    for st in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        st.corner_radius = CornerRadius::same(8);
    }
    ctx.set_visuals(v);
    ctx.set_zoom_factor(s.ui_scale.clamp(0.75, 2.0));

    ctx.style_mut(|st| {
        st.spacing.item_spacing = egui::vec2(8.0, 8.0);
        st.spacing.button_padding = egui::vec2(12.0, 6.0);
        st.spacing.interact_size.y = 28.0;
        st.spacing.menu_margin = Margin::same(8);
        st.spacing.window_margin = Margin::same(18);
        st.spacing.slider_width = 180.0;
        st.interaction.selectable_labels = false;
        st.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, semibold(13.5)),
            (TextStyle::Heading, display(20.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
    });
}

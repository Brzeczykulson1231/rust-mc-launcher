//! Wygląd: czcionki, paleta i styl kontrolek.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle,
};
use mc_launcher::settings::Settings;

// Kolory akcentów (wspólne dla obu motywów)
pub const GREEN: Color32 = Color32::from_rgb(106, 190, 69);
pub const GREEN_DARK: Color32 = Color32::from_rgb(74, 150, 46);
pub const GREEN_DEEP: Color32 = Color32::from_rgb(46, 102, 28);
pub const RED: Color32 = Color32::from_rgb(229, 83, 75);
pub const YELLOW: Color32 = Color32::from_rgb(227, 179, 65);
pub const BLUE: Color32 = Color32::from_rgb(88, 166, 255);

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

pub const DARK: Palette = Palette {
    app: Color32::from_rgb(18, 20, 24),
    sidebar: Color32::from_rgb(23, 26, 32),
    card: Color32::from_rgb(30, 34, 42),
    card_hover: Color32::from_rgb(38, 43, 53),
    border: Color32::from_rgb(44, 49, 60),
    text: Color32::from_rgb(232, 234, 237),
    dim: Color32::from_rgb(150, 157, 168),
    input: Color32::from_rgb(14, 16, 19),
};

pub const LIGHT: Palette = Palette {
    app: Color32::from_rgb(243, 244, 246),
    sidebar: Color32::from_rgb(233, 235, 239),
    card: Color32::from_rgb(255, 255, 255),
    card_hover: Color32::from_rgb(246, 247, 249),
    border: Color32::from_rgb(218, 221, 227),
    text: Color32::from_rgb(31, 35, 40),
    dim: Color32::from_rgb(99, 107, 118),
    input: Color32::from_rgb(247, 248, 250),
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
        Color32::from_rgb(168, 118, 10)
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

/// Czcionki: Inter (tekst), Inter Display (nagłówki), Pixelify Sans (logo, GRAJ).
/// Ikony i emoji z wbudowanych czcionek egui jako zapas.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../../assets/fonts/Inter-Regular.otf"));
    add(&mut fonts, "inter-semibold", include_bytes!("../../assets/fonts/Inter-SemiBold.otf"));
    add(&mut fonts, "inter-display", include_bytes!("../../assets/fonts/InterDisplay-Bold.otf"));
    add(&mut fonts, "pixelify", include_bytes!("../../assets/fonts/PixelifySans-Bold.ttf"));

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
    fonts.families.insert(FontFamily::Name(PIXEL.into()), family(&["pixelify", "inter-semibold"]));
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
    v.hyperlink_color = if s.dark_theme { GREEN } else { GREEN_DARK };
    v.selection.bg_fill = if s.dark_theme { GREEN_DEEP } else { Color32::from_rgb(196, 232, 180) };
    v.selection.stroke = Stroke::new(1.0_f32, if s.dark_theme { GREEN } else { GREEN_DARK });

    let (inactive, hovered, active) = if s.dark_theme {
        (Color32::from_rgb(40, 45, 56), Color32::from_rgb(50, 56, 69), Color32::from_rgb(58, 65, 80))
    } else {
        (Color32::from_rgb(232, 234, 238), Color32::from_rgb(222, 225, 231), Color32::from_rgb(210, 214, 222))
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

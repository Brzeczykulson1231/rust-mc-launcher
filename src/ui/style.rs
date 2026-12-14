//! Elementy wizualne: karty, pigułki, przyciski i pikselowy krajobraz.

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Frame, Pos2, Rect, Response, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, Vec2,
};

use super::theme::{self, GREEN, GREEN_DARK, GREEN_DEEP};

/// Karta: zaokrąglone tło z delikatną ramką.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = theme::pal(ui);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(12)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Wiersz listy (wynik wyszukiwania itp.) – karta z podświetleniem po najechaniu.
pub fn list_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = theme::pal(ui);
    let r = Frame::new().fill(p.card).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(12).inner_margin(12).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        },
    );
    if r.response.hovered() {
        ui.painter().rect_stroke(r.response.rect, 12.0, Stroke::new(1.0_f32, GREEN_DARK), egui::StrokeKind::Inside);
    }
    r.inner
}

/// Przełącznik segmentowy (np. Mody | Paczki | Shadery). Zwraca true przy zmianie.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, String)]) -> bool {
    let p = theme::pal(ui);
    let mut changed = false;
    Frame::new().fill(p.input).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(10).inner_margin(3).show(
        ui,
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (v, label) in options {
                    let sel = *value == *v;
                    let text = RichText::new(label.as_str()).font(theme::semibold(13.5)).color(if sel {
                        Color32::WHITE
                    } else {
                        p.dim
                    });
                    let b = egui::Button::new(text)
                        .fill(if sel { GREEN_DARK } else { Color32::TRANSPARENT })
                        .corner_radius(8)
                        .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
                        *value = *v;
                        changed = true;
                    }
                }
            });
        },
    );
    changed
}

/// Nagłówek sekcji w karcie.
pub fn section(ui: &mut Ui, icon: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).size(16.0).color(GREEN));
        ui.label(RichText::new(title).font(theme::semibold(15.5)));
    });
    ui.add_space(4.0);
}

/// Mała etykieta-pigułka (np. wersja gry).
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new().fill(bg).corner_radius(20).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.label(RichText::new(text).font(theme::semibold(12.0)).color(fg));
    });
}

/// Podpowiedź w polu tekstowym (przygaszona w obu motywach).
pub fn hint(text: &str) -> RichText {
    RichText::new(text).color(Color32::from_gray(125))
}

pub fn primary(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).color(Color32::WHITE)).fill(GREEN_DARK)
}

pub fn danger(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).color(theme::RED))
}

/// Zakładka z podkreśleniem.
pub fn tab(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let p = theme::pal(ui);
    let galley =
        ui.painter().layout_no_wrap(text.to_string(), theme::semibold(14.5), if selected { p.text } else { p.dim });
    let size = galley.size() + Vec2::new(20.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let color = if selected {
        p.text
    } else if resp.hovered() {
        p.text.gamma_multiply(0.85)
    } else {
        p.dim
    };
    ui.painter().galley_with_override_text_color(
        rect.center() - galley.size() / 2.0 - Vec2::new(0.0, 2.0),
        galley,
        color,
    );
    if selected {
        let bar = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.bottom() - 3.0),
            Pos2::new(rect.right() - 8.0, rect.bottom()),
        );
        ui.painter().rect_filled(bar, 2.0, GREEN);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Przycisk w stylu Minecrafta: wypukły, z pikselowym napisem.
pub fn play_button(ui: &mut Ui, text: &str, size: Vec2, enabled: bool, danger: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered() && enabled;
    let (base, light, dark) = if !enabled {
        (Color32::from_gray(90), Color32::from_gray(110), Color32::from_gray(60))
    } else if danger {
        (Color32::from_rgb(190, 60, 52), Color32::from_rgb(226, 98, 88), Color32::from_rgb(120, 34, 30))
    } else {
        (GREEN_DARK, GREEN, GREEN_DEEP)
    };
    let base = if hovered { light.lerp_to_gamma(base, 0.45) } else { base };
    let shift = if pressed { 3.0 } else { 0.0 };
    let painter = ui.painter();
    // Cień pod przyciskiem
    painter.rect_filled(rect.translate(Vec2::new(0.0, 4.0)), 6.0, Color32::from_black_alpha(70));
    // Dolna krawędź (efekt 3D)
    painter.rect_filled(rect, 6.0, dark);
    let face = Rect::from_min_max(rect.min + Vec2::new(0.0, shift), rect.max - Vec2::new(0.0, 5.0 - shift));
    painter.rect_filled(face, 6.0, base);
    // Jasny pasek u góry
    let hl = Rect::from_min_max(face.min + Vec2::new(3.0, 2.0), Pos2::new(face.max.x - 3.0, face.min.y + 5.0));
    painter.rect_filled(hl, 2.0, light.gamma_multiply(0.55));
    painter.rect_stroke(rect, 6.0, Stroke::new(2.0_f32, Color32::from_black_alpha(140)), egui::StrokeKind::Inside);
    // Napis z cieniem
    let font = theme::pixel(size.y * 0.46);
    let c = face.center();
    painter.text(
        c + Vec2::new(2.0, 2.0),
        egui::Align2::CENTER_CENTER,
        text,
        font.clone(),
        Color32::from_black_alpha(150),
    );
    painter.text(c, egui::Align2::CENTER_CENTER, text, font, Color32::WHITE);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

// ------------------------------------------------------------------ krajobraz

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

pub fn seed_of(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) | 1
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn shade(c: Color32, f: f32) -> Color32 {
    let m = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

/// Rysuje pikselowy krajobraz (niebo, słońce/księżyc, wzgórza, drzewa, trawa).
/// Pora dnia i kształt terenu zależą od ziarna.
pub fn render_landscape(seed: u64, w: usize, h: usize) -> ColorImage {
    let mut rng = Rng(seed);
    let mood = rng.next() % 4;
    // (niebo góra, niebo dół, wzgórza daleko, wzgórza blisko)
    let (sky_top, sky_bot, far, near) = match mood {
        0 => (
            Color32::from_rgb(58, 120, 214),
            Color32::from_rgb(166, 214, 255),
            Color32::from_rgb(98, 150, 170),
            Color32::from_rgb(70, 130, 60),
        ),
        1 => (
            Color32::from_rgb(44, 40, 108),
            Color32::from_rgb(244, 140, 82),
            Color32::from_rgb(120, 70, 110),
            Color32::from_rgb(54, 70, 52),
        ),
        2 => (
            Color32::from_rgb(8, 12, 36),
            Color32::from_rgb(38, 56, 110),
            Color32::from_rgb(30, 42, 80),
            Color32::from_rgb(22, 46, 34),
        ),
        _ => (
            Color32::from_rgb(90, 110, 190),
            Color32::from_rgb(250, 200, 140),
            Color32::from_rgb(130, 140, 170),
            Color32::from_rgb(76, 120, 66),
        ),
    };
    let ground = h.saturating_sub(4);
    let mut img = ColorImage::new([w, h], sky_top);
    // Niebo w pasach (efekt pikselowy)
    for y in 0..h {
        let t = (y as f32 / (h as f32 * 0.8)).min(1.0);
        let band = (t * 8.0).floor() / 8.0;
        let c = lerp(sky_top, sky_bot, band);
        for x in 0..w {
            img[(x, y)] = c;
        }
    }
    // Gwiazdy w nocy
    if mood == 2 {
        for _ in 0..(w * h / 160).max(1) {
            let (x, y) = ((rng.next() as usize) % w, (rng.next() as usize) % (h * 2 / 5).max(1));
            img[(x, y)] = lerp(img[(x, y)], Color32::from_rgb(230, 230, 255), 0.4 + rng.f() * 0.5);
        }
    }
    // Słońce / księżyc
    let sun = if mood == 2 { Color32::from_rgb(230, 230, 210) } else { Color32::from_rgb(255, 236, 150) };
    let (sx, sy, sr) =
        ((w as f32 * (0.55 + rng.f() * 0.35)) as usize, (h as f32 * (0.12 + rng.f() * 0.15)) as usize, 3 + h / 14);
    for y in sy..(sy + sr).min(h) {
        for x in sx..(sx + sr).min(w) {
            img[(x, y)] = sun;
        }
    }
    // Chmury
    if mood != 2 {
        for _ in 0..(w / 30).max(2) {
            let (cx, cy) = ((rng.next() as usize) % w, 2 + (rng.next() as usize) % (h / 4).max(1));
            let (cw, ch) = (6 + (rng.next() % 10) as usize, 2);
            for y in cy..(cy + ch).min(h) {
                for x in cx..(cx + cw).min(w) {
                    img[(x, y)] = lerp(img[(x, y)], Color32::WHITE, 0.75);
                }
            }
        }
    }
    // Wzgórza: suma sinusoid
    let (p1, p2, p3) =
        (rng.f() * std::f32::consts::TAU, rng.f() * std::f32::consts::TAU, rng.f() * std::f32::consts::TAU);
    let hill = |x: f32, scale: f32, base: f32| -> f32 {
        base + scale * (0.5 * (x * 0.045 + p1).sin() + 0.3 * (x * 0.11 + p2).sin() + 0.2 * (x * 0.23 + p3).sin())
    };
    for x in 0..w {
        let xf = x as f32;
        let far_top = (hill(xf, h as f32 * 0.14, h as f32 * 0.52)).max(0.0) as usize;
        let near_top = (hill(xf * 1.7 + 40.0, h as f32 * 0.12, h as f32 * 0.68)).max(0.0) as usize;
        for y in far_top.min(h)..ground {
            img[(x, y)] = far;
        }
        for y in near_top.min(h)..ground {
            let d = ((y - near_top) as f32 / 10.0).min(1.0);
            img[(x, y)] = shade(near, 1.0 - d * 0.25);
        }
        // Drzewa na bliskich wzgórzach
        if x % 9 == (seed as usize % 9) && rng.f() < 0.55 && near_top > 6 && x + 2 < w && x >= 2 {
            let leaves = if mood == 2 { Color32::from_rgb(20, 60, 36) } else { shade(near, 0.75) };
            let trunk = Color32::from_rgb(96, 70, 44);
            for y in (near_top - 3)..near_top {
                img[(x, y)] = trunk;
            }
            for y in (near_top - 6)..(near_top - 3) {
                for dx in 0..3 {
                    img[(x + dx - 1, y)] = leaves;
                }
            }
        }
    }
    // Ziemia: rząd trawy i ziemia pod spodem
    let grass = [Color32::from_rgb(98, 168, 56), Color32::from_rgb(110, 182, 64), Color32::from_rgb(86, 150, 48)];
    let dirt = [Color32::from_rgb(134, 96, 67), Color32::from_rgb(121, 85, 58), Color32::from_rgb(150, 108, 74)];
    let night = if mood == 2 { 0.55 } else { 1.0 };
    for y in ground..h {
        for x in 0..w {
            let i = (rng.next() % 3) as usize;
            let c = if y == ground { grass[i] } else { dirt[i] };
            img[(x, y)] = shade(c, night);
        }
    }
    // Przyciemnienie dołu (czytelność napisów)
    for y in 0..h {
        let t = ((y as f32 / h as f32) - 0.35).max(0.0) / 0.65;
        for x in 0..w {
            let left = 1.0 - (x as f32 / w as f32);
            img[(x, y)] = shade(img[(x, y)], 1.0 - 0.5 * t * (0.5 + 0.5 * left));
        }
    }
    img
}

/// Tekstura krajobrazu z pamięci podręcznej egui.
pub fn landscape_texture(ctx: &egui::Context, seed: u64, w: usize, h: usize) -> TextureHandle {
    let id = egui::Id::new(("landscape", seed, w, h));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let img = render_landscape(seed, w, h);
    let tex = ctx.load_texture(format!("landscape-{seed}-{w}x{h}"), img, TextureOptions::NEAREST);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Baner z krajobrazem. Zwraca prostokąt, na którym można rysować treść.
pub fn banner(ui: &mut Ui, seed: u64, height: f32) -> Rect {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let px = 6.0;
    let (w, h) = (((width / px).ceil() as usize / 8 + 1) * 8, (height / px).ceil() as usize);
    let tex = landscape_texture(ui.ctx(), seed, w, h);
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new((width / px) / w as f32, 1.0));
    egui::Image::new((tex.id(), rect.size())).uv(uv).corner_radius(CornerRadius::same(14)).paint_at(ui, rect);
    rect
}

/// Tekst z cieniem (na banerze).
pub fn shadow_text(
    painter: &egui::Painter,
    pos: Pos2,
    anchor: egui::Align2,
    text: &str,
    font: egui::FontId,
    color: Color32,
) -> Rect {
    painter.text(pos + Vec2::new(1.5, 1.5), anchor, text, font.clone(), Color32::from_black_alpha(160));
    painter.text(pos, anchor, text, font, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_is_deterministic() {
        let a = render_landscape(seed_of("Survival"), 64, 32);
        let b = render_landscape(seed_of("Survival"), 64, 32);
        let c = render_landscape(seed_of("Inny"), 64, 32);
        assert_eq!(a.pixels, b.pixels);
        assert_ne!(a.pixels, c.pixels);
        // tiny sizes must not panic
        for (w, h) in [(1, 1), (3, 5), (8, 8), (200, 12)] {
            let _ = render_landscape(7, w, h);
        }
    }
}

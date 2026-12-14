//! Elementy wizualne: karty, pigułki, przyciski i pikselowy krajobraz.

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Frame, Pos2, Rect, Response, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, Vec2,
};

use super::theme::{self, ACCENT, ACCENT_DARK, ON_ACCENT};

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
        ui.painter().rect_stroke(r.response.rect, 12.0, Stroke::new(1.0_f32, ACCENT_DARK), egui::StrokeKind::Inside);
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
                        ON_ACCENT
                    } else {
                        p.dim
                    });
                    let b = egui::Button::new(text)
                        .fill(if sel { ACCENT } else { Color32::TRANSPARENT })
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
        ui.label(RichText::new(icon).size(16.0).color(ACCENT));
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
    egui::Button::new(RichText::new(text.into()).color(ON_ACCENT)).fill(ACCENT)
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
        ui.painter().rect_filled(bar, 2.0, ACCENT);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Przycisk-burger: bułka z sezamem, pod spodem sałata i kotlet.
pub fn play_button(ui: &mut Ui, text: &str, size: Vec2, enabled: bool, danger: bool) -> Response {
    use theme::{BUN, BUN_DARK, BUN_LIGHT, PATTY, SESAME};
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered() && enabled;
    let (base, light, dark) = if !enabled {
        (Color32::from_gray(110), Color32::from_gray(140), Color32::from_gray(70))
    } else if danger {
        (theme::RED, Color32::from_rgb(244, 118, 96), Color32::from_rgb(140, 32, 22))
    } else {
        (BUN, BUN_LIGHT, BUN_DARK)
    };
    let base = if hovered { light.lerp_to_gamma(base, 0.5) } else { base };
    let shift = if pressed { 3.0 } else { 0.0 };
    let round = |top: u8, bottom: u8| CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
    let painter = ui.painter();
    let h = rect.height();
    // Cień
    painter.rect_filled(rect.translate(Vec2::new(0.0, 5.0)), round(28, 12), Color32::from_black_alpha(80));
    // Dolna bułka (krawędź 3D)
    painter.rect_filled(rect, round(28, 12), dark);
    // Kotlet + sałata nad dolną bułką
    let patty = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, rect.bottom() - 13.0),
        Pos2::new(rect.right() - 2.0, rect.bottom() - 6.0),
    );
    painter.rect_filled(patty, 3.0, if enabled { PATTY } else { Color32::from_gray(60) });
    if enabled {
        let lettuce = theme::GREEN;
        let y = rect.bottom() - 15.0 + shift * 0.3;
        let mut x = rect.left() + 4.0;
        let mut up = false;
        while x < rect.right() - 6.0 {
            let w = 8.0f32.min(rect.right() - 4.0 - x);
            let r = Rect::from_min_size(Pos2::new(x, y + if up { 0.0 } else { 2.0 }), Vec2::new(w, 4.0));
            painter.rect_filled(r, 2.0, lettuce);
            x += 7.0;
            up = !up;
        }
    }
    // Górna bułka
    let face = Rect::from_min_max(
        rect.min + Vec2::new(0.0, shift),
        Pos2::new(rect.right(), rect.bottom() - 16.0 + shift * 0.5),
    );
    painter.rect_filled(face, round(28, 8), base);
    let hl = Rect::from_min_max(face.min + Vec2::new(22.0, 4.0), Pos2::new(face.max.x - 22.0, face.min.y + 9.0));
    painter.rect_filled(hl, 4.0, light.gamma_multiply(0.7));
    painter.rect_stroke(
        face,
        round(28, 8),
        Stroke::new(2.0_f32, Color32::from_black_alpha(110)),
        egui::StrokeKind::Inside,
    );
    // Sezam
    if enabled {
        let seeds = [
            (0.12, 0.30),
            (0.22, 0.16),
            (0.78, 0.16),
            (0.88, 0.32),
            (0.07, 0.55),
            (0.93, 0.58),
            (0.33, 0.13),
            (0.67, 0.13),
        ];
        for (fx, fy) in seeds {
            let c = Pos2::new(face.left() + face.width() * fx, face.top() + face.height() * fy);
            painter.rect_filled(Rect::from_center_size(c, Vec2::new(6.0, 3.0)), 1.5, SESAME);
        }
    }
    // Napis
    let font = theme::pixel(h * 0.30);
    let c = face.center() + Vec2::new(0.0, 1.0);
    painter.text(
        c + Vec2::new(2.0, 2.0),
        egui::Align2::CENTER_CENTER,
        text,
        font.clone(),
        Color32::from_rgb(70, 36, 14),
    );
    painter.text(c, egui::Align2::CENTER_CENTER, text, font, Color32::WHITE);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

// ------------------------------------------------------------------ scena z burgerem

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
    fn chance(&mut self, p: f32) -> bool {
        self.f() < p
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

fn put(img: &mut ColorImage, x: i32, y: i32, c: Color32) {
    let [w, h] = img.size;
    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
        img[(x as usize, y as usize)] = c;
    }
}

fn hline(img: &mut ColorImage, x0: i32, x1: i32, y: i32, c: Color32) {
    for x in x0..x1 {
        put(img, x, y, c);
    }
}

#[derive(Clone, Copy)]
struct Toppings {
    double: bool,
    cheese: bool,
    tomato: bool,
    bacon: bool,
}

/// Rysuje pikselowego burgera stojącego na `bottom` (dolny rząd), od `x0`, szerokość `bw`.
fn draw_burger(img: &mut ColorImage, x0: i32, bottom: i32, bw: i32, u: i32, t: Toppings, rng: &mut Rng) {
    use theme::{BUN, BUN_DARK, BUN_LIGHT, PATTY, SESAME};
    let x1 = x0 + bw;
    let mut y = bottom;
    // Dolna bułka
    for r in 0..2 * u {
        let inset = if r == 0 { 1 } else { 0 };
        hline(img, x0 + inset, x1 - inset, y, if r == 0 { BUN_DARK } else { BUN });
        y -= 1;
    }
    // Kotlet(y)
    let patties = if t.double { 2 } else { 1 };
    for i in 0..patties {
        for r in 0..2 * u {
            for x in x0..x1 {
                let c = if rng.chance(0.18) {
                    shade(PATTY, 1.35)
                } else if r == 0 {
                    shade(PATTY, 0.8)
                } else {
                    PATTY
                };
                put(img, x, y, c);
            }
            y -= 1;
        }
        if i == 0 && t.double && t.cheese {
            hline(img, x0 - 1, x1 + 1, y, theme::YELLOW);
            y -= 1;
        }
    }
    // Ser z kapiącymi rogami
    if t.cheese {
        for r in 0..u {
            hline(img, x0 - 1, x1 + 1, y, if r == 0 { theme::ACCENT_DARK } else { theme::YELLOW });
            y -= 1;
        }
        let mut x = x0 + 1;
        while x < x1 - 1 {
            for d in 1..=u + 1 {
                put(img, x, y + u + d, theme::YELLOW);
            }
            x += 3 + (rng.next() % 4) as i32;
        }
    }
    // Bekon
    if t.bacon {
        for r in 0..u {
            for x in x0..x1 {
                let wave = ((x + r) / 2) % 2 == 0;
                put(img, x, y, if wave { Color32::from_rgb(196, 76, 60) } else { Color32::from_rgb(240, 170, 150) });
            }
            y -= 1;
        }
    }
    // Pomidor
    if t.tomato {
        for _ in 0..u {
            hline(img, x0, x1, y, theme::RED);
            y -= 1;
        }
    }
    // Sałata (falista, wystaje poza bułkę)
    for r in 0..u {
        for x in (x0 - 2)..(x1 + 2) {
            let c = if (x + r) % 3 == 0 { theme::GREEN_DARK } else { theme::GREEN };
            put(img, x, y, c);
            if r == 0 && (x - x0) % 3 == 0 {
                put(img, x, y + 1, theme::GREEN);
            }
        }
        y -= 1;
    }
    // Górna bułka – kopuła z sezamem
    let top_h = (4 * u).max(3);
    let half = bw as f32 / 2.0;
    for r in 0..top_h {
        // r = 0 to dolny rząd kopuły
        let t_ = (r as f32 + 0.5) / top_h as f32;
        let inset = (half * (1.0 - (1.0 - t_ * t_).max(0.0).sqrt())).round() as i32;
        let c = lerp(BUN, BUN_LIGHT, t_ * 0.8);
        hline(img, x0 + inset, x1 - inset, y, c);
        put(img, x0 + inset, y, BUN_DARK);
        put(img, x1 - inset - 1, y, BUN_DARK);
        y -= 1;
    }
    // Sezam
    let seeds = (bw * top_h / 14).max(2);
    for _ in 0..seeds {
        let r = 1 + (rng.next() % (top_h as u64 - 1).max(1)) as i32;
        let t_ = (r as f32 + 0.5) / top_h as f32;
        let inset = (half * (1.0 - (1.0 - t_ * t_).max(0.0).sqrt())).round() as i32 + 1;
        let span = (bw - 2 * inset).max(1);
        let x = x0 + inset + (rng.next() % span as u64) as i32;
        let yy = y + top_h - r;
        put(img, x, yy, SESAME);
    }
}

/// Scena w stylu baru: ściana ze wzorem, lada, szachownica i burger (+ frytki).
/// Kolor ściany i składniki burgera zależą od ziarna.
pub fn render_landscape(seed: u64, w: usize, h: usize) -> ColorImage {
    let mut rng = Rng(seed);
    let mood = rng.next() % 4;
    let (top, bot) = match mood {
        0 => (Color32::from_rgb(120, 26, 20), Color32::from_rgb(200, 58, 38)), // ketchup
        1 => (Color32::from_rgb(150, 96, 14), Color32::from_rgb(228, 162, 44)), // musztarda
        2 => (Color32::from_rgb(14, 72, 78), Color32::from_rgb(36, 130, 126)), // bar retro
        _ => (Color32::from_rgb(40, 22, 58), Color32::from_rgb(96, 50, 112)),  // nocny bar
    };
    let mut img = ColorImage::new([w, h], top);
    let floor_h = (h / 7).max(2);
    let wall_h = h.saturating_sub(floor_h);
    for y in 0..h {
        let t = (y as f32 / wall_h.max(1) as f32).min(1.0);
        let c = lerp(top, bot, (t * 6.0).floor() / 6.0);
        for x in 0..w {
            // Delikatny wzór „sezamowy” na ścianie
            let dot = (x + if (y / 4).is_multiple_of(2) { 0 } else { 3 }) % 6 == 0 && y % 4 == 1;
            img[(x, y)] = if dot { shade(c, 1.18) } else { c };
        }
    }
    // Lada (chromowany pasek)
    if wall_h >= 2 {
        let y = wall_h as i32 - 1;
        hline(&mut img, 0, w as i32, y, Color32::from_rgb(214, 214, 222));
        if wall_h >= 3 {
            hline(&mut img, 0, w as i32, y - 1, Color32::from_rgb(150, 150, 160));
        }
    }
    // Podłoga w szachownicę
    let cell = (floor_h / 2).max(1);
    for y in wall_h..h {
        for x in 0..w {
            let light = ((x / cell) + ((y - wall_h) / cell)).is_multiple_of(2);
            let c = if light { Color32::from_rgb(240, 228, 206) } else { Color32::from_rgb(44, 30, 24) };
            img[(x, y)] = shade(c, 0.75 + 0.25 * ((y - wall_h) as f32 / floor_h as f32));
        }
    }
    // Burger
    let u = (h as i32 / 18).max(1);
    let bw = ((14 * u) as usize).min(w.saturating_sub(2)).max(4) as i32;
    let wide = w as i32 > bw * 3;
    let x0 = if wide { w as i32 - bw - w as i32 / 10 } else { (w as i32 - bw) / 2 };
    let toppings = Toppings {
        double: rng.chance(0.4),
        cheese: rng.chance(0.85),
        tomato: rng.chance(0.6),
        bacon: rng.chance(0.35),
    };
    draw_burger(&mut img, x0, wall_h as i32 - 3, bw, u, toppings, &mut rng);
    // Frytki obok (tylko na szerokim banerze)
    if wide {
        let fx = x0 - 9 * u;
        let base = wall_h as i32 - 3;
        let (bw2, bh) = (6 * u, 6 * u);
        for i in 0..bw2 {
            for k in 0..(4 * u + (i % 3)) {
                put(
                    &mut img,
                    fx + i,
                    base - bh - k + 2 * u,
                    if (i + k) % 5 == 0 { theme::ACCENT_DARK } else { theme::YELLOW },
                );
            }
        }
        for r in 0..bh {
            let inset = if r < u { 0 } else { (r - u) / (2 * u).max(1) };
            hline(&mut img, fx + inset, fx + bw2 - inset, base - r + 1, theme::RED);
        }
        hline(&mut img, fx, fx + bw2, base - bh + 1, Color32::from_rgb(250, 230, 210));
    }
    // Przyciemnienie z lewej i u dołu (czytelność napisów)
    for y in 0..h {
        let ty = ((y as f32 / h as f32) - 0.5).max(0.0) * 0.6;
        for x in 0..w {
            let tx = (1.0 - x as f32 / (w as f32 * 0.7)).max(0.0);
            img[(x, y)] = shade(img[(x, y)], 1.0 - 0.55 * tx - ty * 0.5);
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

//! Wspólne kontrolki.

use std::time::Duration;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, TextureOptions, Vec2};
use mc_launcher::instance::{self, Instance};
use mc_launcher::loaders::{self, LoaderKind};
use mc_launcher::manifest::VersionManifest;

use super::{style, theme, App, ToastKind, VersionFilter};

/// Otwiera folder lub adres w systemie.
pub fn open_in_system(target: &str) -> std::io::Result<()> {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(target);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(target);
        c
    };
    cmd.spawn().map(|_| ())
}

fn initial_color(name: &str) -> Color32 {
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let palette = [
        Color32::from_rgb(76, 140, 74),
        Color32::from_rgb(70, 120, 170),
        Color32::from_rgb(160, 100, 60),
        Color32::from_rgb(130, 90, 170),
        Color32::from_rgb(170, 70, 90),
        Color32::from_rgb(60, 140, 140),
    ];
    palette[(h as usize) % palette.len()]
}

/// Główka skina (twarz + warstwa czapki) albo kolorowy kwadrat z literą.
pub fn avatar(ui: &mut egui::Ui, skin_url: Option<&str>, name: &str, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    // Skórka jeszcze się ładuje albo nie da się jej pobrać – pokaż literę.
    let ready = skin_url.is_some_and(|url| {
        matches!(
            egui::Image::from_uri(url.to_string()).load_for_size(ui.ctx(), Vec2::splat(64.0)),
            Ok(egui::load::TexturePoll::Ready { .. })
        )
    });
    match skin_url.filter(|_| ready) {
        Some(url) => {
            let px = |x: f32, y: f32| Pos2::new(x / 64.0, y / 64.0);
            for uv in
                [Rect::from_min_max(px(8.0, 8.0), px(16.0, 16.0)), Rect::from_min_max(px(40.0, 8.0), px(48.0, 16.0))]
            {
                egui::Image::from_uri(url.to_string())
                    .uv(uv)
                    .texture_options(TextureOptions::NEAREST)
                    .corner_radius(3)
                    .paint_at(ui, rect);
            }
        }
        None => {
            ui.painter().rect_filled(rect, 4.0, initial_color(name));
            let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(size * 0.55),
                Color32::WHITE,
            );
        }
    }
}

/// Kolor loadera dopasowany do tła (na jasnym tle ciemniejszy).
pub fn loader_color_ui(ui: &egui::Ui, kind: LoaderKind) -> Color32 {
    let c = loader_color(kind);
    if ui.visuals().dark_mode {
        c
    } else {
        Color32::from_rgb((c.r() as f32 * 0.6) as u8, (c.g() as f32 * 0.6) as u8, (c.b() as f32 * 0.6) as u8)
    }
}

pub fn loader_color(kind: LoaderKind) -> Color32 {
    match kind {
        LoaderKind::Vanilla => Color32::from_rgb(106, 190, 69),
        LoaderKind::Fabric => Color32::from_rgb(219, 200, 150),
        LoaderKind::Quilt => Color32::from_rgb(170, 120, 230),
        LoaderKind::Forge => Color32::from_rgb(140, 160, 200),
        LoaderKind::NeoForge => Color32::from_rgb(240, 150, 70),
    }
}

/// Miniatura profilu: mały pikselowy krajobraz + plakietka loadera.
pub fn instance_thumb(ui: &mut egui::Ui, inst: &Instance, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let tex = style::landscape_texture(ui.ctx(), style::seed_of(&inst.name), 16, 16);
    egui::Image::new((tex.id(), rect.size())).corner_radius(8).paint_at(ui, rect);
    if inst.loader != LoaderKind::Vanilla {
        let letter = match inst.loader {
            LoaderKind::Fabric => "F",
            LoaderKind::Quilt => "Q",
            LoaderKind::Forge => "Fg",
            _ => "N",
        };
        let c = Pos2::new(rect.right() - 6.0, rect.bottom() - 6.0);
        let r = 9.0;
        ui.painter().circle_filled(c, r, Color32::from_black_alpha(200));
        ui.painter().circle_filled(c, r - 1.5, loader_color(inst.loader));
        ui.painter().text(c, egui::Align2::CENTER_CENTER, letter, theme::semibold(9.5), Color32::from_rgb(25, 25, 25));
    }
}

pub fn instance_card(
    ui: &mut egui::Ui,
    inst: &Instance,
    selected: bool,
    running: bool,
    busy: bool,
    installed: bool,
) -> egui::Response {
    let p = theme::pal(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let bg = if selected {
        p.card
    } else if hovered {
        p.card_hover.gamma_multiply(0.8)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 10.0, bg);
    if selected {
        ui.painter().rect_stroke(rect, 10.0, egui::Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        let bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + 12.0),
            Pos2::new(rect.left() + 3.0, rect.bottom() - 12.0),
        );
        ui.painter().rect_filled(bar, 2.0, theme::GREEN);
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(9.0, 8.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    instance_thumb(&mut child, inst, 42.0);
    child.add_space(2.0);
    child.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(&inst.name).font(theme::semibold(14.0))).truncate());
        let status = if running {
            RichText::new("▶ gra działa").color(theme::GREEN).small()
        } else if busy {
            RichText::new("⏳ pracuję…").color(theme::YELLOW).small()
        } else {
            let text =
                if installed { inst.display_version() } else { format!("{} · do pobrania", inst.display_version()) };
            RichText::new(text).small().color(p.dim)
        };
        ui.add(egui::Label::new(status).truncate());
    });
    // Interakcja rejestrowana na końcu – nad zawartością karty.
    let resp = ui.interact(rect, ui.id().with(("instance_card", &inst.dir)), Sense::click());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!(
        "{}\nCzas gry: {}\nPrawy przycisk: więcej opcji",
        inst.display_version(),
        instance::format_duration(inst.play_time_secs)
    ))
}

/// Konto w pasku górnym: awatar + nick w zaokrąglonej ramce.
pub fn account_chip(ui: &mut egui::Ui, acc: Option<&mc_launcher::auth::Account>) -> egui::Response {
    let p = theme::pal(ui);
    let name = acc.map(|a| a.username.clone()).unwrap_or_else(|| "Dodaj konto".into());
    let skin = acc.and_then(|a| a.skin_url.clone());
    let kind = match acc.map(|a| a.kind) {
        Some(mc_launcher::auth::AccountKind::Microsoft) => "Microsoft",
        Some(mc_launcher::auth::AccountKind::Offline) => "offline",
        None => "kliknij, aby się zalogować",
    };
    let frame = egui::Frame::new()
        .fill(p.card)
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(22)
        .inner_margin(egui::Margin { left: 12, right: 5, top: 4, bottom: 4 });
    let text_w = {
        let f = |t: &str, font: egui::FontId| ui.painter().layout_no_wrap(t.to_string(), font, p.text).size().x;
        f(&name, theme::semibold(13.5)).max(f(kind, egui::FontId::proportional(10.5)))
    };
    let width = 12.0 + 30.0 + 8.0 + text_w + 8.0 + 12.0 + 6.0;
    let r = ui
        .allocate_ui_with_layout(Vec2::new(width, 44.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                avatar(ui, skin.as_deref(), &name, 30.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(&name).font(theme::semibold(13.5)));
                    ui.label(RichText::new(kind).size(10.5).color(p.dim));
                });
                ui.label(RichText::new("⏷").size(11.0).color(p.dim));
            })
        })
        .inner
        .response;
    let resp = ui.interact(r.rect, ui.id().with("account_chip"), Sense::click());
    if resp.hovered() {
        ui.painter().rect_stroke(r.rect, 22.0, egui::Stroke::new(1.0_f32, theme::GREEN), egui::StrokeKind::Inside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Konta")
}

pub fn welcome(ui: &mut egui::Ui, app: &mut App) {
    let p = theme::pal(ui);
    let rect = style::banner(ui, style::seed_of("Witaj w Rust MC Launcher"), 230.0);
    let painter = ui.painter_at(rect);
    let left = rect.left() + 32.0;
    style::shadow_text(
        &painter,
        Pos2::new(left, rect.top() + 44.0),
        egui::Align2::LEFT_CENTER,
        "Witaj!",
        theme::pixel(40.0),
        Color32::WHITE,
    );
    style::shadow_text(
        &painter,
        Pos2::new(left, rect.top() + 92.0),
        egui::Align2::LEFT_CENTER,
        "Twój własny launcher Minecrafta – mody, modpacki i wszystkie wersje.",
        theme::semibold(16.0),
        Color32::from_gray(235),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::new(left, rect.bottom() - 84.0), Vec2::new(300.0, 60.0))),
    );
    let can = app.manifest.is_some();
    if style::play_button(&mut child, "NOWY PROFIL", Vec2::new(260.0, 54.0), can, false).clicked() {
        app.new_dialog = Some(super::dialogs::NewInstanceDialog::new(app));
    }
    ui.add_space(18.0);
    ui.columns(3, |cols| {
        let steps = [
            ("1", "Zaloguj się", "Kliknij konto u góry i zaloguj się kontem Microsoft."),
            ("2", "Utwórz profil", "Wybierz wersję gry, a jeśli chcesz mody – Fabric, Forge lub inny loader."),
            ("3", "Graj!", "Launcher sam pobierze grę, Javę i biblioteki."),
        ];
        for (col, (n, title, text)) in cols.iter_mut().zip(steps) {
            style::card(col, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(n).font(theme::pixel(26.0)).color(theme::GREEN));
                    ui.label(RichText::new(title).font(theme::semibold(15.0)));
                });
                ui.label(RichText::new(text).color(p.dim));
            });
        }
    });
    if !can {
        ui.add_space(10.0);
        if app.manifest_loading() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Pobieranie listy wersji…").color(p.dim));
            });
        } else if let Some(e) = &app.manifest_error {
            ui.colored_label(theme::RED, e);
        }
    }
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "release" => "wydanie",
        "snapshot" => "snapshot",
        "old_beta" => "beta",
        "old_alpha" => "alfa",
        _ => "inna",
    }
}

/// Lista rozwijana wersji gry z wyszukiwarką. Zwraca true przy zmianie.
pub fn version_picker(
    ui: &mut egui::Ui,
    id: &str,
    manifest: &VersionManifest,
    selected: &mut String,
    filter: &mut VersionFilter,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(if selected.is_empty() { "wybierz…" } else { selected.as_str() })
            .width(170.0)
            .height(360.0)
            .show_ui(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut filter.text)
                        .hint_text(super::style::hint("🔍 szukaj…"))
                        .desired_width(150.0),
                );
                ui.checkbox(&mut filter.show_all, "snapshoty i stare");
                ui.separator();
                let f = filter.text.to_lowercase();
                let mut shown = 0;
                for v in manifest
                    .versions
                    .iter()
                    .filter(|v| filter.show_all || v.kind == "release")
                    .filter(|v| v.id.to_lowercase().contains(&f))
                {
                    let label =
                        if v.kind == "release" { v.id.clone() } else { format!("{}  ({})", v.id, kind_label(&v.kind)) };
                    if ui.selectable_value(selected, v.id.clone(), label).changed() {
                        changed = true;
                    }
                    shown += 1;
                }
                if shown == 0 {
                    ui.weak("Brak wyników");
                }
            });
        if manifest.versions.first().map(|v| &v.id) != Some(selected)
            && ui.small_button("najnowsza").on_hover_text(format!("Ustaw {}", manifest.latest.release)).clicked()
        {
            *selected = manifest.latest.release.clone();
            changed = true;
        }
    });
    changed
}

/// Wybór loadera i jego wersji. Zwraca true przy zmianie.
pub fn loader_picker(
    ui: &mut egui::Ui,
    app: &mut App,
    id: &str,
    game: &str,
    kind: &mut LoaderKind,
    version: &mut String,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(format!("{id}_kind"))
        .selected_text(RichText::new(kind.label()).color(loader_color_ui(ui, *kind)))
        .width(170.0)
        .show_ui(ui, |ui| {
            for k in LoaderKind::ALL {
                let label = RichText::new(k.label()).color(loader_color_ui(ui, k));
                if ui.selectable_label(*kind == k, label).clicked() && *kind != k {
                    *kind = k;
                    version.clear();
                    changed = true;
                }
            }
        });
    if *kind == LoaderKind::Vanilla {
        return changed;
    }
    let state = app.loader_versions(*kind, game).map(|r| r.cloned().map_err(|e| e.clone()));
    ui.horizontal(|ui| match state {
        None => {
            ui.spinner();
            ui.weak(format!("Szukam wersji {}…", kind.label()));
        }
        Some(Err(e)) => {
            ui.colored_label(theme::RED, format!("Nie udało się pobrać wersji: {e}"));
        }
        Some(Ok(list)) if list.is_empty() => {
            ui.colored_label(theme::warn(ui), format!("{} nie obsługuje jeszcze wersji {game}", kind.label()));
        }
        Some(Ok(list)) => {
            if version.is_empty() || !list.iter().any(|v| &v.version == version) {
                if let Some(d) = loaders::pick_default(&list) {
                    if *version != d {
                        *version = d;
                        changed = true;
                    }
                }
            }
            ui.label("Wersja loadera:");
            egui::ComboBox::from_id_salt(id).selected_text(version.as_str()).height(300.0).show_ui(ui, |ui| {
                for v in &list {
                    let label = if v.is_stable() { v.version.clone() } else { format!("{} (beta)", v.version) };
                    if ui.selectable_value(version, v.version.clone(), label).changed() {
                        changed = true;
                    }
                }
            });
        }
    });
    changed
}

pub fn toasts(ctx: &egui::Context, app: &mut App) {
    const LIFE: Duration = Duration::from_secs(6);
    app.toasts.retain(|t| t.created.elapsed() < LIFE);
    if app.toasts.len() > 5 {
        let n = app.toasts.len() - 5;
        app.toasts.drain(..n);
    }
    let mut remove = None;
    egui::Area::new(egui::Id::new("toasts"))
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-12.0, -64.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_max_width(380.0);
            for (i, t) in app.toasts.iter().enumerate() {
                let (color, icon) = match t.kind {
                    ToastKind::Info => (theme::BLUE, "ℹ"),
                    ToastKind::Success => (theme::GREEN, "✔"),
                    ToastKind::Error => (theme::RED, "⚠"),
                };
                let p = theme::pal(ui);
                let r = egui::Frame::new()
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0_f32, p.border))
                    .corner_radius(10)
                    .inner_margin(egui::Margin { left: 14, right: 14, top: 10, bottom: 10 })
                    .shadow(ui.visuals().popup_shadow)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon).size(16.0).color(color));
                            ui.add(egui::Label::new(&t.text).wrap());
                        });
                    })
                    .response;
                let bar = Rect::from_min_max(
                    r.rect.min + Vec2::new(0.0, 8.0),
                    Pos2::new(r.rect.min.x + 3.0, r.rect.max.y - 8.0),
                );
                ui.painter().rect_filled(bar, 2.0, color);
                let r = r.interact(Sense::click());
                if r.clicked() {
                    remove = Some(i);
                }
                ui.add_space(4.0);
            }
        });
    if let Some(i) = remove {
        app.toasts.remove(i);
    }
}

pub fn drop_overlay(ctx: &egui::Context) {
    let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
    if !hovering {
        return;
    }
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
    painter.rect_filled(screen, 0.0, Color32::from_black_alpha(170));
    painter.text(
        screen.center(),
        egui::Align2::CENTER_CENTER,
        "Upuść pliki .jar (mody) lub .zip (paczki zasobów)",
        egui::FontId::proportional(22.0),
        Color32::WHITE,
    );
}

pub fn copyable_code(ui: &mut egui::Ui, text: &str, size: f32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).monospace().size(size).strong());
        if ui.button("📋 Kopiuj").clicked() {
            ui.ctx().copy_text(text.to_string());
        }
    });
}

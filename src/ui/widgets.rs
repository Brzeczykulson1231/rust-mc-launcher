//! Wspólne kontrolki.

use std::time::Duration;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, TextureOptions, Vec2};
use mc_launcher::instance::{self, Instance};
use mc_launcher::loaders::{self, LoaderKind};
use mc_launcher::manifest::VersionManifest;

use super::{theme, App, ToastKind, VersionFilter};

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

/// Ikona profilu: kolorowy blok z literą loadera.
fn instance_icon(ui: &mut egui::Ui, inst: &Instance, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let (top, side, letter) = match inst.loader {
        LoaderKind::Vanilla => (Color32::from_rgb(98, 160, 60), Color32::from_rgb(134, 96, 67), ""),
        LoaderKind::Fabric => (Color32::from_rgb(219, 208, 167), Color32::from_rgb(56, 52, 42), "F"),
        LoaderKind::Quilt => (Color32::from_rgb(150, 110, 200), Color32::from_rgb(70, 50, 110), "Q"),
        LoaderKind::Forge => (Color32::from_rgb(120, 130, 150), Color32::from_rgb(40, 45, 60), "Fg"),
        LoaderKind::NeoForge => (Color32::from_rgb(230, 140, 60), Color32::from_rgb(90, 50, 25), "N"),
    };
    let p = ui.painter();
    p.rect_filled(rect, 5.0, side);
    let top_rect = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + size * 0.35));
    p.rect_filled(top_rect, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, top);
    if !letter.is_empty() {
        p.text(
            rect.center() + Vec2::new(0.0, size * 0.12),
            egui::Align2::CENTER_CENTER,
            letter,
            egui::FontId::proportional(size * 0.45),
            Color32::WHITE,
        );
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
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let visuals = ui.visuals();
    let bg = if selected {
        visuals.selection.bg_fill.gamma_multiply(0.55)
    } else if hovered {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6.0, bg);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(6.0, 6.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    instance_icon(&mut child, inst, 36.0);
    child.vertical(|ui| {
        ui.add_space(1.0);
        ui.add(egui::Label::new(RichText::new(&inst.name).strong()).truncate().selectable(false));
        let status = if running {
            RichText::new("▶ gra działa").color(theme::GREEN).small()
        } else if busy {
            RichText::new("⏳ pracuję…").color(theme::YELLOW).small()
        } else {
            let text =
                if installed { inst.display_version() } else { format!("{} · do pobrania", inst.display_version()) };
            let t = RichText::new(text).small();
            match (selected, ui.visuals().dark_mode) {
                (true, true) => t.color(Color32::from_gray(225)),
                (true, false) => t.color(Color32::from_gray(50)),
                _ => t.weak(),
            }
        };
        ui.add(egui::Label::new(status).truncate().selectable(false));
    });
    // Interakcja rejestrowana na końcu – nad zawartością karty.
    let resp = ui.interact(rect, ui.id().with(("instance_card", &inst.dir)), Sense::click());
    resp.on_hover_text(format!(
        "{}\nCzas gry: {}\nPrawy przycisk: więcej opcji",
        inst.display_version(),
        instance::format_duration(inst.play_time_secs)
    ))
}

pub fn welcome(ui: &mut egui::Ui, app: &mut App) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new("⛏").size(64.0));
        ui.heading("Witaj w Rust MC Launcher!");
        ui.add_space(6.0);
        ui.label("1. Dodaj konto Microsoft (przycisk u góry po prawej).");
        ui.label("2. Utwórz profil: wybierz wersję i ewentualnie Fabric lub Quilt.");
        ui.label("3. Kliknij GRAJ – launcher sam pobierze grę i Javę.");
        ui.add_space(12.0);
        let can = app.manifest.is_some();
        if ui
            .add_enabled(
                can,
                egui::Button::new(RichText::new("+ Utwórz pierwszy profil").size(16.0))
                    .min_size(Vec2::new(220.0, 36.0)),
            )
            .clicked()
        {
            app.new_dialog = Some(super::dialogs::NewInstanceDialog::new(app));
        }
        if !can {
            ui.add_space(6.0);
            if app.manifest_loading() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Pobieranie listy wersji…");
                });
            } else if let Some(e) = &app.manifest_error {
                ui.colored_label(theme::RED, e);
            }
        }
    });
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
                ui.add(egui::TextEdit::singleline(&mut filter.text).hint_text("🔍 szukaj…").desired_width(150.0));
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
    ui.horizontal_wrapped(|ui| {
        for k in LoaderKind::ALL {
            let label = match k {
                LoaderKind::Vanilla => "Vanilla",
                k => k.label(),
            };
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
            ui.colored_label(theme::YELLOW, format!("{} nie obsługuje jeszcze wersji {game}", kind.label()));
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
                let r = egui::Frame::popup(ui.style())
                    .stroke(egui::Stroke::new(1.5_f32, color))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(color, RichText::new(icon).size(16.0));
                            ui.add(egui::Label::new(&t.text).wrap());
                        });
                    })
                    .response
                    .interact(Sense::click());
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

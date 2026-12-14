//! Zakładka „Przegląd”: baner z przyciskiem GRAJ i ustawienia profilu w kartach.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Vec2};
use mc_launcher::auth::AccountKind;
use mc_launcher::instance::{self, Instance};
use mc_launcher::loaders::LoaderKind;

use super::{style, theme, widgets, App, Confirm, Tab, ToastKind};

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some(inst) = app.current().cloned() else { return };
    let running_here = app.running_dir() == Some(inst.dir.as_path());
    let busy_here = app.busy_with(&inst.dir);
    let installed = app.paths.is_installed(&inst.version_id());
    let locked = running_here || busy_here;
    let mut save = false;

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        hero(ui, app, &inst, running_here, busy_here, installed);
        ui.add_space(14.0);

        let two = ui.available_width() > 720.0;
        if two {
            ui.columns(2, |cols| {
                let (l, r) = cols.split_at_mut(1);
                let (l, r) = (&mut l[0], &mut r[0]);
                version_card(l, app, &inst, locked, &mut save);
                l.add_space(12.0);
                window_card(l, app, &mut save);
                java_card(r, app, &mut save);
                r.add_space(12.0);
                server_card(r, app, &mut save);
            });
        } else {
            version_card(ui, app, &inst, locked, &mut save);
            ui.add_space(12.0);
            java_card(ui, app, &mut save);
            ui.add_space(12.0);
            window_card(ui, app, &mut save);
            ui.add_space(12.0);
            server_card(ui, app, &mut save);
        }
        ui.add_space(12.0);
        manage_card(ui, app, &inst, running_here, busy_here, installed, locked);
        ui.add_space(8.0);
    });
    if save {
        app.save_current();
    }
}

fn hero(ui: &mut egui::Ui, app: &mut App, inst: &Instance, running: bool, busy: bool, installed: bool) {
    let rect = style::banner(ui, style::seed_of(&inst.name), 214.0);
    let painter = ui.painter_at(rect);
    let left = rect.left() + 28.0;

    // Nazwa (lub pole zmiany nazwy)
    match &mut app.rename_buf {
        Some(buf) => {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(Pos2::new(left, rect.top() + 22.0), Vec2::new(380.0, 40.0))),
            );
            let r = child.add(egui::TextEdit::singleline(buf).font(theme::display(22.0)).desired_width(360.0));
            r.request_focus();
            let enter = child.input(|i| i.key_pressed(egui::Key::Enter));
            if enter || r.lost_focus() {
                let new = buf.trim().to_string();
                app.rename_buf = None;
                if !new.is_empty() {
                    if let Some(i) = app.current_mut() {
                        i.name = new;
                    }
                    app.save_current();
                }
            }
        }
        None => {
            let title = style::shadow_text(
                &painter,
                Pos2::new(left, rect.top() + 40.0),
                egui::Align2::LEFT_CENTER,
                &inst.name,
                theme::display(30.0),
                Color32::WHITE,
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                Pos2::new(title.right() + 10.0, title.top() + 4.0),
                Vec2::new(40.0, 30.0),
            )));
            if child
                .add(egui::Button::new(RichText::new("✏").color(Color32::WHITE)).fill(Color32::from_black_alpha(90)))
                .on_hover_text("Zmień nazwę")
                .clicked()
            {
                app.rename_buf = Some(inst.name.clone());
            }
        }
    }

    // Pigułki: wersja, loader, stan
    let mut pills = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::new(left, rect.top() + 66.0), Vec2::new(rect.width() - 56.0, 28.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let glass = Color32::from_black_alpha(130);
    style::pill(&mut pills, &format!("Minecraft {}", inst.version), Color32::WHITE, glass);
    if inst.loader != LoaderKind::Vanilla {
        let lv = if inst.loader_version.is_empty() { String::new() } else { format!(" {}", inst.loader_version) };
        style::pill(&mut pills, &format!("{}{lv}", inst.loader.label()), widgets::loader_color(inst.loader), glass);
    }
    if installed {
        style::pill(&mut pills, "✔ pobrane", theme::GREEN, glass);
    } else {
        style::pill(&mut pills, "⬇ do pobrania", theme::YELLOW, glass);
    }
    let played = if inst.last_played > 0 {
        format!("Czas gry: {} · ostatnio {}", instance::format_duration(inst.play_time_secs), ago(inst.last_played))
    } else {
        "Jeszcze nie grano na tym profilu".to_string()
    };
    style::shadow_text(
        &painter,
        Pos2::new(left, rect.top() + 110.0),
        egui::Align2::LEFT_CENTER,
        &played,
        egui::FontId::proportional(13.0),
        Color32::from_gray(225),
    );

    // Przycisk GRAJ + konto
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::new(left, rect.bottom() - 80.0), Vec2::new(rect.width() - 56.0, 62.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let size = Vec2::new(230.0, 58.0);
    if running {
        if style::play_button(&mut row, "ZATRZYMAJ", size, true, true)
            .on_hover_text("Wymusza zamknięcie gry (niezapisane zmiany przepadną)")
            .clicked()
        {
            if let Some(g) = &mut app.game {
                g.kill();
            }
        }
    } else {
        let blocked = if app.job.is_some() && !busy {
            Some("Trwa inne zadanie")
        } else if app.game.is_some() {
            Some("Działa już inna gra")
        } else {
            None
        };
        let guest = app.accounts.selected().is_none() && app.has_switcher(inst);
        let text = if busy { "CZEKAJ…" } else { "GRAJ" };
        let r = style::play_button(&mut row, text, size, blocked.is_none() && !busy, false);
        let r = match (blocked, app.accounts.selected()) {
            (Some(why), _) => r.on_hover_text(why),
            (None, Some(a)) => r.on_hover_text(format!(
                "Graj jako {}{}",
                a.username,
                if installed { "" } else { " (najpierw pobierze grę)" }
            )),
            (None, None) if guest => {
                r.on_hover_text("Start bez konta – zalogujesz się w grze (In-Game Account Switcher)")
            }
            (None, None) => r.on_hover_text("Dodaj konto, aby grać"),
        };
        if r.clicked() {
            app.start_job(true, false);
        }
    }
    row.add_space(16.0);
    row.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        match app.accounts.selected() {
            Some(a) => {
                ui.horizontal(|ui| {
                    widgets::avatar(ui, a.skin_url.as_deref(), &a.username, 22.0);
                    ui.label(RichText::new(&a.username).font(theme::semibold(14.0)).color(Color32::WHITE));
                });
                ui.label(
                    RichText::new(match a.kind {
                        AccountKind::Microsoft => "konto Microsoft",
                        AccountKind::Offline => "konto offline",
                    })
                    .small()
                    .color(Color32::from_gray(210)),
                );
            }
            None => {
                let guest = app.has_switcher(inst);
                let text = if guest { "Logowanie w grze (mod)" } else { "Dodaj konto, aby grać" };
                if ui.link(RichText::new(text).color(theme::ACCENT)).clicked() {
                    app.accounts_ui.open = true;
                }
                if guest {
                    ui.label(RichText::new("przycisk konta w menu gry").small().color(Color32::from_gray(210)));
                }
            }
        }
        if running && ui.link(RichText::new("Pokaż konsolę").color(Color32::from_gray(230))).clicked() {
            app.tab = Tab::Console;
        }
    });
}

fn version_card(ui: &mut egui::Ui, app: &mut App, inst: &Instance, locked: bool, save: &mut bool) {
    style::card(ui, |ui| {
        style::section(ui, "🎮", "Wersja i mod loader");
        ui.add_enabled_ui(!locked, |ui| {
            egui::Grid::new("ver_grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                ui.label("Minecraft");
                let mut version = inst.version.clone();
                let changed = match &app.manifest {
                    Some(m) => {
                        let m = m.clone();
                        widgets::version_picker(ui, "ov_version", &m, &mut version, &mut app.version_filter)
                    }
                    None => {
                        ui.label(&version);
                        false
                    }
                };
                ui.end_row();
                if changed {
                    if let Some(i) = app.current_mut() {
                        i.version = version.clone();
                        i.loader_version.clear();
                    }
                    *save = true;
                }

                ui.label("Loader");
                ui.vertical(|ui| {
                    let (mut kind, mut lv) = (inst.loader, inst.loader_version.clone());
                    if changed {
                        lv.clear();
                    }
                    if widgets::loader_picker(ui, app, "ov_loader", &version, &mut kind, &mut lv) {
                        if let Some(i) = app.current_mut() {
                            i.loader = kind;
                            i.loader_version = lv;
                        }
                        *save = true;
                    }
                });
                ui.end_row();
            });
        });
        let dim = theme::pal(ui).dim;
        let note = if locked {
            Some("Zablokowane, gdy gra działa lub trwa instalacja.")
        } else if inst.loader == LoaderKind::Vanilla {
            Some("Wybierz Fabric, Quilt, Forge lub NeoForge, aby instalować mody.")
        } else if inst.loader.uses_installer() && !app.paths.is_installed(&inst.version_id()) {
            Some("Pierwsze uruchomienie Forge/NeoForge trwa dłużej – launcher uruchamia ich instalator.")
        } else {
            None
        };
        if let Some(n) = note {
            ui.label(RichText::new(n).small().color(dim));
        }
    });
}

fn java_card(ui: &mut egui::Ui, app: &mut App, save: &mut bool) {
    let total_ram = app.total_ram_mb;
    style::card(ui, |ui| {
        style::section(ui, "☕", "Pamięć i Java");
        let dim = theme::pal(ui).dim;
        let Some(i) = app.current_mut() else { return };
        ui.horizontal(|ui| {
            let r = ui
                .add(egui::Slider::new(&mut i.max_ram_mb, 1024..=32768).step_by(512.0).suffix(" MB").logarithmic(true));
            *save |= r.drag_stopped() || (r.changed() && !r.dragged());
            ui.label(RichText::new(format!("≈ {:.1} GB", i.max_ram_mb as f32 / 1024.0)).color(dim));
        });
        if let Some(w) = mc_launcher::system::ram_warning(i.max_ram_mb, total_ram) {
            ui.label(RichText::new(format!("⚠ {w}")).small().color(theme::warn(ui)));
        }
        ui.add_space(4.0);
        ui.label(RichText::new("Java").color(dim));
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 80.0).max(120.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut i.java_path)
                    .hint_text(super::style::hint("automatycznie (od Mojanga)"))
                    .desired_width(w),
            );
            *save |= r.lost_focus();
            if ui.button("📂").on_hover_text("Wybierz java.exe / javaw.exe").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_title("Wybierz plik Javy").pick_file() {
                    i.java_path = p.display().to_string();
                    *save = true;
                }
            }
            if !i.java_path.is_empty() && ui.small_button("✖").on_hover_text("Wróć do automatycznej").clicked() {
                i.java_path.clear();
                *save = true;
            }
        });
        ui.label(RichText::new("Argumenty JVM").color(dim));
        let r = ui.add(
            egui::TextEdit::singleline(&mut i.jvm_args)
                .hint_text(super::style::hint("np. -XX:+UseG1GC"))
                .desired_width(f32::INFINITY),
        );
        *save |= r.lost_focus();
    });
}

fn window_card(ui: &mut egui::Ui, app: &mut App, save: &mut bool) {
    style::card(ui, |ui| {
        style::section(ui, "🖥", "Okno gry");
        let Some(i) = app.current_mut() else { return };
        ui.horizontal(|ui| {
            let mut custom = i.width > 0 && i.height > 0;
            if ui.checkbox(&mut custom, "Własna rozdzielczość").changed() {
                (i.width, i.height) = if custom { (1280, 720) } else { (0, 0) };
                *save = true;
            }
            if custom {
                *save |= ui.add(egui::DragValue::new(&mut i.width).range(320..=7680)).changed();
                ui.label("×");
                *save |= ui.add(egui::DragValue::new(&mut i.height).range(240..=4320)).changed();
            }
        });
        *save |= ui.checkbox(&mut i.fullscreen, "Pełny ekran").changed();
    });
}

fn server_card(ui: &mut egui::Ui, app: &mut App, save: &mut bool) {
    style::card(ui, |ui| {
        style::section(ui, "🌐", "Serwer");
        let dim = theme::pal(ui).dim;
        let Some(i) = app.current_mut() else { return };
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 40.0).max(120.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut i.join_server)
                    .hint_text(super::style::hint("np. play.example.pl"))
                    .desired_width(w),
            );
            *save |= r.lost_focus();
            if !i.join_server.is_empty() && ui.small_button("✖").on_hover_text("Wyczyść").clicked() {
                i.join_server.clear();
                *save = true;
            }
        });
        ui.label(RichText::new("Gra od razu połączy się z tym serwerem.").small().color(dim));
    });
}

fn manage_card(
    ui: &mut egui::Ui,
    app: &mut App,
    inst: &Instance,
    running: bool,
    busy: bool,
    installed: bool,
    locked: bool,
) {
    style::card(ui, |ui| {
        style::section(ui, "🛠", "Zarządzanie");
        ui.horizontal_wrapped(|ui| {
            if ui.button("📁 Folder gry").clicked() {
                app.open_path(&inst.game_dir());
            }
            if ui.button("🌍 Światy").clicked() {
                app.open_path(&inst.game_dir().join("saves"));
            }
            if ui.button("🖼 Zrzuty ekranu").clicked() {
                app.open_path(&inst.game_dir().join("screenshots"));
            }
            let can_job = app.job.is_none() && !running;
            if ui
                .add_enabled(can_job, egui::Button::new(if installed { "🔧 Napraw pliki" } else { "⬇ Pobierz teraz" }))
                .on_hover_text("Sprawdza i pobiera brakujące lub uszkodzone pliki")
                .clicked()
            {
                app.start_job(false, installed);
            }
            if let Some(official) = mc_launcher::instance::official_minecraft_dir() {
                if ui
                    .button("📥 Importuj z .minecraft")
                    .on_hover_text(format!(
                        "Skopiuj światy, paczki zasobów, shadery i ustawienia z oficjalnego launchera\n({})\nNiczego nie nadpisuje.",
                        official.display()
                    ))
                    .clicked()
                {
                    let i = inst.clone();
                    app.misc_tasks.push(super::task::Task::spawn(move || {
                        let s = mc_launcher::instance::import_game_data(&official, &i)?;
                        Ok(format!(
                            "Zaimportowano: {} świat(ów), {} paczek, {} plików ustawień",
                            s.worlds, s.packs, s.files
                        ))
                    }));
                }
            }
            if ui
                .button("📤 Eksportuj .mrpack")
                .on_hover_text("Zapisz profil jako modpack, który znajomi zaimportują jednym kliknięciem")
                .clicked()
            {
                let name = format!("{}.mrpack", mc_launcher::instance::sanitize(&inst.name));
                if let Some(dest) =
                    rfd::FileDialog::new().set_file_name(&name).add_filter("Modpack Modrinth", &["mrpack"]).save_file()
                {
                    let (net, i) = (app.net.clone(), inst.clone());
                    app.misc_tasks.push(super::task::Task::spawn(move || {
                        let s = mc_launcher::modpack::export_mrpack(&net, &i, &dest, true)?;
                        Ok(format!(
                            "Zapisano {} ({} plików z Modrinth, {} dołączonych)",
                            dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                            s.linked,
                            s.embedded
                        ))
                    }));
                }
            }
            if ui.add_enabled(!busy, egui::Button::new("📄 Duplikuj")).clicked() {
                match inst.duplicate(&app.paths) {
                    Ok(c) => {
                        let dir = c.dir.clone();
                        app.reload_instances();
                        app.select_dir(&dir);
                        app.toast(ToastKind::Success, "Utworzono kopię profilu");
                    }
                    Err(e) => app.toast(ToastKind::Error, format!("{e:#}")),
                }
            }
            if ui.add_enabled(!locked, style::danger("🗑 Usuń profil")).clicked() {
                app.confirm = Some(Confirm::DeleteInstance(inst.dir.clone()));
            }
        });
        ui.add_space(2.0);
        ui.label(RichText::new(inst.dir.display().to_string()).small().color(theme::pal(ui).dim));
    });
}

fn ago(ts: u64) -> String {
    let now = mc_launcher::auth::now();
    let d = now.saturating_sub(ts);
    match d {
        0..=59 => "przed chwilą".into(),
        60..=3599 => format!("{} min temu", d / 60),
        3600..=86_399 => format!("{} godz. temu", d / 3600),
        _ => format!("{} dni temu", d / 86_400),
    }
}

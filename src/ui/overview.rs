//! Zakładka „Przegląd”: przycisk Graj i ustawienia profilu.

use eframe::egui::{self, RichText, Vec2};
use mc_launcher::instance;
use mc_launcher::loaders::LoaderKind;

use super::{theme, widgets, App, Confirm, Tab, ToastKind};

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some(inst) = app.current().cloned() else { return };
    let running_here = app.running_dir() == Some(inst.dir.as_path());
    let busy_here = app.busy_with(&inst.dir);
    let installed = app.paths.is_installed(&inst.version_id());
    let total_ram = app.total_ram_mb;

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(4.0);
        // ------------------------------------------------ nagłówek
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                match &mut app.rename_buf {
                    Some(buf) => {
                        let r = ui.add(egui::TextEdit::singleline(buf).font(egui::TextStyle::Heading).desired_width(320.0));
                        r.request_focus();
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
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
                        ui.horizontal(|ui| {
                            ui.heading(RichText::new(&inst.name).size(24.0).strong());
                            if ui.small_button("✏").on_hover_text("Zmień nazwę").clicked() {
                                app.rename_buf = Some(inst.name.clone());
                            }
                        });
                    }
                }
                ui.label(RichText::new(inst.display_version()).size(15.0));
                ui.weak(format!(
                    "Czas gry: {}{}",
                    instance::format_duration(inst.play_time_secs),
                    if inst.last_played > 0 { format!(" · ostatnio: {}", ago(inst.last_played)) } else { String::new() }
                ));
            });
        });
        ui.add_space(12.0);

        // ------------------------------------------------ Graj
        ui.horizontal(|ui| {
            if running_here {
                let b = egui::Button::new(RichText::new("■  ZATRZYMAJ GRĘ").size(20.0).color(egui::Color32::WHITE))
                    .fill(theme::RED.gamma_multiply(0.8))
                    .min_size(Vec2::new(230.0, 52.0));
                if ui.add(b).on_hover_text("Wymusza zamknięcie gry (niezapisane zmiany przepadną)").clicked() {
                    if let Some(g) = &mut app.game {
                        g.kill();
                    }
                }
            } else {
                let account = app.accounts.selected().cloned();
                let reason = if app.job.is_some() {
                    Some("Trwa inne zadanie")
                } else if app.game.is_some() {
                    Some("Działa już inna gra")
                } else {
                    None // bez konta przycisk otworzy okno kont
                };
                let text = if busy_here { "⏳  PRZYGOTOWANIE…" } else { "▶  GRAJ" };
                let b = egui::Button::new(RichText::new(text).size(22.0).strong().color(egui::Color32::WHITE))
                    .fill(theme::GREEN_DARK)
                    .min_size(Vec2::new(230.0, 52.0));
                let r = ui.add_enabled(reason.is_none(), b);
                let r = match (&account, reason) {
                    (_, Some(why)) => r.on_disabled_hover_text(why),
                    (Some(a), None) => r.on_hover_text(format!(
                        "Graj jako {}{}",
                        a.username,
                        if installed { "" } else { " (najpierw pobierze grę)" }
                    )),
                    (None, None) => r.on_hover_text("Dodaj konto, aby grać"),
                };
                if r.clicked() {
                    app.start_job(true, false);
                }
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
                match app.accounts.selected() {
                    Some(a) => {
                        ui.horizontal(|ui| {
                            widgets::avatar(ui, a.skin_url.as_deref(), &a.username, 22.0);
                            ui.label(RichText::new(&a.username).strong());
                            ui.weak(match a.kind {
                                mc_launcher::auth::AccountKind::Microsoft => "(Microsoft)",
                                mc_launcher::auth::AccountKind::Offline => "(offline)",
                            });
                        });
                    }
                    None => {
                        if ui.link("Dodaj konto, aby grać").clicked() {
                            app.accounts_ui.open = true;
                        }
                    }
                }
                if installed {
                    ui.colored_label(theme::GREEN, "✔ Pliki gry pobrane");
                } else {
                    ui.colored_label(theme::YELLOW, "⬇ Gra zostanie pobrana przy pierwszym uruchomieniu");
                }
                if running_here && ui.link("Pokaż konsolę").clicked() {
                    app.tab = Tab::Console;
                }
            });
        });
        ui.add_space(16.0);

        let locked = running_here || busy_here;
        if locked {
            ui.weak("Ustawienia wersji są zablokowane, gdy gra działa lub trwa instalacja.");
        }
        let mut save = false;

        // ------------------------------------------------ wersja
        egui::CollapsingHeader::new(RichText::new("🎮 Wersja gry i mod loader").strong())
            .default_open(true)
            .show(ui, |ui| {
                ui.add_enabled_ui(!locked, |ui| {
                    egui::Grid::new("ver_grid").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                        ui.label("Wersja Minecrafta:");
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
                            save = true;
                        }

                        ui.label("Mod loader:");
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
                                save = true;
                            }
                        });
                        ui.end_row();
                    });
                });
                if inst.loader == LoaderKind::Vanilla {
                    ui.weak("Wybierz Fabric, Quilt, Forge lub NeoForge, aby instalować mody.");
                } else if inst.loader.uses_installer() && !installed {
                    ui.weak("Pierwsze uruchomienie Forge/NeoForge trwa dłużej – launcher uruchamia ich instalator.");
                }
            });

        // ------------------------------------------------ Java i pamięć
        egui::CollapsingHeader::new(RichText::new("☕ Java i pamięć").strong())
            .default_open(true)
            .show(ui, |ui| {
                let Some(i) = app.current_mut() else { return };
                egui::Grid::new("java_grid").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label("Pamięć RAM:");
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::Slider::new(&mut i.max_ram_mb, 1024..=32768).step_by(512.0).suffix(" MB").logarithmic(true));
                        save |= r.drag_stopped() || (r.changed() && !r.dragged());
                        ui.weak(format!("≈ {:.1} GB", i.max_ram_mb as f32 / 1024.0));
                    });
                    ui.end_row();
                    if let Some(w) = mc_launcher::system::ram_warning(i.max_ram_mb, total_ram) {
                        ui.label("");
                        ui.colored_label(theme::YELLOW, format!("⚠ {w}"));
                        ui.end_row();
                    }

                    ui.label("Java:");
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut i.java_path)
                                .hint_text("automatycznie (pobrana od Mojanga)")
                                .desired_width(300.0),
                        );
                        save |= r.lost_focus();
                        if ui.button("📂").on_hover_text("Wybierz java.exe / javaw.exe").clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_title("Wybierz plik Javy").pick_file() {
                                i.java_path = p.display().to_string();
                                save = true;
                            }
                        }
                        if !i.java_path.is_empty() && ui.small_button("✖").on_hover_text("Wróć do automatycznej").clicked() {
                            i.java_path.clear();
                            save = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Argumenty JVM:");
                    let r = ui.add(egui::TextEdit::singleline(&mut i.jvm_args).hint_text("np. -XX:+UseG1GC").desired_width(300.0));
                    save |= r.lost_focus();
                    ui.end_row();
                });
            });

        // ------------------------------------------------ okno gry
        egui::CollapsingHeader::new(RichText::new("🖥 Okno gry").strong())
            .default_open(false)
            .show(ui, |ui| {
                let Some(i) = app.current_mut() else { return };
                ui.horizontal(|ui| {
                    let mut custom = i.width > 0 && i.height > 0;
                    if ui.checkbox(&mut custom, "Własna rozdzielczość").changed() {
                        if custom {
                            i.width = 1280;
                            i.height = 720;
                        } else {
                            i.width = 0;
                            i.height = 0;
                        }
                        save = true;
                    }
                    if custom {
                        save |= ui.add(egui::DragValue::new(&mut i.width).range(320..=7680).suffix(" px")).changed();
                        ui.label("×");
                        save |= ui.add(egui::DragValue::new(&mut i.height).range(240..=4320).suffix(" px")).changed();
                    }
                });
                save |= ui.checkbox(&mut i.fullscreen, "Pełny ekran").changed();
            });

        // ------------------------------------------------ serwer
        egui::CollapsingHeader::new(RichText::new("🌐 Serwer").strong())
            .default_open(!inst.join_server.is_empty())
            .show(ui, |ui| {
                let Some(i) = app.current_mut() else { return };
                ui.horizontal(|ui| {
                    ui.label("Dołącz po starcie do:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut i.join_server)
                            .hint_text("np. play.example.pl albo 1.2.3.4:25566")
                            .desired_width(260.0),
                    );
                    save |= r.lost_focus();
                    if !i.join_server.is_empty() && ui.small_button("✖").on_hover_text("Wyczyść").clicked() {
                        i.join_server.clear();
                        save = true;
                    }
                });
                ui.weak("Gra od razu połączy się z tym serwerem zamiast otwierać menu główne.");
            });

        // ------------------------------------------------ zarządzanie
        egui::CollapsingHeader::new(RichText::new("🛠 Zarządzanie").strong())
            .default_open(true)
            .show(ui, |ui| {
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
                    let can_job = app.job.is_none() && !running_here;
                    if ui
                        .add_enabled(can_job, egui::Button::new(if installed { "🔧 Napraw pliki gry" } else { "⬇ Pobierz teraz" }))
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
                        if let Some(dest) = rfd::FileDialog::new().set_file_name(&name).add_filter("Modpack Modrinth", &["mrpack"]).save_file() {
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
                    if ui.add_enabled(!busy_here, egui::Button::new("📄 Duplikuj")).clicked() {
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
                    if ui
                        .add_enabled(!locked, egui::Button::new(RichText::new("🗑 Usuń profil").color(theme::RED)))
                        .clicked()
                    {
                        app.confirm = Some(Confirm::DeleteInstance(inst.dir.clone()));
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new(inst.dir.display().to_string()).small().weak());
            });
        if save {
            app.save_current();
        }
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

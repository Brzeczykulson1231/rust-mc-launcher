//! Okna dialogowe: nowy profil, ustawienia, potwierdzenia, crash.

use eframe::egui::{self, RichText};
use mc_launcher::instance::{self, NewInstance};
use mc_launcher::loaders::LoaderKind;
use mc_launcher::settings::BUILTIN_CLIENT_ID;

use super::{theme, widgets, App, Confirm, Tab, ToastKind, VersionFilter};

pub struct NewInstanceDialog {
    name: String,
    name_touched: bool,
    version: String,
    filter: VersionFilter,
    loader: LoaderKind,
    loader_version: String,
    ram: u32,
}

impl NewInstanceDialog {
    pub fn new(app: &App) -> Self {
        let version = app.manifest.as_ref().map(|m| m.latest.release.clone()).unwrap_or_default();
        Self {
            name: format!("Minecraft {version}"),
            name_touched: false,
            version,
            filter: VersionFilter::default(),
            loader: LoaderKind::Vanilla,
            loader_version: String::new(),
            ram: app.settings.default_ram_mb,
        }
    }

    fn auto_name(&self) -> String {
        match self.loader {
            LoaderKind::Vanilla => format!("Minecraft {}", self.version),
            k => format!("{} {}", k.label(), self.version),
        }
    }
}

pub fn new_instance(ctx: &egui::Context, app: &mut App) {
    let Some(mut d) = app.new_dialog.take() else { return };
    let mut open = true;
    let mut create = false;
    let mut cancel = false;
    egui::Window::new("Nowy profil")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(440.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            egui::Grid::new("new_grid").num_columns(2).spacing([14.0, 12.0]).show(ui, |ui| {
                ui.label("Nazwa:");
                if ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(260.0)).changed() {
                    d.name_touched = true;
                }
                ui.end_row();

                ui.label("Wersja:");
                let changed = match &app.manifest {
                    Some(m) => {
                        let m = m.clone();
                        widgets::version_picker(ui, "new_version", &m, &mut d.version, &mut d.filter)
                    }
                    None => false,
                };
                if changed {
                    d.loader_version.clear();
                }
                ui.end_row();

                ui.label("Mod loader:");
                ui.vertical(|ui| {
                    let game = d.version.clone();
                    widgets::loader_picker(ui, app, "new_loader", &game, &mut d.loader, &mut d.loader_version);
                });
                ui.end_row();

                ui.label("Pamięć RAM:");
                ui.add(egui::Slider::new(&mut d.ram, 1024..=32768).step_by(512.0).suffix(" MB").logarithmic(true));
                ui.end_row();
            });
            if !d.name_touched {
                d.name = d.auto_name();
            }
            ui.add_space(6.0);
            if d.loader != LoaderKind::Vanilla {
                ui.weak("Z Fabric/Quilt możesz instalować mody w zakładce „Mody i zasoby”.");
            }
            ui.add_space(6.0);
            let loader_ready = d.loader == LoaderKind::Vanilla || !d.loader_version.is_empty();
            let ok = !d.name.trim().is_empty() && !d.version.is_empty() && loader_ready;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(ok, egui::Button::new(RichText::new("Utwórz profil").strong()).fill(theme::GREEN_DARK))
                    .clicked()
                {
                    create = true;
                }
                if ui.button("Anuluj").clicked() {
                    cancel = true;
                }
            });
        });
    if cancel {
        open = false;
    }
    if create {
        match instance::create(&app.paths, NewInstance {
            name: &d.name,
            version: &d.version,
            loader: d.loader,
            loader_version: &d.loader_version,
            max_ram_mb: d.ram,
        }) {
            Ok(inst) => {
                let dir = inst.dir.clone();
                app.reload_instances();
                app.select_dir(&dir);
                app.tab = Tab::Overview;
                app.content.invalidate();
                app.toast(ToastKind::Success, format!("Utworzono profil „{}”", inst.name));
            }
            Err(e) => {
                app.toast(ToastKind::Error, format!("{e:#}"));
                app.new_dialog = Some(d);
            }
        }
    } else if open {
        app.new_dialog = Some(d);
    }
}

pub fn settings(ctx: &egui::Context, app: &mut App) {
    if !app.settings_open {
        return;
    }
    let mut open = true;
    let before = app.settings.clone();
    egui::Window::new("Ustawienia")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(480.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let s = &mut app.settings;
            ui.label(RichText::new("Wygląd").strong());
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.dark_theme, true, "🌙 Ciemny");
                ui.selectable_value(&mut s.dark_theme, false, "☀ Jasny");
            });
            ui.horizontal(|ui| {
                ui.label("Skala interfejsu:");
                ui.add(egui::Slider::new(&mut s.ui_scale, 0.75..=2.0).step_by(0.05));
            });
            ui.separator();

            ui.label(RichText::new("Gra").strong());
            ui.horizontal(|ui| {
                ui.label("Domyślny RAM nowych profili:");
                ui.add(egui::Slider::new(&mut s.default_ram_mb, 1024..=32768).step_by(512.0).suffix(" MB").logarithmic(true));
            });
            ui.checkbox(&mut s.open_console_on_launch, "Pokazuj konsolę po uruchomieniu gry");
            ui.checkbox(&mut s.close_on_launch, "Minimalizuj launcher, gdy gra działa");
            ui.separator();

            ui.label(RichText::new("Logowanie Microsoft").strong());
            ui.horizontal(|ui| {
                ui.label("Client ID (Azure):");
                ui.add(egui::TextEdit::singleline(&mut s.msa_client_id).desired_width(300.0).hint_text(
                    if BUILTIN_CLIENT_ID.is_some_and(|c| !c.is_empty()) { "wbudowany" } else { "wklej Client ID" },
                ));
            });
            ui.weak("Jak go zdobyć – zobacz README (sekcja „Logowanie Microsoft”).");
            ui.separator();

            ui.label(RichText::new("Pliki").strong());
            ui.horizontal(|ui| {
                ui.label(RichText::new(app.paths.root.display().to_string()).small().monospace());
                if ui.small_button("📁 Otwórz").clicked() {
                    let root = app.paths.root.clone();
                    app.open_path(&root);
                }
            });
            ui.horizontal(|ui| {
                if ui.button("🔄 Odśwież listę wersji").clicked() {
                    app.refresh_manifest();
                    app.loader_cache.clear();
                }
            });
        });
    if app.settings != before {
        if app.settings.dark_theme != before.dark_theme || app.settings.ui_scale != before.ui_scale {
            super::theme::apply(ctx, &app.settings);
        }
        let _ = app.settings.save(&app.paths);
    }
    if !open {
        app.settings_open = false;
    }
}

pub fn confirm(ctx: &egui::Context, app: &mut App) {
    let Some(c) = &app.confirm else { return };
    let (title, text) = match c {
        Confirm::DeleteInstance(dir) => {
            let name = app.instances.iter().find(|i| &i.dir == dir).map(|i| i.name.clone()).unwrap_or_default();
            ("Usunąć profil?", format!("Profil „{name}” zostanie usunięty razem ze światami, modami i ustawieniami.\nPobrane pliki gry zostaną (są wspólne)."))
        }
        Confirm::DeleteContent(_, name) => ("Usunąć plik?", format!("„{name}” zostanie usunięty z dysku.")),
        Confirm::RemoveAccount(_, name) => ("Usunąć konto?", format!("Konto {name} zostanie usunięte z launchera.")),
    };
    let mut decision = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Usuń").color(theme::RED).strong()).clicked() {
                    decision = Some(true);
                }
                if ui.button("Anuluj").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    decision = Some(false);
                }
            });
        });
    let Some(yes) = decision else { return };
    let c = app.confirm.take().unwrap();
    if !yes {
        return;
    }
    match c {
        Confirm::DeleteInstance(dir) => {
            if let Some(idx) = app.instances.iter().position(|i| i.dir == dir) {
                let inst = app.instances.remove(idx);
                match inst.delete() {
                    Ok(()) => app.toast(ToastKind::Info, format!("Usunięto profil „{}”", inst.name)),
                    Err(e) => app.toast(ToastKind::Error, format!("Błąd usuwania: {e:#}")),
                }
                app.selected = if app.instances.is_empty() { None } else { Some(idx.min(app.instances.len() - 1)) };
                app.content.invalidate();
            }
        }
        Confirm::DeleteContent(path, name) => {
            let r = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            match r {
                Ok(()) => app.toast(ToastKind::Info, format!("Usunięto „{name}”")),
                Err(e) => app.toast(ToastKind::Error, format!("{e}")),
            }
            app.content.invalidate();
        }
        Confirm::RemoveAccount(uuid, name) => {
            app.accounts.remove(&uuid);
            let _ = app.accounts.save(&app.paths);
            app.toast(ToastKind::Info, format!("Usunięto konto {name}"));
        }
    }
}

pub fn crash(ctx: &egui::Context, app: &mut App) {
    let Some(c) = &app.crash else { return };
    let mut close = false;
    let mut open_report = None;
    let mut console = false;
    egui::Window::new("Gra zakończyła się błędem")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!(
                "„{}” zamknął się z kodem {}.",
                c.instance,
                c.code.map(|x| x.to_string()).unwrap_or_else(|| "?".into())
            ));
            if let Some(h) = c.hint {
                ui.add_space(4.0);
                ui.colored_label(theme::YELLOW, format!("💡 {h}"));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("📜 Pokaż konsolę").clicked() {
                    console = true;
                    close = true;
                }
                if let Some(r) = &c.report {
                    if ui.button("📄 Raport crasha").clicked() {
                        open_report = Some(r.clone());
                    }
                }
                if ui.button("Zamknij").clicked() {
                    close = true;
                }
            });
        });
    if let Some(r) = open_report {
        let _ = widgets::open_in_system(&r.display().to_string());
    }
    if console {
        app.tab = Tab::Console;
    }
    if close {
        app.crash = None;
    }
}

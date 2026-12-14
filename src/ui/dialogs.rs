//! Okna dialogowe: nowy profil, ustawienia, potwierdzenia, crash.

use std::path::PathBuf;

use eframe::egui::{self, RichText, Vec2};
use mc_launcher::instance::{self, NewInstance};
use mc_launcher::loaders::LoaderKind;
use mc_launcher::modrinth::{self, SearchResponse, SortBy};
use mc_launcher::settings::{BUILTIN_CLIENT_ID, BUILTIN_DISCORD_APP_ID};

use super::task::Task;
use super::{style, theme, widgets, App, Confirm, Tab, ToastKind, VersionFilter};

pub enum PackSource {
    Modrinth { project_id: String, title: String },
    File(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NewMode {
    Custom,
    Modpack,
    File,
}

pub struct NewInstanceDialog {
    mode: NewMode,
    pack_query: String,
    pack_results: Option<SearchResponse>,
    pack_task: Option<Task<SearchResponse>>,
    pack_error: Option<String>,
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
            mode: NewMode::Custom,
            pack_query: String::new(),
            pack_results: None,
            pack_task: None,
            pack_error: None,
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
    let mut pack: Option<PackSource> = None;
    if let Some(t) = &mut d.pack_task {
        if let Some(r) = t.poll() {
            d.pack_task = None;
            match r {
                Ok(res) => {
                    d.pack_results = Some(res);
                    d.pack_error = None;
                }
                Err(e) => d.pack_error = Some(e),
            }
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    egui::Window::new("Nowy profil")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(520.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let modes = vec![
                (NewMode::Custom, "🎮 Własny profil".to_string()),
                (NewMode::Modpack, "📦 Modpack z Modrinth".to_string()),
                (NewMode::File, "📂 Z pliku .mrpack".to_string()),
            ];
            style::segmented(ui, &mut d.mode, &modes);
            ui.add_space(10.0);
            match d.mode {
                NewMode::Custom => custom_form(ui, app, &mut d, &mut create, &mut cancel),
                NewMode::Modpack => modpack_search(ui, app, &mut d, &mut pack),
                NewMode::File => {
                    ui.label("Zaimportuj modpack z pliku .mrpack (format Modrinth).");
                    ui.weak("Obsługiwane są modpacki na Fabric, Quilt, Forge i NeoForge.");
                    ui.add_space(8.0);
                    if ui.add(egui::Button::new("📂 Wybierz plik .mrpack…").min_size(Vec2::new(220.0, 32.0))).clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Modpack Modrinth", &["mrpack"]).pick_file()
                        {
                            pack = Some(PackSource::File(p));
                        }
                    }
                }
            }
        });
    if let Some(p) = pack {
        app.start_modpack_job(p);
        return; // zamyka okno
    }
    if cancel {
        open = false;
    }
    if create {
        match instance::create(
            &app.paths,
            NewInstance {
                name: &d.name,
                version: &d.version,
                loader: d.loader,
                loader_version: &d.loader_version,
                max_ram_mb: d.ram,
            },
        ) {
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

fn custom_form(ui: &mut egui::Ui, app: &mut App, d: &mut NewInstanceDialog, create: &mut bool, cancel: &mut bool) {
    // Podgląd banera nowego profilu (zmienia się razem z nazwą)
    let rect = style::banner(ui, style::seed_of(d.name.trim()), 86.0);
    style::shadow_text(
        &ui.painter_at(rect),
        egui::pos2(rect.left() + 18.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if d.name.trim().is_empty() { "Nowy profil" } else { d.name.trim() },
        theme::display(22.0),
        egui::Color32::WHITE,
    );
    ui.add_space(10.0);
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
        ui.weak("Z mod loaderem możesz instalować mody w zakładce „Mody i zasoby”.");
    }
    ui.add_space(6.0);
    let loader_ready = d.loader == LoaderKind::Vanilla || !d.loader_version.is_empty();
    let ok = !d.name.trim().is_empty() && !d.version.is_empty() && loader_ready;
    ui.horizontal(|ui| {
        if ui.add_enabled(ok, style::primary("Utwórz profil").min_size(Vec2::new(140.0, 32.0))).clicked() {
            *create = true;
        }
        if ui.button("Anuluj").clicked() {
            *cancel = true;
        }
    });
}

fn modpack_search(ui: &mut egui::Ui, app: &mut App, d: &mut NewInstanceDialog, pack: &mut Option<PackSource>) {
    let start = |d: &mut NewInstanceDialog, app: &App| {
        let (net, q) = (app.net.clone(), d.pack_query.clone());
        d.pack_task = Some(Task::spawn(move || modrinth::search_modpacks(&net, &q, SortBy::Relevance, 0)));
    };
    if d.pack_results.is_none() && d.pack_task.is_none() && d.pack_error.is_none() {
        start(d, app);
    }
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut d.pack_query)
                .hint_text(super::style::hint("Szukaj modpacków…"))
                .desired_width(300.0),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("🔍 Szukaj").clicked() || enter {
            start(d, app);
        }
        if d.pack_task.is_some() {
            ui.spinner();
        }
    });
    if let Some(e) = &d.pack_error {
        ui.colored_label(theme::RED, e);
    }
    ui.add_space(4.0);
    let busy = app.job.is_some();
    egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
        let Some(res) = &d.pack_results else { return };
        if res.hits.is_empty() {
            ui.weak("Nic nie znaleziono.");
        }
        for h in &res.hits {
            ui.horizontal(|ui| {
                match &h.icon_url {
                    Some(url) if !url.is_empty() => {
                        ui.add(
                            egui::Image::from_uri(url.clone()).fit_to_exact_size(Vec2::splat(40.0)).corner_radius(6),
                        );
                    }
                    _ => {
                        ui.label(RichText::new("📦").size(28.0));
                    }
                }
                ui.vertical(|ui| {
                    ui.set_max_width(330.0);
                    ui.label(RichText::new(&h.title).font(theme::semibold(14.5)));
                    ui.add(egui::Label::new(RichText::new(&h.description).small()).wrap());
                    ui.weak(format!("⬇ {}", modrinth::format_downloads(h.downloads)));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, style::primary("⬇ Zainstaluj"))
                        .on_disabled_hover_text("Trwa inne zadanie")
                        .clicked()
                    {
                        *pack = Some(PackSource::Modrinth { project_id: h.project_id.clone(), title: h.title.clone() });
                    }
                });
            });
            ui.separator();
        }
    });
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
            ui.label(RichText::new("Wygląd").font(theme::semibold(14.5)));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.dark_theme, true, "🌙 Ciemny");
                ui.selectable_value(&mut s.dark_theme, false, "☀ Jasny");
            });
            ui.horizontal(|ui| {
                ui.label("Skala interfejsu:");
                ui.add(egui::Slider::new(&mut s.ui_scale, 0.75..=2.0).step_by(0.05));
            });
            ui.separator();

            ui.label(RichText::new("Gra").font(theme::semibold(14.5)));
            ui.horizontal(|ui| {
                ui.label("Domyślny RAM nowych profili:");
                ui.add(
                    egui::Slider::new(&mut s.default_ram_mb, 1024..=32768)
                        .step_by(512.0)
                        .suffix(" MB")
                        .logarithmic(true),
                );
            });
            ui.checkbox(&mut s.open_console_on_launch, "Pokazuj konsolę po uruchomieniu gry");
            ui.checkbox(&mut s.close_on_launch, "Minimalizuj launcher, gdy gra działa");
            ui.separator();

            ui.label(RichText::new("W grze").font(theme::semibold(14.5)));
            let versions = mc_launcher::badge::game_versions().join(", ");
            let versions = if versions.is_empty() { "brak w tej kompilacji".to_string() } else { versions };
            ui.checkbox(&mut s.burg_badge, "Burger przy nicku w grze (mod Burg Badge)").on_hover_text(format!(
                "Launcher dodaje mod do profili Fabric w wersjach: {versions} (razem z Fabric API).\n\
                 Burger widać przy twoim nicku w tabeli Tab; przy innych graczach Burg Client – po uruchomieniu serwera Burg."
            ));
            ui.weak(format!("Obsługiwane profile: Fabric {versions}"));
            ui.horizontal(|ui| {
                ui.label("Serwer Burg:");
                let builtin = mc_launcher::settings::BUILTIN_BADGE_API;
                let hint = if builtin.is_empty() { "brak – burgery tylko przy twoim nicku" } else { builtin };
                ui.add(
                    egui::TextEdit::singleline(&mut s.badge_api)
                        .desired_width(260.0)
                        .hint_text(super::style::hint(hint)),
                )
                .on_hover_text("Adres serwera, który wie, kto gra na Burg Client. Zostaw puste, żeby użyć wbudowanego.");
            });
            ui.separator();

            ui.label(RichText::new("Discord").font(theme::semibold(14.5)));
            ui.checkbox(&mut s.discord_rpc, "Pokazuj na Discordzie, że grasz w Burg Client");
            ui.horizontal(|ui| {
                ui.label("Application ID:");
                ui.add(egui::TextEdit::singleline(&mut s.discord_app_id).desired_width(220.0).hint_text(
                    if BUILTIN_DISCORD_APP_ID.is_some_and(|c| !c.is_empty()) {
                        "wbudowane"
                    } else {
                        "wklej Application ID"
                    },
                ));
            });
            if s.discord_rpc {
                if s.discord_app_id().is_empty() {
                    ui.label(
                        RichText::new("Wpisz Application ID – instrukcja w README (sekcja „Discord”).")
                            .small()
                            .color(theme::warn(ui)),
                    );
                } else if app.discord.connected() {
                    ui.label(RichText::new("✔ Połączono z Discordem").small().color(theme::GREEN));
                } else {
                    ui.label(
                        RichText::new("Discord nie jest uruchomiony – status pojawi się, gdy go włączysz.")
                            .small()
                            .weak(),
                    );
                }
            }
            ui.separator();

            ui.label(RichText::new("Logowanie Microsoft").font(theme::semibold(14.5)));
            ui.horizontal(|ui| {
                ui.label("Client ID (Azure):");
                ui.add(egui::TextEdit::singleline(&mut s.msa_client_id).desired_width(300.0).hint_text(
                    if BUILTIN_CLIENT_ID.is_some_and(|c| !c.is_empty()) { "wbudowany" } else { "wklej Client ID" },
                ));
            });
            ui.weak("Jak go zdobyć – zobacz README (sekcja „Logowanie Microsoft”).");
            ui.separator();

            ui.label(RichText::new("Pliki").font(theme::semibold(14.5)));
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
        if app.settings.discord_rpc != before.discord_rpc || app.settings.discord_app_id != before.discord_app_id {
            app.discord.configure(&app.settings.discord_app_id(), app.settings.discord_rpc);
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
    egui::Window::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(
        ctx,
        |ui| {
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
        },
    );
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
                ui.colored_label(theme::warn(ui), format!("💡 {h}"));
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

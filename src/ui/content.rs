//! Zakładka „Mody i zasoby”: zainstalowane pliki + przeglądarka Modrinth.

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, RichText, Vec2};
use mc_launcher::loaders::LoaderKind;
use mc_launcher::modrinth::{self, InstallResult, SearchQuery, SearchResponse, SortBy, Update};
use mc_launcher::mods::{self, ContentKind, LocalFile};

use super::task::{take_done, Task};
use super::{style, theme, App, Confirm, ToastKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Installed,
    Browse,
}

pub struct ContentState {
    pub kind: ContentKind,
    pub mode: Mode,
    local: Vec<LocalFile>,
    local_key: Option<(PathBuf, ContentKind)>,
    filter: String,
    search_text: String,
    sort: SortBy,
    offset: u64,
    results: Option<SearchResponse>,
    results_key: Option<String>,
    search_task: Option<Task<SearchResponse>>,
    search_error: Option<String>,
    installing: HashSet<String>,
    install_tasks: Vec<(String, String, PathBuf, Task<InstallResult>)>,
    installed_projects: HashSet<String>,
    updates: Option<Vec<Update>>,
    update_task: Option<Task<Vec<Update>>>,
    apply_task: Option<Task<usize>>,
}

impl Default for ContentState {
    fn default() -> Self {
        Self {
            kind: ContentKind::Mod,
            mode: Mode::Installed,
            local: vec![],
            local_key: None,
            filter: String::new(),
            search_text: String::new(),
            sort: SortBy::Relevance,
            offset: 0,
            results: None,
            results_key: None,
            search_task: None,
            search_error: None,
            installing: HashSet::new(),
            install_tasks: vec![],
            installed_projects: HashSet::new(),
            updates: None,
            update_task: None,
            apply_task: None,
        }
    }
}

impl ContentState {
    /// Wymusza ponowne wczytanie listy plików.
    pub fn invalidate(&mut self) {
        self.local_key = None;
    }
}

pub fn pending(app: &App) -> bool {
    let c = &app.content;
    c.search_task.is_some() || !c.install_tasks.is_empty() || c.update_task.is_some() || c.apply_task.is_some()
}

pub fn poll(app: &mut App) {
    if let Some(r) = take_done(&mut app.content.search_task) {
        match r {
            Ok(res) => {
                app.content.results = Some(res);
                app.content.search_error = None;
            }
            Err(e) => app.content.search_error = Some(e),
        }
    }
    let mut finished = vec![];
    app.content.install_tasks.retain_mut(|(pid, title, dir, t)| match t.poll() {
        Some(r) => {
            finished.push((pid.clone(), title.clone(), dir.clone(), r));
            false
        }
        None => true,
    });
    for (pid, title, _dir, r) in finished {
        app.content.installing.remove(&pid);
        match r {
            Ok(res) => {
                app.content.installed_projects.insert(pid);
                let extra = res.installed.len().saturating_sub(1);
                let msg = if extra > 0 {
                    format!("Zainstalowano „{title}” + {extra} wymagan{}", if extra == 1 { "y mod" } else { "e mody" })
                } else {
                    format!("Zainstalowano „{title}”")
                };
                app.toast(ToastKind::Success, msg);
                for s in res.skipped {
                    app.toast(ToastKind::Info, format!("Pominięto zależność: {s}"));
                }
            }
            Err(e) => app.toast(ToastKind::Error, format!("„{title}”: {e}")),
        }
        app.content.invalidate();
    }
    if let Some(r) = take_done(&mut app.content.update_task) {
        match r {
            Ok(u) => {
                if u.is_empty() {
                    app.toast(ToastKind::Success, "Wszystkie mody są aktualne");
                }
                app.content.updates = Some(u);
            }
            Err(e) => app.toast(ToastKind::Error, e),
        }
    }
    if let Some(r) = take_done(&mut app.content.apply_task) {
        match r {
            Ok(n) => app.toast(ToastKind::Success, format!("Zaktualizowano {n} mod(ów)")),
            Err(e) => app.toast(ToastKind::Error, e),
        }
        app.content.updates = None;
        app.content.invalidate();
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some(inst) = app.current().cloned() else { return };
    let game_dir = inst.game_dir();

    // Odśwież listę lokalnych plików przy zmianie profilu/rodzaju.
    let key = (inst.dir.clone(), app.content.kind);
    if app.content.local_key.as_ref() != Some(&key) {
        app.content.local = mods::list(&game_dir, app.content.kind);
        app.content.installed_projects = modrinth::InstalledIndex::load(&game_dir).installed_projects(&game_dir);
        app.content.local_key = Some(key);
        app.content.updates = None;
    }

    ui.horizontal(|ui| {
        let kinds: Vec<(ContentKind, String)> = ContentKind::ALL.iter().map(|k| (*k, k.label().to_string())).collect();
        let mut kind = app.content.kind;
        if style::segmented(ui, &mut kind, &kinds) && kind != app.content.kind {
            app.content.kind = kind;
            app.content.invalidate();
            app.content.results = None;
            app.content.offset = 0;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let modes = vec![
                (Mode::Browse, "🔍 Pobierz z Modrinth".to_string()),
                (Mode::Installed, format!("Zainstalowane ({})", app.content.local.len())),
            ];
            style::segmented(ui, &mut app.content.mode, &modes);
        });
    });
    ui.add_space(10.0);

    if app.content.kind == ContentKind::Mod && !inst.loader.supports_mods() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Ten profil to czysty Minecraft (Vanilla).").size(16.0));
            ui.label("Aby instalować mody, zmień mod loader (Fabric, Quilt, Forge, NeoForge) w zakładce Przegląd.");
            ui.add_space(8.0);
            if ui.button("Przejdź do ustawień wersji").clicked() {
                app.tab = super::Tab::Overview;
            }
        });
        return;
    }

    match app.content.mode {
        Mode::Installed => installed(ui, app, &inst),
        Mode::Browse => browse(ui, app, &inst),
    }
}

fn installed(ui: &mut egui::Ui, app: &mut App, inst: &mc_launcher::instance::Instance) {
    let game_dir = inst.game_dir();
    let kind = app.content.kind;
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.content.filter)
                .hint_text(super::style::hint("🔍 filtruj…"))
                .desired_width(160.0),
        );
        if ui.button("➕ Dodaj z pliku…").clicked() {
            let ext = if kind == ContentKind::Mod { "jar" } else { "zip" };
            if let Some(files) = rfd::FileDialog::new().add_filter(kind.label(), &[ext]).pick_files() {
                match mods::import_files(&game_dir, kind, &files) {
                    Ok(n) => app.toast(ToastKind::Success, format!("Dodano {n} plik(ów)")),
                    Err(e) => app.toast(ToastKind::Error, format!("{e:#}")),
                }
                app.content.invalidate();
            }
        }
        if ui.button("📁 Folder").clicked() {
            app.open_path(&game_dir.join(kind.folder()));
        }
        if ui.button("🔄 Odśwież").clicked() {
            app.content.invalidate();
        }
        if kind == ContentKind::Mod {
            let busy = app.content.update_task.is_some() || app.content.apply_task.is_some();
            if ui
                .add_enabled(!busy && !app.content.local.is_empty(), egui::Button::new("⬆ Sprawdź aktualizacje"))
                .clicked()
            {
                let (net, dir, gv) = (app.net.clone(), game_dir.clone(), inst.version.clone());
                let loaders = inst.loader.modrinth_loaders();
                app.content.update_task = Some(Task::spawn(move || modrinth::check_updates(&net, &dir, &gv, loaders)));
            }
            if busy {
                ui.spinner();
            }
        }
    });

    if let Some(ups) = app.content.updates.clone() {
        if !ups.is_empty() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(theme::warn(ui), format!("Dostępne aktualizacje: {}", ups.len()));
                    if ui
                        .add_enabled(app.content.apply_task.is_none(), egui::Button::new("Aktualizuj wszystkie"))
                        .clicked()
                    {
                        let (net, dir) = (app.net.clone(), game_dir.clone());
                        app.content.apply_task = Some(Task::spawn(move || {
                            for u in &ups {
                                modrinth::apply_update(&net, &dir, u)?;
                            }
                            Ok(ups.len())
                        }));
                    }
                });
                for u in app.content.updates.as_ref().unwrap() {
                    ui.label(format!(
                        "• {}  {} -> {}",
                        u.local.name,
                        u.local.version.clone().unwrap_or_default(),
                        u.new_version.version_number
                    ));
                }
            });
        }
    }
    ui.add_space(4.0);

    if app.content.local.is_empty() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(format!("Brak plików w folderze „{}”.", kind.folder()));
            ui.weak("Pobierz coś z Modrinth albo przeciągnij pliki na okno launchera.");
            if ui.button("🔍 Przeglądaj Modrinth").clicked() {
                app.content.mode = Mode::Browse;
            }
        });
        return;
    }

    let filter = app.content.filter.to_lowercase();
    let mut toggle: Option<(LocalFile, bool)> = None;
    let mut delete: Option<LocalFile> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let visible = app.content.local.iter().filter(|f| {
            filter.is_empty() || f.name.to_lowercase().contains(&filter) || f.file_name.to_lowercase().contains(&filter)
        });
        for (n, f) in visible.enumerate() {
            let fill = if n % 2 == 0 { ui.visuals().faint_bg_color } else { egui::Color32::TRANSPARENT };
            egui::Frame::new().fill(fill).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let mut on = f.enabled;
                    if ui.checkbox(&mut on, "").on_hover_text(if on { "Wyłącz" } else { "Włącz" }).changed() {
                        toggle = Some((f.clone(), on));
                    }
                    ui.vertical(|ui| {
                        let mut title = RichText::new(&f.name).font(theme::semibold(14.5));
                        if !f.enabled {
                            title = title.strikethrough().weak();
                        }
                        let r = ui.add(egui::Label::new(title).truncate());
                        if let Some(d) = &f.description {
                            r.on_hover_text(d);
                        }
                        ui.add(egui::Label::new(RichText::new(&f.file_name).small().weak()).truncate());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("🗑").on_hover_text("Usuń").clicked() {
                            delete = Some(f.clone());
                        }
                        ui.add_space(6.0);
                        ui.weak(mods::human_size(f.size));
                        if let Some(v) = &f.version {
                            ui.add_space(6.0);
                            ui.label(v);
                        }
                    });
                });
            });
        }
    });
    if let Some((f, on)) = toggle {
        if let Err(e) = mods::set_enabled(&f, on) {
            app.toast(ToastKind::Error, format!("{e:#}"));
        }
        app.content.invalidate();
    }
    if let Some(f) = delete {
        app.confirm = Some(Confirm::DeleteContent(f.path.clone(), f.name.clone()));
    }
}

fn start_search(app: &mut App, inst: &mc_launcher::instance::Instance) {
    let (net, text, kind, gv, sort, offset, loader) = (
        app.net.clone(),
        app.content.search_text.clone(),
        app.content.kind,
        inst.version.clone(),
        app.content.sort,
        app.content.offset,
        inst.loader,
    );
    app.content.results_key = Some(format!("{}|{:?}|{}|{:?}", inst.dir.display(), kind, gv, loader));
    app.content.search_task = Some(Task::spawn(move || {
        modrinth::search(
            &net,
            &SearchQuery { text: &text, kind, game_version: &gv, loaders: loader.modrinth_loaders(), sort, offset },
        )
    }));
}

fn browse(ui: &mut egui::Ui, app: &mut App, inst: &mc_launcher::instance::Instance) {
    let key = format!("{}|{:?}|{}|{:?}", inst.dir.display(), app.content.kind, inst.version, inst.loader);
    if app.content.results_key.as_deref() != Some(key.as_str()) && app.content.search_task.is_none() {
        app.content.offset = 0;
        start_search(app, inst);
    }

    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut app.content.search_text)
                .hint_text(super::style::hint("Szukaj na Modrinth…"))
                .desired_width(260.0),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut go = ui.button("🔍 Szukaj").clicked() || enter;
        egui::ComboBox::from_id_salt("sort").selected_text(app.content.sort.label()).show_ui(ui, |ui| {
            for s in [SortBy::Relevance, SortBy::Downloads, SortBy::Updated] {
                if ui.selectable_value(&mut app.content.sort, s, s.label()).changed() {
                    go = true;
                }
            }
        });
        if app.content.search_task.is_some() {
            ui.spinner();
        }
        if go {
            app.content.offset = 0;
            start_search(app, inst);
        }
    });
    ui.weak(format!(
        "Wyniki dla Minecraft {}{}",
        inst.version,
        if app.content.kind == ContentKind::Mod { format!(" + {}", inst.loader.label()) } else { String::new() }
    ));
    if app.content.kind == ContentKind::Shader && inst.loader == LoaderKind::Vanilla {
        ui.colored_label(theme::warn(ui), "Shadery wymagają moda Iris (Fabric/Quilt/NeoForge) albo OptiFine.");
    }
    if let Some(e) = &app.content.search_error {
        ui.colored_label(theme::RED, e);
    }
    ui.separator();

    let Some(res) = app.content.results.clone() else { return };
    if res.hits.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| ui.weak("Nic nie znaleziono dla tej wersji gry."));
        return;
    }

    let mut install: Option<(String, String)> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for h in &res.hits {
            style::list_card(ui, |ui| {
                ui.horizontal(|ui| {
                    let size = Vec2::splat(56.0);
                    match &h.icon_url {
                        Some(url) if !url.is_empty() => {
                            ui.add(egui::Image::from_uri(url.clone()).fit_to_exact_size(size).corner_radius(8));
                        }
                        _ => {
                            let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            ui.painter().rect_filled(r, 8.0, ui.visuals().faint_bg_color);
                            ui.painter().text(
                                r.center(),
                                egui::Align2::CENTER_CENTER,
                                "📦",
                                egui::FontId::proportional(26.0),
                                ui.visuals().text_color(),
                            );
                        }
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&h.title).font(theme::semibold(15.0)));
                            if !h.author.is_empty() {
                                ui.weak(format!("od {}", h.author));
                            }
                        });
                        ui.add(egui::Label::new(&h.description).wrap());
                        ui.horizontal(|ui| {
                            ui.weak(format!("⬇ {}", modrinth::format_downloads(h.downloads)));
                            let url = format!(
                                "https://modrinth.com/project/{}",
                                if h.slug.is_empty() { &h.project_id } else { &h.slug }
                            );
                            ui.hyperlink_to("strona", url);
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let is_installed = app.content.installed_projects.contains(&h.project_id);
                        let is_installing = app.content.installing.contains(&h.project_id);
                        if is_installing {
                            ui.spinner();
                        } else if is_installed {
                            ui.colored_label(theme::GREEN, "✔ Zainstalowany");
                        } else if ui.add(egui::Button::new("⬇ Zainstaluj").fill(theme::GREEN_DARK)).clicked() {
                            install = Some((h.project_id.clone(), h.title.clone()));
                        }
                    });
                });
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let page = res.offset / modrinth::PAGE + 1;
            let pages = res.total_hits.div_ceil(modrinth::PAGE).max(1);
            if ui.add_enabled(res.offset > 0, egui::Button::new("◀ Poprzednie")).clicked() {
                app.content.offset = res.offset.saturating_sub(modrinth::PAGE);
                start_search(app, inst);
            }
            ui.label(format!("Strona {page} z {pages}"));
            if ui.add_enabled(page < pages, egui::Button::new("Następne ▶")).clicked() {
                app.content.offset = res.offset + modrinth::PAGE;
                start_search(app, inst);
            }
        });
    });

    if let Some((pid, title)) = install {
        let (net, dir, kind, gv, loader) =
            (app.net.clone(), inst.game_dir(), app.content.kind, inst.version.clone(), inst.loader);
        app.content.installing.insert(pid.clone());
        let p = pid.clone();
        let t = Task::spawn(move || modrinth::install_project(&net, &dir, kind, &p, &gv, loader.modrinth_loaders()));
        app.content.install_tasks.push((pid, title, inst.dir.clone(), t));
    }
}

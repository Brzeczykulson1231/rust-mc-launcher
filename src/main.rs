// W wersji release na Windows nie otwieramy dodatkowego okna konsoli.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod downloader;
mod install;
mod instance;
#[allow(dead_code)] // używane po dodaniu logowania Microsoft
mod launch;
mod manifest;
mod paths;

use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use reqwest::blocking::Client;

use downloader::Progress;
use instance::Instance;
use manifest::VersionManifest;
use paths::Paths;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([920.0, 580.0])
            .with_min_inner_size([700.0, 420.0])
            .with_title("Rust MC Launcher"),
        ..Default::default()
    };
    eframe::run_native(
        "Rust MC Launcher",
        options,
        Box::new(|cc| Ok(Box::new(LauncherApp::new(cc)))),
    )
}

struct Job {
    title: String,
    progress: Arc<Progress>,
    rx: Receiver<Result<String, String>>,
}

struct NewInstanceForm {
    name: String,
    version: String,
    filter: String,
    show_all: bool,
    ram: u32,
}

/// Akcje zbierane podczas rysowania i wykonywane po nim (unikamy konfliktów pożyczeń).
enum Action {
    Select(usize),
    OpenNewDialog,
    CreateInstance,
    Install(String),
    OpenFolder(std::path::PathBuf),
    AskDelete,
    ConfirmDelete,
    Save,
    RetryManifest,
}

struct LauncherApp {
    paths: Paths,
    client: Client,
    manifest: Option<VersionManifest>,
    manifest_rx: Option<Receiver<Result<VersionManifest, String>>>,
    manifest_error: Option<String>,
    instances: Vec<Instance>,
    selected: Option<usize>,
    new_form: Option<NewInstanceForm>,
    confirm_delete: bool,
    edit_filter: String,
    edit_show_all: bool,
    job: Option<Job>,
    log: Vec<String>,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let paths = Paths::new().expect("Nie można utworzyć folderu launchera");
        let client = downloader::client().expect("Nie można utworzyć klienta HTTP");
        let instances = instance::load_all(&paths);
        let mut app = Self {
            selected: if instances.is_empty() { None } else { Some(0) },
            instances,
            paths,
            client,
            manifest: None,
            manifest_rx: None,
            manifest_error: None,
            new_form: None,
            confirm_delete: false,
            edit_filter: String::new(),
            edit_show_all: false,
            job: None,
            log: Vec::new(),
        };
        app.load_manifest();
        app
    }

    fn load_manifest(&mut self) {
        let (tx, rx) = channel();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let _ = tx.send(install::fetch_manifest(&client).map_err(|e| format!("{e:#}")));
        });
        self.manifest_rx = Some(rx);
        self.manifest_error = None;
    }

    fn log(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn start_install(&mut self, version_id: String) {
        if self.job.is_some() {
            return;
        }
        let Some(entry) = self
            .manifest
            .as_ref()
            .and_then(|m| m.versions.iter().find(|v| v.id == version_id).cloned())
        else {
            self.log(format!("Nie znaleziono wersji {version_id} na liście Mojanga"));
            return;
        };
        let progress = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let (client, paths, p) = (self.client.clone(), self.paths.clone(), progress.clone());
        std::thread::spawn(move || {
            let r = install::install_version(&client, &paths, &entry, &p)
                .map(|_| format!("Zainstalowano wersję {}", entry.id))
                .map_err(|e| format!("Błąd instalacji {}: {e:#}", entry.id));
            let _ = tx.send(r);
        });
        self.log(format!("Start: instalacja {version_id}"));
        self.job = Some(Job {
            title: format!("Instalacja {version_id}"),
            progress,
            rx,
        });
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.manifest_rx {
            if let Ok(res) = rx.try_recv() {
                self.manifest_rx = None;
                match res {
                    Ok(m) => self.manifest = Some(m),
                    Err(e) => self.manifest_error = Some(e),
                }
            }
        }
        if let Some(job) = &self.job {
            if let Ok(res) = job.rx.try_recv() {
                self.job = None;
                match res {
                    Ok(s) | Err(s) => self.log(s),
                }
            }
        }
        if self.job.is_some() || self.manifest_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Select(i) => {
                self.selected = Some(i);
                self.confirm_delete = false;
            }
            Action::OpenNewDialog => {
                let version = self
                    .manifest
                    .as_ref()
                    .map(|m| m.latest.release.clone())
                    .unwrap_or_default();
                self.new_form = Some(NewInstanceForm {
                    name: format!("Minecraft {version}").trim().to_string(),
                    version,
                    filter: String::new(),
                    show_all: false,
                    ram: 4096,
                });
            }
            Action::CreateInstance => {
                let Some(f) = self.new_form.take() else { return };
                match instance::create(&self.paths, &f.name, &f.version, f.ram) {
                    Ok(inst) => {
                        let name = inst.name.clone();
                        self.instances = instance::load_all(&self.paths);
                        self.selected = self.instances.iter().position(|i| i.dir == inst.dir);
                        self.log(format!("Utworzono profil „{name}”"));
                    }
                    Err(e) => self.log(format!("Nie udało się utworzyć profilu: {e:#}")),
                }
            }
            Action::Install(v) => self.start_install(v),
            Action::OpenFolder(p) => {
                let _ = std::fs::create_dir_all(&p);
                let opener = if cfg!(windows) {
                    "explorer"
                } else if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                if let Err(e) = std::process::Command::new(opener).arg(&p).spawn() {
                    self.log(format!("Nie można otworzyć folderu: {e}"));
                }
            }
            Action::AskDelete => self.confirm_delete = true,
            Action::ConfirmDelete => {
                self.confirm_delete = false;
                if let Some(i) = self.selected {
                    let inst = self.instances.remove(i);
                    match inst.delete() {
                        Ok(()) => self.log(format!("Usunięto profil „{}”", inst.name)),
                        Err(e) => self.log(format!("Błąd usuwania: {e:#}")),
                    }
                    self.selected = if self.instances.is_empty() {
                        None
                    } else {
                        Some(i.min(self.instances.len() - 1))
                    };
                }
            }
            Action::Save => {
                if let Some(inst) = self.selected.and_then(|i| self.instances.get(i)) {
                    if let Err(e) = inst.save() {
                        self.log(format!("Błąd zapisu profilu: {e:#}"));
                    }
                }
            }
            Action::RetryManifest => self.load_manifest(),
        }
    }
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "release" => "wydanie",
        "snapshot" => "snapshot",
        "old_beta" => "beta",
        "old_alpha" => "alfa",
        _ => "inna",
    }
}

/// Lista rozwijana wersji z wyszukiwarką.
fn version_picker(
    ui: &mut egui::Ui,
    id: &str,
    manifest: &VersionManifest,
    selected: &mut String,
    filter: &mut String,
    show_all: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Szukaj:");
        ui.add(egui::TextEdit::singleline(filter).desired_width(120.0));
        ui.checkbox(show_all, "pokaż snapshoty i stare wersje");
    });
    egui::ComboBox::from_id_salt(id)
        .selected_text(selected.as_str())
        .width(260.0)
        .height(320.0)
        .show_ui(ui, |ui| {
            let f = filter.to_lowercase();
            for v in manifest
                .versions
                .iter()
                .filter(|v| *show_all || v.kind == "release")
                .filter(|v| v.id.to_lowercase().contains(&f))
            {
                let label = format!("{}  ({})", v.id, kind_label(&v.kind));
                if ui.selectable_value(selected, v.id.clone(), label).changed() {
                    changed = true;
                }
            }
        });
    changed
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);
        let mut actions: Vec<Action> = Vec::new();
        let busy = self.job.is_some();

        // ---------------------------------------------------- pasek dolny
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.add_space(4.0);
            if let Some(job) = &self.job {
                let p = &job.progress;
                ui.horizontal(|ui| {
                    ui.strong(&job.title);
                    ui.label(p.status());
                    if ui.button("Anuluj").clicked() {
                        p.cancel.store(true, Ordering::Relaxed);
                    }
                });
                let total = p.total.load(Ordering::Relaxed);
                let done = p.done.load(Ordering::Relaxed);
                let text = if total > 0 {
                    format!("{done} / {total} plików")
                } else {
                    "przygotowywanie…".to_string()
                };
                ui.add(egui::ProgressBar::new(p.fraction()).text(text).animate(true));
            } else if let Some(last) = self.log.last() {
                ui.label(last);
            } else {
                ui.label("Gotowy");
            }
            egui::CollapsingHeader::new("Dziennik").show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for l in &self.log {
                            ui.label(egui::RichText::new(l).monospace().small());
                        }
                    });
            });
            ui.add_space(4.0);
        });

        // ---------------------------------------------------- lista profili
        egui::SidePanel::left("profiles")
            .resizable(true)
            .default_width(220.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.heading("Profile");
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .max_height(ui.available_height() - 40.0)
                    .show(ui, |ui| {
                        for (i, inst) in self.instances.iter().enumerate() {
                            let installed = self.paths.is_installed(&inst.version);
                            let mark = if installed { "✔" } else { "⬇" };
                            let text = format!("{mark}  {}\n      {}", inst.name, inst.version);
                            if ui
                                .selectable_label(self.selected == Some(i), text)
                                .clicked()
                            {
                                actions.push(Action::Select(i));
                            }
                        }
                        if self.instances.is_empty() {
                            ui.weak("Brak profili – utwórz pierwszy.");
                        }
                    });
                ui.separator();
                let can_create = self.manifest.is_some();
                if ui
                    .add_enabled(can_create, egui::Button::new("+ Nowy profil"))
                    .on_disabled_hover_text("Czekam na listę wersji od Mojanga")
                    .clicked()
                {
                    actions.push(Action::OpenNewDialog);
                }
            });

        // ---------------------------------------------------- szczegóły profilu
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.manifest_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Pobieranie listy wersji…");
                });
            }
            if let Some(err) = &self.manifest_error {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("Brak listy wersji: {err}"));
                if ui.button("Spróbuj ponownie").clicked() {
                    actions.push(Action::RetryManifest);
                }
                ui.separator();
            }

            let Some(idx) = self.selected else {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Witaj w Rust MC Launcher");
                    ui.label("Utwórz profil po lewej, wybierz wersję i pobierz grę.");
                });
                return;
            };
            let paths = self.paths.clone();
            let manifest = self.manifest.as_ref();
            let inst = &mut self.instances[idx];
            let installed = paths.is_installed(&inst.version);

            ui.add_space(6.0);
            ui.heading(&inst.name);
            ui.label(
                egui::RichText::new(inst.game_dir().display().to_string())
                    .small()
                    .weak(),
            );
            ui.add_space(8.0);

            let mut save = false;
            egui::Grid::new("inst_grid")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Nazwa:");
                    save |= ui.text_edit_singleline(&mut inst.name).lost_focus();
                    ui.end_row();

                    ui.label("Wersja:");
                    ui.vertical(|ui| match manifest {
                        Some(m) if !busy => {
                            save |= version_picker(
                                ui,
                                "edit_version",
                                m,
                                &mut inst.version,
                                &mut self.edit_filter,
                                &mut self.edit_show_all,
                            );
                        }
                        _ => {
                            ui.label(&inst.version);
                        }
                    });
                    ui.end_row();

                    ui.label("Pamięć RAM:");
                    let r = ui.add(
                        egui::Slider::new(&mut inst.max_ram_mb, 1024..=16384)
                            .step_by(512.0)
                            .suffix(" MB"),
                    );
                    save |= r.drag_stopped() || (r.changed() && !r.dragged());
                    ui.end_row();

                    ui.label("Java:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut inst.java_path)
                            .hint_text("automatycznie (pobrana od Mojanga)")
                            .desired_width(320.0),
                    );
                    save |= r.lost_focus();
                    ui.end_row();

                    ui.label("Argumenty JVM:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut inst.jvm_args)
                            .hint_text("np. -XX:+UseG1GC")
                            .desired_width(320.0),
                    );
                    save |= r.lost_focus();
                    ui.end_row();

                    ui.label("Stan:");
                    if installed {
                        ui.colored_label(egui::Color32::LIGHT_GREEN, "pobrana i gotowa");
                    } else {
                        ui.colored_label(egui::Color32::YELLOW, "nie pobrano");
                    }
                    ui.end_row();
                });
            if save {
                actions.push(Action::Save);
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let label = if installed { "🔧 Napraw / sprawdź pliki" } else { "⬇ Pobierz grę" };
                if ui
                    .add_enabled(!busy && manifest.is_some(), egui::Button::new(label))
                    .clicked()
                {
                    actions.push(Action::Install(inst.version.clone()));
                }
                if ui.button("📁 Otwórz folder").clicked() {
                    actions.push(Action::OpenFolder(inst.game_dir()));
                }
                if ui.add_enabled(!busy, egui::Button::new("🗑 Usuń profil")).clicked() {
                    actions.push(Action::AskDelete);
                }
            });

            ui.add_space(18.0);
            ui.add_enabled(
                false,
                egui::Button::new(egui::RichText::new("▶  GRAJ").size(22.0))
                    .min_size(egui::vec2(200.0, 48.0)),
            )
            .on_disabled_hover_text("Wymaga logowania kontem Microsoft – dodamy w następnym kroku");
        });

        // ---------------------------------------------------- okno: nowy profil
        if let Some(form) = &mut self.new_form {
            let mut open = true;
            let mut create = false;
            egui::Window::new("Nowy profil")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::Grid::new("new_grid").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                        ui.label("Nazwa:");
                        ui.text_edit_singleline(&mut form.name);
                        ui.end_row();
                        ui.label("Wersja:");
                        ui.vertical(|ui| {
                            if let Some(m) = &self.manifest {
                                version_picker(ui, "new_version", m, &mut form.version, &mut form.filter, &mut form.show_all);
                            }
                        });
                        ui.end_row();
                        ui.label("RAM:");
                        ui.add(egui::Slider::new(&mut form.ram, 1024..=16384).step_by(512.0).suffix(" MB"));
                        ui.end_row();
                    });
                    ui.add_space(8.0);
                    let ok = !form.name.trim().is_empty() && !form.version.is_empty();
                    if ui.add_enabled(ok, egui::Button::new("Utwórz")).clicked() {
                        create = true;
                    }
                });
            if create {
                actions.push(Action::CreateInstance);
            } else if !open {
                self.new_form = None;
            }
        }

        // ---------------------------------------------------- okno: usuwanie
        if self.confirm_delete {
            let name = self
                .selected
                .and_then(|i| self.instances.get(i))
                .map(|i| i.name.clone())
                .unwrap_or_default();
            egui::Window::new("Usunąć profil?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(format!(
                        "Profil „{name}” zostanie usunięty razem z zapisami świata, modami i ustawieniami."
                    ));
                    ui.label("Pobrane pliki gry zostają (są wspólne dla profili).");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(egui::RichText::new("Usuń").color(egui::Color32::LIGHT_RED))
                            .clicked()
                        {
                            actions.push(Action::ConfirmDelete);
                        }
                        if ui.button("Anuluj").clicked() {
                            self.confirm_delete = false;
                        }
                    });
                });
        }

        for a in actions {
            self.apply(a);
        }
    }
}

//! Interfejs launchera (egui).

mod accounts;
mod console;
mod content;
mod dialogs;
mod overview;
mod style;
mod task;
mod theme;
mod widgets;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use mc_launcher::auth::{self, Account, AccountStore};
use mc_launcher::downloader::Progress;
use mc_launcher::game::{self, GameEvent, Level, RunningGame, SharedLog};
use mc_launcher::install;
use mc_launcher::instance::{self, Instance};
use mc_launcher::launch::{self, LaunchSpec};
use mc_launcher::loaders::{self, LoaderKind, LoaderVersion};
use mc_launcher::manifest::VersionManifest;
use mc_launcher::mods::{self, ContentKind};
use mc_launcher::net::Net;
use mc_launcher::paths::Paths;
use mc_launcher::settings::Settings;

use task::{take_done, Task};

#[derive(Clone, Copy)]
enum CardAction {
    Play,
    Folder,
    Content,
    Duplicate,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Overview,
    Content,
    Console,
}

pub enum LoaderState {
    Loading(Task<Vec<LoaderVersion>>),
    Ready(Vec<LoaderVersion>),
    Failed(String),
}

pub enum JobDone {
    Installed { version_id: String },
    Created { dir: PathBuf, name: String },
    Ready { spec: Box<LaunchSpec>, account: Account, version_id: String, notes: Vec<String> },
}

pub struct Job {
    pub title: String,
    pub progress: Arc<Progress>,
    pub task: Task<JobDone>,
    pub instance_dir: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub created: Instant,
}

pub enum Confirm {
    DeleteInstance(PathBuf),
    DeleteContent(PathBuf, String),
    RemoveAccount(String, String),
}

pub struct CrashInfo {
    pub instance: String,
    pub code: Option<i32>,
    pub hint: Option<&'static str>,
    pub report: Option<PathBuf>,
}

#[derive(Default)]
pub struct VersionFilter {
    pub text: String,
    pub show_all: bool,
}

/// Nick tymczasowy przy starcie bez konta (przed zalogowaniem w grze).
pub const GUEST_NAME: &str = "Gracz";

pub struct App {
    pub net: Net,
    pub paths: Paths,
    pub settings: Settings,
    pub accounts: AccountStore,
    pub manifest: Option<VersionManifest>,
    manifest_task: Option<Task<VersionManifest>>,
    pub manifest_error: Option<String>,
    pub instances: Vec<Instance>,
    pub selected: Option<usize>,
    pub tab: Tab,
    pub job: Option<Job>,
    pub game: Option<RunningGame>,
    pub game_log: SharedLog,
    pub loader_cache: HashMap<(LoaderKind, String), LoaderState>,
    pub new_dialog: Option<dialogs::NewInstanceDialog>,
    pub accounts_ui: accounts::AccountsUi,
    pub settings_open: bool,
    pub content: content::ContentState,
    pub console: console::ConsoleState,
    pub toasts: Vec<Toast>,
    pub confirm: Option<Confirm>,
    pub crash: Option<CrashInfo>,
    pub version_filter: VersionFilter,
    pub minimized_for_game: bool,
    pub rename_buf: Option<String>,
    /// Drobne zadania w tle (np. eksport) – wynik jako powiadomienie.
    pub misc_tasks: Vec<Task<String>>,
    /// Czy profil ma mod do logowania w grze (pamięć podręczna, odświeżana co 2 s).
    switcher_cache: HashMap<PathBuf, (Instant, bool)>,
    /// Nowsza wersja launchera na GitHubie (tag, adres).
    pub update_available: Option<(String, String)>,
    update_task: Option<Task<Option<(String, String)>>>,
    pub total_ram_mb: Option<u64>,
    pub discord: mc_launcher::discord::DiscordRpc,
    last_presence: Option<mc_launcher::discord::Presence>,
    app_started: i64,
    game_started: i64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let paths = Paths::new().expect("Nie można utworzyć folderu launchera");
        let net = Net::from_env().expect("Nie można utworzyć klienta HTTP");
        let settings = Settings::load(&paths);
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &settings);
        let instances = instance::load_all(&paths);
        let mut app = Self {
            selected: if instances.is_empty() { None } else { Some(0) },
            instances,
            manifest: install::cached_manifest(&paths),
            accounts: AccountStore::load(&paths),
            settings,
            paths,
            net,
            manifest_task: None,
            manifest_error: None,
            tab: Tab::Overview,
            job: None,
            game: None,
            game_log: SharedLog::default(),
            loader_cache: HashMap::new(),
            new_dialog: None,
            accounts_ui: Default::default(),
            settings_open: false,
            content: Default::default(),
            console: Default::default(),
            toasts: vec![],
            confirm: None,
            crash: None,
            version_filter: Default::default(),
            minimized_for_game: false,
            rename_buf: None,
            misc_tasks: vec![],
            switcher_cache: HashMap::new(),
            update_available: None,
            update_task: None,
            total_ram_mb: mc_launcher::system::total_ram_mb(),
            discord: mc_launcher::discord::DiscordRpc::start("", false),
            last_presence: None,
            app_started: auth::now() as i64,
            game_started: 0,
        };
        app.discord.configure(&app.settings.discord_app_id(), app.settings.discord_rpc);
        app.refresh_manifest();
        let net = app.net.clone();
        app.update_task = Some(Task::spawn(move || Ok(mc_launcher::update::check(&net))));
        app
    }

    // ------------------------------------------------------------ pomocnicze

    pub fn refresh_manifest(&mut self) {
        let (net, paths) = (self.net.clone(), self.paths.clone());
        self.manifest_task = Some(Task::spawn(move || install::get_manifest(&net, &paths)));
        self.manifest_error = None;
    }

    pub fn manifest_loading(&self) -> bool {
        self.manifest_task.is_some()
    }

    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        let level = if kind == ToastKind::Error { Level::Error } else { Level::Launcher };
        game::push_line(&self.game_log, level, format!("[Launcher] {text}"));
        self.toasts.push(Toast { text, kind, created: Instant::now() });
    }

    pub fn log(&self, text: impl Into<String>) {
        game::push_line(&self.game_log, Level::Launcher, format!("[Launcher] {}", text.into()));
    }

    /// Czy profil ma włączony mod do logowania w grze (tylko profile z mod loaderem).
    pub fn has_switcher(&mut self, inst: &Instance) -> bool {
        if inst.loader == LoaderKind::Vanilla {
            return false;
        }
        let now = Instant::now();
        if let Some((t, v)) = self.switcher_cache.get(&inst.dir) {
            if now.duration_since(*t) < Duration::from_secs(2) {
                return *v;
            }
        }
        let v = mods::has_account_switcher(&inst.game_dir());
        self.switcher_cache.insert(inst.dir.clone(), (now, v));
        v
    }

    /// Dodaje In-Game Account Switcher (z Modrinth) do wybranego profilu.
    pub fn install_account_switcher(&mut self) {
        let Some(inst) = self.current().cloned() else { return };
        let net = self.net.clone();
        self.switcher_cache.clear();
        self.misc_tasks.push(Task::spawn(move || {
            mc_launcher::modrinth::install_project(
                &net,
                &inst.game_dir(),
                ContentKind::Mod,
                mods::ACCOUNT_SWITCHER_SLUG,
                &inst.version,
                inst.loader.modrinth_loaders(),
            )?;
            Ok(format!("Dodano In-Game Account Switcher do „{}” – kliknij GRAJ i zaloguj się w grze", inst.name))
        }));
    }

    pub fn current(&self) -> Option<&Instance> {
        self.selected.and_then(|i| self.instances.get(i))
    }

    pub fn current_mut(&mut self) -> Option<&mut Instance> {
        self.selected.and_then(|i| self.instances.get_mut(i))
    }

    pub fn save_current(&mut self) {
        if let Some(inst) = self.current() {
            if let Err(e) = inst.save() {
                let msg = format!("Nie udało się zapisać profilu: {e:#}");
                self.toast(ToastKind::Error, msg);
            }
        }
    }

    pub fn select_dir(&mut self, dir: &Path) {
        self.selected = self.instances.iter().position(|i| i.dir == dir);
    }

    pub fn reload_instances(&mut self) {
        let sel = self.current().map(|i| i.dir.clone());
        self.instances = instance::load_all(&self.paths);
        self.selected = sel
            .and_then(|d| self.instances.iter().position(|i| i.dir == d))
            .or(if self.instances.is_empty() { None } else { Some(0) });
    }

    /// Wersje loadera dla gry – pobierane w tle i zapamiętywane.
    pub fn loader_versions(&mut self, kind: LoaderKind, game: &str) -> Option<Result<&Vec<LoaderVersion>, &String>> {
        if kind == LoaderKind::Vanilla || game.is_empty() {
            return None;
        }
        let key = (kind, game.to_string());
        if !self.loader_cache.contains_key(&key) {
            let (net, g) = (self.net.clone(), game.to_string());
            let t = Task::spawn(move || loaders::loader_versions(&net, kind, &g));
            self.loader_cache.insert(key.clone(), LoaderState::Loading(t));
        }
        match self.loader_cache.get(&key)? {
            LoaderState::Ready(v) => Some(Ok(v)),
            LoaderState::Failed(e) => Some(Err(e)),
            LoaderState::Loading(_) => None,
        }
    }

    pub fn busy_with(&self, dir: &Path) -> bool {
        self.job.as_ref().is_some_and(|j| j.instance_dir == dir)
    }

    pub fn running_dir(&self) -> Option<&Path> {
        self.game.as_ref().map(|g| g.instance_dir.as_path())
    }

    pub fn open_path(&mut self, p: &Path) {
        let _ = std::fs::create_dir_all(p);
        if let Err(e) = widgets::open_in_system(&p.display().to_string()) {
            self.toast(ToastKind::Error, format!("Nie można otworzyć: {e}"));
        }
    }

    // ------------------------------------------------------------ instalacja / gra

    pub fn start_job(&mut self, play: bool, force: bool) {
        if self.job.is_some() {
            return;
        }
        let Some(mut inst) = self.current().cloned() else { return };
        // Adres serwera Burg dla moda Burg Badge (tylko na czas tego uruchomienia).
        if play {
            let api = self.settings.badge_api();
            if let Some(arg) = mc_launcher::badge::jvm_arg(inst.loader, &inst.version, self.settings.burg_badge, &api) {
                inst.jvm_args = format!("{} {arg}", inst.jvm_args).trim().to_string();
            }
        }
        let account = if play {
            match self.accounts.selected().cloned() {
                Some(a) => Some(a),
                None if self.has_switcher(&inst) => {
                    self.toast(
                        ToastKind::Info,
                        "Start bez konta – zaloguj się w grze przyciskiem konta (In-Game Account Switcher)",
                    );
                    Some(Account::offline(GUEST_NAME))
                }
                None => {
                    self.toast(ToastKind::Error, "Najpierw dodaj konto (przycisk konta u góry).");
                    self.accounts_ui.open = true;
                    return;
                }
            }
        } else {
            None
        };
        let progress = Arc::new(Progress::default());
        let (net, paths, p) = (self.net.clone(), self.paths.clone(), progress.clone());
        let manifest = self.manifest.clone();
        let client_id = self.settings.client_id();
        let badge_on = self.settings.burg_badge;
        let title =
            if play { format!("Uruchamianie „{}”", inst.name) } else { format!("Instalacja „{}”", inst.name) };
        self.log(format!("{title} – {}", inst.display_version()));
        let dir = inst.dir.clone();
        let task = Task::spawn(move || {
            let account = match account {
                Some(a) if a.needs_refresh() => {
                    p.set_status("Odświeżanie logowania…");
                    Some(auth::ensure_fresh(&net, &client_id, &a)?)
                }
                a => a,
            };
            let v = install::prepare(&net, &paths, &inst.install_request(), manifest.as_ref(), &p, force)?;
            match account {
                Some(account) => {
                    // Mod Burg Badge: błąd (np. brak sieci do Modrinth) nie blokuje gry.
                    let notes =
                        match mc_launcher::badge::prepare(&net, &inst.game_dir(), inst.loader, &inst.version, badge_on)
                        {
                            Ok(n) => n,
                            Err(e) => vec![format!("Burg Badge pominięty: {e:#}")],
                        };
                    p.set_status("Uruchamianie gry…");
                    let spec = launch::build(&paths, &inst, &v, &account)?;
                    Ok(JobDone::Ready { spec: Box::new(spec), account, version_id: v.id, notes })
                }
                None => Ok(JobDone::Installed { version_id: v.id }),
            }
        });
        self.job = Some(Job { title, progress, task, instance_dir: dir });
    }

    /// Instalacja modpacka (z Modrinth albo z pliku) jako nowy profil.
    pub fn start_modpack_job(&mut self, source: dialogs::PackSource) {
        if self.job.is_some() {
            self.toast(ToastKind::Error, "Poczekaj, aż skończy się bieżące zadanie");
            return;
        }
        let progress = Arc::new(Progress::default());
        let (net, paths, p) = (self.net.clone(), self.paths.clone(), progress.clone());
        let ram = self.settings.default_ram_mb;
        let title = match &source {
            dialogs::PackSource::Modrinth { title, .. } => format!("Instalacja modpacka „{title}”"),
            dialogs::PackSource::File(path) => {
                format!("Import „{}”", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
            }
        };
        self.log(&title);
        let task = Task::spawn(move || {
            let inst = match source {
                dialogs::PackSource::Modrinth { project_id, .. } => {
                    mc_launcher::modpack::install_from_modrinth(&net, &paths, &project_id, ram, &p)?
                }
                dialogs::PackSource::File(path) => mc_launcher::modpack::install_mrpack(&net, &paths, &path, ram, &p)?,
            };
            Ok(JobDone::Created { dir: inst.dir, name: inst.name })
        });
        self.job = Some(Job { title, progress, task, instance_dir: PathBuf::new() });
    }

    fn finish_job(&mut self, ctx: &egui::Context, dir: PathBuf, res: Result<JobDone, String>) {
        let done = match res {
            Ok(d) => d,
            Err(e) => {
                self.toast(ToastKind::Error, e);
                return;
            }
        };
        if let JobDone::Created { dir, name } = &done {
            self.reload_instances();
            self.select_dir(dir);
            self.tab = Tab::Overview;
            self.content.invalidate();
            self.toast(ToastKind::Success, format!("Zainstalowano modpack „{name}” – kliknij GRAJ"));
            return;
        }
        let Some(idx) = self.instances.iter().position(|i| i.dir == dir) else { return };
        let version_id = match &done {
            JobDone::Installed { version_id } | JobDone::Ready { version_id, .. } => version_id.clone(),
            JobDone::Created { .. } => unreachable!(),
        };
        // Zapamiętaj wybraną automatycznie wersję loadera.
        {
            let inst = &mut self.instances[idx];
            if inst.loader_version.is_empty() {
                if let Some(lv) = loaders::loader_version_from_id(inst.loader, &version_id, &inst.version) {
                    inst.loader_version = lv;
                    let _ = inst.save();
                }
            }
        }
        match done {
            JobDone::Installed { .. } => {
                let name = self.instances[idx].name.clone();
                self.toast(ToastKind::Success, format!("„{name}” jest gotowy do gry"));
            }
            JobDone::Ready { spec, account, notes, .. } => {
                for n in notes {
                    self.log(n);
                }
                self.launch(ctx, idx, *spec, account)
            }
            JobDone::Created { .. } => {}
        }
    }

    fn launch(&mut self, ctx: &egui::Context, idx: usize, spec: LaunchSpec, account: Account) {
        // Odświeżony token zapisujemy od razu.
        if account.kind == auth::AccountKind::Microsoft {
            self.accounts.upsert(account.clone());
            let _ = self.accounts.save(&self.paths);
        }
        let inst = self.instances[idx].clone();
        self.log(format!("Komenda: {}", spec.display(&account.access_token)));
        match RunningGame::spawn(&spec, inst.dir.clone(), inst.name.clone(), self.game_log.clone()) {
            Ok(g) => {
                self.game = Some(g);
                self.game_started = auth::now() as i64;
                self.toast(ToastKind::Success, format!("Gra „{}” uruchomiona jako {}", inst.name, account.username));
                let i = &mut self.instances[idx];
                i.last_played = auth::now();
                let _ = i.save();
                if self.settings.open_console_on_launch {
                    self.tab = Tab::Console;
                }
                if self.settings.close_on_launch {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    self.minimized_for_game = true;
                }
            }
            Err(e) => self.toast(ToastKind::Error, format!("{e:#}")),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(r) = take_done(&mut self.manifest_task) {
            match r {
                Ok(m) => self.manifest = Some(m),
                Err(e) => self.manifest_error = Some(e),
            }
        }
        for state in self.loader_cache.values_mut() {
            if let LoaderState::Loading(t) = state {
                if let Some(r) = t.poll() {
                    *state = match r {
                        Ok(v) => LoaderState::Ready(v),
                        Err(e) => LoaderState::Failed(e),
                    };
                }
            }
        }
        if let Some(job) = &mut self.job {
            if let Some(r) = job.task.poll() {
                let dir = job.instance_dir.clone();
                self.job = None;
                self.finish_job(ctx, dir, r);
            }
        }
        if let Some(g) = &mut self.game {
            if let GameEvent::Exited { status, secs, crash_report } = g.poll() {
                let dir = g.instance_dir.clone();
                let name = g.instance_name.clone();
                self.game = None;
                if let Some(i) = self.instances.iter_mut().find(|i| i.dir == dir) {
                    i.play_time_secs += secs;
                    let _ = i.save();
                }
                if self.minimized_for_game {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.minimized_for_game = false;
                }
                if status.success() {
                    self.log(format!("Gra „{name}” zamknięta po {}", instance::format_duration(secs)));
                } else {
                    let lines: Vec<_> = self.game_log.lock().unwrap().iter().cloned().collect();
                    self.crash = Some(CrashInfo {
                        instance: name,
                        code: status.code(),
                        hint: game::diagnose(&lines),
                        report: crash_report,
                    });
                }
            }
        }
        let mut done = vec![];
        self.misc_tasks.retain_mut(|t| match t.poll() {
            Some(r) => {
                done.push(r);
                false
            }
            None => true,
        });
        if !done.is_empty() {
            self.switcher_cache.clear();
        }
        for r in done {
            match r {
                Ok(msg) => self.toast(ToastKind::Success, msg),
                Err(e) => self.toast(ToastKind::Error, e),
            }
        }
        if let Some(Ok(u)) = take_done(&mut self.update_task) {
            self.update_available = u;
        }
        content::poll(self);
        accounts::poll(self);
        let presence = self.presence();
        if self.last_presence.as_ref() != Some(&presence) {
            self.discord.set(Some(presence.clone()));
            self.last_presence = Some(presence);
        }
        let any_pending = self.job.is_some()
            || self.game.is_some()
            || self.manifest_task.is_some()
            || self.loader_cache.values().any(|s| matches!(s, LoaderState::Loading(_)))
            || !self.misc_tasks.is_empty()
            || content::pending(self)
            || accounts::pending(self)
            || !self.toasts.is_empty()
            || self.settings_open;
        if any_pending {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Co pokazać na Discordzie.
    fn presence(&self) -> mc_launcher::discord::Presence {
        use mc_launcher::discord::Presence;
        let describe = |i: &Instance| match i.loader {
            mc_launcher::loaders::LoaderKind::Vanilla => format!("Profil „{}”", i.name),
            k => format!("{} · profil „{}”", k.label(), i.name),
        };
        if let Some(g) = &self.game {
            let inst = self.instances.iter().find(|i| i.dir == g.instance_dir);
            return Presence {
                details: match inst {
                    Some(i) => format!("Gra w Minecraft {}", i.version),
                    None => "Gra w Minecraft".into(),
                },
                state: inst.map(describe).unwrap_or_else(|| g.instance_name.clone()),
                start: Some(self.game_started),
            };
        }
        if let Some(job) = &self.job {
            return Presence {
                details: "Przygotowuje grę…".into(),
                state: job.title.clone(),
                start: Some(self.app_started),
            };
        }
        Presence {
            details: "W menu launchera".into(),
            state: match self.current() {
                Some(i) => describe(i),
                None => "Wybiera profil".into(),
            },
            start: Some(self.app_started),
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if files.is_empty() {
            return;
        }
        let Some(inst) = self.current().cloned() else {
            self.toast(ToastKind::Error, "Wybierz profil, do którego dodać pliki");
            return;
        };
        let mut added = 0;
        for f in files {
            let lower = f.to_string_lossy().to_lowercase();
            let kind = if lower.ends_with(".jar") {
                ContentKind::Mod
            } else if self.tab == Tab::Content && self.content.kind != ContentKind::Mod {
                self.content.kind
            } else {
                ContentKind::ResourcePack
            };
            match mods::import_files(&inst.game_dir(), kind, &[f]) {
                Ok(n) => added += n,
                Err(e) => self.toast(ToastKind::Error, format!("{e:#}")),
            }
        }
        if added > 0 {
            self.content.invalidate();
            self.toast(ToastKind::Success, format!("Dodano {added} plik(i) do „{}”", inst.name));
        }
    }

    // ------------------------------------------------------------ panele

    fn top_bar(&mut self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        egui::TopBottomPanel::top("top")
            .exact_height(56.0)
            .frame(
                egui::Frame::new()
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(16, 0))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add(
                        egui::Image::new(egui::include_image!("../../assets/icon.png"))
                            .fit_to_exact_size(egui::vec2(30.0, 30.0)),
                    );
                    ui.add_space(4.0);
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let dark = ui.visuals().dark_mode;
                    let (c1, c2) =
                        if dark { (theme::ACCENT, theme::BUN) } else { (theme::ACCENT_DARK, theme::BUN_DARK) };
                    ui.label(RichText::new("Burg").font(theme::pixel(18.0)).color(c1));
                    ui.label(RichText::new("Client").font(theme::pixel(18.0)).color(c2));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("⚙").size(18.0)).min_size(egui::vec2(36.0, 36.0)))
                            .on_hover_text("Ustawienia")
                            .clicked()
                        {
                            self.settings_open = true;
                        }
                        ui.add_space(6.0);
                        if widgets::account_chip(ui, self.accounts.selected()).clicked() {
                            self.accounts_ui.open = true;
                        }
                    });
                });
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(16, 7))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                if let Some(job) = &self.job {
                    let pr = &job.progress;
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(&job.title).font(theme::semibold(13.5)));
                        ui.label(RichText::new(pr.status()).color(p.dim));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Anuluj").clicked() {
                                pr.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                        });
                    });
                    let total = pr.total.load(std::sync::atomic::Ordering::Relaxed);
                    let done = pr.done.load(std::sync::atomic::Ordering::Relaxed);
                    let text =
                        if total > 0 { format!("{done} / {total} plików") } else { "przygotowywanie…".into() };
                    ui.add(
                        egui::ProgressBar::new(pr.fraction())
                            .text(RichText::new(text).color(egui::Color32::WHITE).small())
                            .fill(theme::ACCENT_DARK)
                            .corner_radius(6)
                            .desired_height(16.0)
                            .animate(true),
                    );
                } else {
                    ui.horizontal(|ui| {
                        if let Some(g) = &self.game {
                            ui.colored_label(theme::GREEN, "▶");
                            ui.label(format!(
                                "Gra „{}” działa · {}",
                                g.instance_name,
                                instance::format_duration(g.started.elapsed().as_secs())
                            ));
                        } else if self.manifest_loading() {
                            ui.spinner();
                            ui.label(RichText::new("Pobieranie listy wersji…").color(p.dim));
                        } else if let Some(e) = &self.manifest_error {
                            ui.colored_label(theme::RED, "Brak połączenia z Mojangiem");
                            ui.label(RichText::new(e).small().color(p.dim)).on_hover_text(e);
                        } else {
                            ui.label(RichText::new("✔ Gotowy").small().color(theme::GREEN));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).small().color(p.dim));
                            if let Some((tag, url)) = &self.update_available {
                                ui.hyperlink_to(
                                    RichText::new(format!("⬆ Dostępna nowa wersja {tag}")).color(theme::ACCENT),
                                    url,
                                );
                            }
                            if self.manifest_error.is_some() && ui.small_button("Spróbuj ponownie").clicked() {
                                self.refresh_manifest();
                            }
                        });
                    });
                }
            });
    }

    fn instance_list(&mut self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        egui::SidePanel::left("instances")
            .resizable(true)
            .default_width(250.0)
            .width_range(200.0..=380.0)
            .frame(
                egui::Frame::new()
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::same(12))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PROFILE").font(theme::semibold(11.5)).color(p.dim));
                    ui.label(RichText::new(self.instances.len().to_string()).small().color(p.dim));
                });
                ui.add_space(2.0);
                let can = self.manifest.is_some();
                if ui
                    .add_enabled(can, style::primary("+  Nowy profil").min_size(egui::vec2(ui.available_width(), 34.0)))
                    .on_hover_text("Nowy profil (Ctrl+N)")
                    .on_disabled_hover_text("Czekam na listę wersji od Mojanga")
                    .clicked()
                {
                    self.new_dialog = Some(dialogs::NewInstanceDialog::new(self));
                }
                ui.add_space(6.0);
                let mut clicked = None;
                let mut menu: Option<(usize, CardAction)> = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if self.instances.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.weak("Nie masz jeszcze profili.");
                            ui.weak("Kliknij „+ Nowy”, aby zacząć.");
                        });
                    }
                    for (i, inst) in self.instances.iter().enumerate() {
                        let running = self.running_dir() == Some(inst.dir.as_path());
                        let busy = self.busy_with(&inst.dir);
                        let installed = self.paths.is_installed(&inst.version_id());
                        let r = widgets::instance_card(ui, inst, self.selected == Some(i), running, busy, installed);
                        if r.clicked() {
                            clicked = Some(i);
                        }
                        if r.double_clicked() && !running && self.job.is_none() {
                            clicked = Some(i);
                            self.tab = Tab::Overview;
                        }
                        r.context_menu(|ui| {
                            let can_play = self.job.is_none() && self.game.is_none();
                            if ui.add_enabled(can_play, egui::Button::new("▶ Graj")).clicked() {
                                menu = Some((i, CardAction::Play));
                                ui.close_menu();
                            }
                            if ui.button("📁 Folder gry").clicked() {
                                menu = Some((i, CardAction::Folder));
                                ui.close_menu();
                            }
                            if ui.button("📦 Mody i zasoby").clicked() {
                                menu = Some((i, CardAction::Content));
                                ui.close_menu();
                            }
                            if ui.button("📄 Duplikuj").clicked() {
                                menu = Some((i, CardAction::Duplicate));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    !running && !busy,
                                    egui::Button::new(RichText::new("🗑 Usuń").color(theme::RED)),
                                )
                                .clicked()
                            {
                                menu = Some((i, CardAction::Delete));
                                ui.close_menu();
                            }
                        });
                    }
                });
                if let Some((i, action)) = menu {
                    self.selected = Some(i);
                    self.content.invalidate();
                    let inst = self.instances[i].clone();
                    match action {
                        CardAction::Play => self.start_job(true, false),
                        CardAction::Folder => self.open_path(&inst.game_dir()),
                        CardAction::Content => self.tab = Tab::Content,
                        CardAction::Duplicate => match inst.duplicate(&self.paths) {
                            Ok(c) => {
                                let dir = c.dir.clone();
                                self.reload_instances();
                                self.select_dir(&dir);
                                self.toast(ToastKind::Success, "Utworzono kopię profilu");
                            }
                            Err(e) => self.toast(ToastKind::Error, format!("{e:#}")),
                        },
                        CardAction::Delete => self.confirm = Some(Confirm::DeleteInstance(inst.dir.clone())),
                    }
                }
                if let Some(i) = clicked {
                    if self.selected != Some(i) {
                        self.rename_buf = None;
                        self.content.invalidate();
                    }
                    self.selected = Some(i);
                }
            });
    }

    fn central(&mut self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.app).inner_margin(egui::Margin {
                left: 22,
                right: 22,
                top: 14,
                bottom: 10,
            }))
            .show(ctx, |ui| {
                if self.current().is_none() {
                    widgets::welcome(ui, self);
                    return;
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (tab, label) in
                        [(Tab::Overview, "Przegląd"), (Tab::Content, "Mody i zasoby"), (Tab::Console, "Konsola")]
                    {
                        let mut text = label.to_string();
                        if tab == Tab::Console && self.game.is_some() {
                            text.push_str("  ▶");
                        }
                        if style::tab(ui, self.tab == tab, &text).clicked() {
                            self.tab = tab;
                        }
                    }
                });
                let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
                ui.painter().rect_filled(line, 0.0, p.border);
                ui.add_space(12.0);
                match self.tab {
                    Tab::Overview => overview::show(ui, self),
                    Tab::Content => content::show(ui, self),
                    Tab::Console => console::show(ui, self),
                }
            });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) && self.manifest.is_some() {
            self.new_dialog = Some(dialogs::NewInstanceDialog::new(self));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.handle_dropped_files(ctx);
        self.shortcuts(ctx);
        self.top_bar(ctx);
        self.status_bar(ctx);
        self.instance_list(ctx);
        self.central(ctx);
        dialogs::new_instance(ctx, self);
        dialogs::settings(ctx, self);
        dialogs::confirm(ctx, self);
        dialogs::crash(ctx, self);
        accounts::window(ctx, self);
        widgets::toasts(ctx, self);
        widgets::drop_overlay(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.settings.save(&self.paths);
    }
}

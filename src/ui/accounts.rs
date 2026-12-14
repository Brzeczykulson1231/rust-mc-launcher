//! Okno kont: logowanie Microsoft (kod urządzenia) i konta offline.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, RichText};
use mc_launcher::auth::{self, Account, AccountKind, DeviceCode};

use super::task::Task;
use super::{theme, widgets, App, Confirm, ToastKind};

pub enum LoginStage {
    Requesting(Task<DeviceCode>),
    Waiting { code: DeviceCode, task: Task<Account> },
    Failed(String),
}

#[derive(Default)]
pub struct AccountsUi {
    pub open: bool,
    pub login: Option<LoginStage>,
    pub cancel: Arc<AtomicBool>,
    pub offline_name: String,
    pub client_id_input: String,
    pub slim_skin: bool,
    pub skin_task: Option<Task<(String, Option<String>, Account)>>,
}

pub fn pending(app: &App) -> bool {
    matches!(app.accounts_ui.login, Some(LoginStage::Requesting(_)) | Some(LoginStage::Waiting { .. }))
        || app.accounts_ui.skin_task.is_some()
}

pub fn poll(app: &mut App) {
    if let Some(t) = &mut app.accounts_ui.skin_task {
        if let Some(r) = t.poll() {
            app.accounts_ui.skin_task = None;
            match r {
                Ok((uuid, url, fresh)) => {
                    let mut acc = fresh;
                    if url.is_some() {
                        acc.skin_url = url;
                    }
                    let name = acc.username.clone();
                    app.accounts.upsert(acc);
                    app.accounts.selected = app.accounts.selected.clone().or(Some(uuid));
                    let _ = app.accounts.save(&app.paths);
                    app.toast(ToastKind::Success, format!("Zmieniono skina konta {name}"));
                }
                Err(e) => app.toast(ToastKind::Error, e),
            }
        }
    }
    let next = match &mut app.accounts_ui.login {
        Some(LoginStage::Requesting(t)) => match t.poll() {
            None => None,
            Some(Ok(code)) => {
                let (net, cid, c, cancel) =
                    (app.net.clone(), app.settings.client_id(), code.clone(), app.accounts_ui.cancel.clone());
                let task = Task::spawn(move || {
                    let tokens = auth::poll_device_code(&net, &cid, &c, &cancel)?;
                    auth::finish_login(&net, tokens)
                });
                // Od razu otwieramy stronę logowania.
                let _ = widgets::open_in_system(&code.verification_uri);
                Some(LoginStage::Waiting { code, task })
            }
            Some(Err(e)) => Some(LoginStage::Failed(e)),
        },
        Some(LoginStage::Waiting { task, .. }) => match task.poll() {
            None => None,
            Some(Ok(acc)) => {
                let name = acc.username.clone();
                app.accounts.upsert(acc);
                if let Err(e) = app.accounts.save(&app.paths) {
                    app.toast(ToastKind::Error, format!("Nie zapisano konta: {e:#}"));
                }
                app.toast(ToastKind::Success, format!("Zalogowano jako {name}"));
                app.accounts_ui.login = None;
                return;
            }
            Some(Err(e)) => Some(LoginStage::Failed(e)),
        },
        _ => None,
    };
    if let Some(n) = next {
        app.accounts_ui.login = Some(n);
    }
}

fn start_login(app: &mut App) {
    app.accounts_ui.cancel = Arc::new(AtomicBool::new(false));
    let (net, cid) = (app.net.clone(), app.settings.client_id());
    app.accounts_ui.login = Some(LoginStage::Requesting(Task::spawn(move || auth::start_device_code(&net, &cid))));
}

pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.accounts_ui.open {
        return;
    }
    let mut open = true;
    egui::Window::new("Konta")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(460.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            // ------------------------------------------------ lista kont
            if app.accounts.accounts.is_empty() {
                ui.label("Nie masz jeszcze żadnego konta.");
            }
            let mut select = None;
            let mut remove = None;
            let mut skin_for: Option<Account> = None;
            for a in &app.accounts.accounts {
                let selected = app.accounts.selected.as_deref() == Some(a.uuid.as_str());
                ui.horizontal(|ui| {
                    widgets::avatar(ui, a.skin_url.as_deref(), &a.username, 32.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&a.username).font(theme::semibold(14.5)));
                        ui.weak(match a.kind {
                            AccountKind::Microsoft => "Konto Microsoft",
                            AccountKind::Offline => "Konto offline (tylko pojedynczy gracz / LAN)",
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("🗑").on_hover_text("Usuń konto").clicked() {
                            remove = Some((a.uuid.clone(), a.username.clone()));
                        }
                        if a.kind == AccountKind::Microsoft {
                            let busy = app.accounts_ui.skin_task.is_some();
                            if busy {
                                ui.spinner();
                            } else if ui.button("🖼 Skin…").on_hover_text("Zmień skina (plik PNG 64×64)").clicked()
                            {
                                skin_for = Some(a.clone());
                            }
                        }
                        if selected {
                            ui.colored_label(theme::GREEN, "✔ aktywne");
                        } else if ui.button("Użyj").clicked() {
                            select = Some(a.uuid.clone());
                        }
                    });
                });
                ui.separator();
            }
            if let Some(u) = select {
                app.accounts.selected = Some(u);
                let _ = app.accounts.save(&app.paths);
            }
            if let Some((uuid, name)) = remove {
                app.confirm = Some(Confirm::RemoveAccount(uuid, name));
            }
            if app.accounts.accounts.iter().any(|a| a.kind == AccountKind::Microsoft) {
                ui.checkbox(&mut app.accounts_ui.slim_skin, "Nowy skin ma szczupłe ręce (model Alex)");
            }
            if let Some(acc) = skin_for {
                if let Some(path) = rfd::FileDialog::new().add_filter("Skin PNG", &["png"]).pick_file() {
                    match std::fs::read(&path) {
                        Ok(png) => match auth::validate_skin(&png) {
                            Ok(()) => {
                                let (net, cid, slim) =
                                    (app.net.clone(), app.settings.client_id(), app.accounts_ui.slim_skin);
                                app.accounts_ui.skin_task = Some(Task::spawn(move || {
                                    let fresh = auth::ensure_fresh(&net, &cid, &acc)?;
                                    let url = auth::upload_skin(&net, &fresh, png, slim)?;
                                    Ok((fresh.uuid.clone(), url, fresh))
                                }));
                            }
                            Err(e) => app.toast(ToastKind::Error, format!("{e:#}")),
                        },
                        Err(e) => app.toast(ToastKind::Error, format!("{e}")),
                    }
                }
            }

            // ------------------------------------------------ Microsoft
            ui.add_space(4.0);
            ui.label(RichText::new("Konto Microsoft").font(theme::semibold(15.5)));
            let client_id = app.settings.client_id();
            match &app.accounts_ui.login {
                None if client_id.is_empty() => {
                    ui.label("Do logowania potrzebny jest identyfikator aplikacji Azure (Client ID).");
                    ui.weak("Instrukcja krok po kroku jest w README projektu (sekcja „Logowanie Microsoft”).");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut app.accounts_ui.client_id_input)
                                .hint_text(super::style::hint("00000000-0000-0000-0000-000000000000"))
                                .desired_width(300.0),
                        );
                        let valid = looks_like_guid(&app.accounts_ui.client_id_input);
                        if ui.add_enabled(valid, egui::Button::new("Zapisz")).clicked() {
                            app.settings.msa_client_id = app.accounts_ui.client_id_input.trim().to_string();
                            let _ = app.settings.save(&app.paths);
                            app.toast(ToastKind::Success, "Zapisano Client ID");
                        }
                    });
                }
                None => {
                    if ui
                        .add(super::style::primary("🔑 Zaloguj się kontem Microsoft").min_size(egui::vec2(0.0, 34.0)))
                        .clicked()
                    {
                        start_login(app);
                    }
                }
                Some(LoginStage::Requesting(_)) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Łączenie z Microsoftem…");
                    });
                }
                Some(LoginStage::Waiting { code, .. }) => {
                    let (uri, user_code) = (code.verification_uri.clone(), code.user_code.clone());
                    ui.label("1. Otwórz stronę logowania Microsoft:");
                    ui.horizontal(|ui| {
                        ui.hyperlink(&uri);
                        if ui.small_button("Otwórz").clicked() {
                            let _ = widgets::open_in_system(&uri);
                        }
                    });
                    ui.label("2. Wpisz ten kod:");
                    widgets::copyable_code(ui, &user_code, 26.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Czekam na zalogowanie w przeglądarce…");
                        if ui.button("Anuluj").clicked() {
                            app.accounts_ui.cancel.store(true, Ordering::Relaxed);
                        }
                    });
                }
                Some(LoginStage::Failed(e)) => {
                    let e = e.clone();
                    ui.colored_label(theme::RED, egui::RichText::new(&e));
                    if e.contains("aka.ms/mce-reviewappid") {
                        ui.hyperlink_to("Otwórz formularz zgłoszenia aplikacji", "https://aka.ms/mce-reviewappid");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Spróbuj ponownie").clicked() {
                            start_login(app);
                        }
                        if ui.button("Zamknij").clicked() {
                            app.accounts_ui.login = None;
                        }
                    });
                }
            }

            // ------------------------------------------------ offline
            ui.add_space(8.0);
            ui.label(RichText::new("Konto offline").font(theme::semibold(15.5)));
            if app.accounts.offline_allowed() {
                ui.weak("Dla gry w pojedynczego gracza lub w LAN pod innym nickiem.");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.accounts_ui.offline_name)
                            .hint_text(super::style::hint("Nick"))
                            .desired_width(180.0),
                    );
                    let name = app.accounts_ui.offline_name.trim().to_string();
                    let valid = auth::valid_username(&name);
                    if ui
                        .add_enabled(valid, egui::Button::new("Dodaj"))
                        .on_disabled_hover_text("Nick: 3–16 znaków, litery, cyfry i _")
                        .clicked()
                    {
                        app.accounts.upsert(Account::offline(&name));
                        let _ = app.accounts.save(&app.paths);
                        app.accounts_ui.offline_name.clear();
                        app.toast(ToastKind::Success, format!("Dodano konto offline {name}"));
                    }
                });
            } else {
                ui.weak("Dostępne po dodaniu konta Microsoft z kupionym Minecraftem.");
            }

            // ------------------------------------------------ logowanie w grze
            if app.accounts.selected().is_none() {
                ui.add_space(8.0);
                ui.label(RichText::new("Logowanie w grze (mod)").font(theme::semibold(15.5)));
                ui.weak(
                    "Gra startuje bez konta, a w menu Minecrafta logujesz się swoim kontem Microsoft \
                     przez mod In-Game Account Switcher. Na serwerach online grasz dopiero po zalogowaniu.",
                );
                match app.current().cloned() {
                    None => {
                        ui.weak("Najpierw wybierz albo utwórz profil.");
                    }
                    Some(inst) if inst.loader == mc_launcher::loaders::LoaderKind::Vanilla => {
                        ui.weak(format!(
                            "Profil „{}” jest bez modów – wybierz profil z Fabric, Quilt, Forge albo NeoForge.",
                            inst.name
                        ));
                    }
                    Some(inst) if app.has_switcher(&inst) => {
                        ui.colored_label(
                            theme::GREEN,
                            format!("✔ Mod jest w profilu „{}” – kliknij GRAJ i zaloguj się w grze.", inst.name),
                        );
                    }
                    Some(inst) => {
                        let busy = !app.misc_tasks.is_empty();
                        if ui
                            .add_enabled(
                                !busy,
                                super::style::primary(format!("+ Dodaj mod do profilu „{}”", inst.name)),
                            )
                            .on_hover_text("Pobiera In-Game Account Switcher z Modrinth")
                            .clicked()
                        {
                            app.install_account_switcher();
                        }
                    }
                }
            }
        });
    if !open {
        app.accounts_ui.open = false;
        if pending(app) {
            app.accounts_ui.cancel.store(true, Ordering::Relaxed);
        }
        if matches!(app.accounts_ui.login, Some(LoginStage::Failed(_))) {
            app.accounts_ui.login = None;
        }
    }
}

fn looks_like_guid(s: &str) -> bool {
    let s = s.trim();
    s.len() == 36
        && s.chars()
            .enumerate()
            .all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

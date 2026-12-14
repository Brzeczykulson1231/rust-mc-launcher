//! Zakładka „Konsola”: logi gry i launchera na żywo.

use eframe::egui::{self, Color32, RichText};
use mc_launcher::game::Level;

use super::{theme, App};

pub struct ConsoleState {
    pub filter: String,
    pub follow: bool,
    pub show_info: bool,
}

impl Default for ConsoleState {
    fn default() -> Self {
        Self { filter: String::new(), follow: true, show_info: true }
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.console.filter).hint_text("🔍 filtruj…").desired_width(180.0));
        ui.checkbox(&mut app.console.follow, "Przewijaj na bieżąco");
        ui.checkbox(&mut app.console.show_info, "Pokaż INFO");
        if ui.button("📋 Kopiuj wszystko").clicked() {
            let text: String = app.game_log.lock().unwrap().iter().map(|l| format!("{}\n", l.text)).collect();
            ui.ctx().copy_text(text);
        }
        if ui.button("🧹 Wyczyść").clicked() {
            app.game_log.lock().unwrap().clear();
        }
        if let Some(inst) = app.current() {
            let logs = inst.game_dir().join("logs");
            let crashes = inst.game_dir().join("crash-reports");
            if ui.button("📁 Logi").clicked() {
                app.open_path(&logs);
            }
            if ui.button("📁 Raporty crashy").clicked() {
                app.open_path(&crashes);
            }
        }
        if let Some(g) = &mut app.game {
            if ui.button(RichText::new("■ Zatrzymaj grę").color(theme::RED)).clicked() {
                g.kill();
            }
        }
    });
    ui.separator();

    let filter = app.console.filter.to_lowercase();
    let lines: Vec<(Level, String)> = app
        .game_log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| app.console.show_info || l.level != Level::Info)
        .filter(|l| filter.is_empty() || l.text.to_lowercase().contains(&filter))
        .map(|l| (l.level, l.text.clone()))
        .collect();

    let dark = ui.visuals().dark_mode;
    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(6)
        .inner_margin(6)
        .show(ui, |ui| {
            if lines.is_empty() {
                ui.weak("Tu pojawią się logi gry po jej uruchomieniu.");
            }
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .stick_to_bottom(app.console.follow)
                .show_rows(ui, row_h, lines.len(), |ui, range| {
                    for (level, text) in &lines[range] {
                        let color = match level {
                            Level::Error => theme::RED,
                            Level::Warn => theme::YELLOW,
                            Level::Launcher => theme::BLUE,
                            Level::Info => {
                                if dark {
                                    Color32::from_gray(200)
                                } else {
                                    Color32::from_gray(40)
                                }
                            }
                        };
                        ui.add(egui::Label::new(RichText::new(text).monospace().color(color)).extend());
                    }
                });
        });
}

//! Aba "Sobre" (SPEC-0035 seção 8): identidade do Rask e o estado da atualização; e o bloco
//! Atualizações da aba Configurações (SPEC-0045 seção 8).
use super::application::UpdateView;
use super::domain::{AppVersion, UpdateMode, UpdateState};
use crate::shared_kernel::{Preferences, save_preference, theme};
use chrono::TimeZone;
use eframe::egui;

pub const DESCRIPTION: &str = "Debugger desktop para apps React Native. Encontra o app pelo Metro e inspeciona o que ele executa (console, requisições, CPU e memória) sem exigir mudança no código do app. Nenhum dado do app inspecionado sai da sua máquina.";
pub const RESTART_WARNING: &str = "Reiniciar encerra as sessões de debug conectadas.";
pub const CHECK: &str = "Buscar atualizações";
pub const RESTART: &str = "Reiniciar agora";
/// Spoken with the "Sobre" item when its amber dot shows.
pub const NAV_HINT: &str = "versão nova instalada";
pub const NAV_AVAILABLE: &str = "versão nova disponível";
const MODE_SECTION: &str = "update";
const MODE_KEY: &str = "mode";

/// Label and explanation of each mode in Configurações (SPEC-0045 section 8).
pub fn mode_text(mode: UpdateMode) -> (&'static str, &'static str) {
    match mode {
        UpdateMode::Automatic => {
            ("Automática", "Busca ao abrir o Rask e instala a versão nova. Ela vale quando você reiniciar.")
        }
        UpdateMode::AskFirst => {
            ("Perguntar antes de instalar", "Busca ao abrir e avisa na aba Sobre. Nada é baixado sem você pedir.")
        }
        UpdateMode::Manual => (
            "Só quando eu pedir",
            "O Rask só consulta o GitHub quando você clica em Buscar atualizações, na aba Sobre.",
        ),
    }
}

fn mode_key(mode: UpdateMode) -> &'static str {
    match mode {
        UpdateMode::Automatic => "automatic",
        UpdateMode::AskFirst => "ask_first",
        UpdateMode::Manual => "manual",
    }
}

/// The saved mode; anything missing or unknown is `Automatic`, silently (SPEC-0045 section 7).
pub fn saved_mode(prefs: Option<&Preferences>) -> UpdateMode {
    let saved = prefs.and_then(|p| p.get(MODE_SECTION, MODE_KEY));
    UpdateMode::ALL.into_iter().find(|m| saved.as_deref() == Some(mode_key(*m))).unwrap_or_default()
}

pub fn save_mode(prefs: Option<&Preferences>, mode: UpdateMode) -> Result<(), String> {
    save_preference(prefs, MODE_SECTION, MODE_KEY, mode_key(mode))
}

/// The "Atualizações" block of Configurações: one of the three modes. Returns the one clicked.
pub fn settings_block(ui: &mut egui::Ui, mode: UpdateMode) -> Option<UpdateMode> {
    theme::settings_block(ui, "Atualizações", |ui| {
        let mut picked = None;
        for (i, m) in UpdateMode::ALL.into_iter().enumerate() {
            if i > 0 {
                theme::seam(ui);
            }
            let (label, body) = mode_text(m);
            if theme::choice(ui, m == mode, label, body) && m != mode {
                picked = Some(m);
            }
        }
        picked
    })
}

/// Name and running version of the identity block (CA-14).
pub fn identity(running: AppVersion) -> (&'static str, String) {
    ("Rask", running.to_string())
}

fn local_hhmm(ms: i64) -> String {
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(|| "--:--".into(), |t| t.format("%H:%M").to_string())
}

pub fn status_line(state: &UpdateState) -> String {
    match state {
        UpdateState::Unavailable(reason) => format!("Atualização indisponível: {reason}."),
        UpdateState::Idle => "Nenhuma busca feita nesta execução.".into(),
        UpdateState::Checking => "Buscando atualizações…".into(),
        UpdateState::UpToDate { checked_at } => {
            format!("Você está na versão mais recente. Verificado às {}.", local_hhmm(*checked_at))
        }
        UpdateState::Available { release } => format!("Versão {} disponível.", release.version),
        UpdateState::Installing { version } => format!("Instalando a versão {version}…"),
        UpdateState::ReadyToRestart { version } => format!("Versão {version} instalada. Reinicie o Rask para usar."),
        UpdateState::Failed { reason, .. } => format!("Não foi possível atualizar: {reason}."),
    }
}

/// The block's one button.
#[derive(Debug, PartialEq, Eq)]
pub enum Button {
    Check { enabled: bool },
    Install(AppVersion),
    Restart,
}

pub fn button(state: &UpdateState) -> Option<Button> {
    match state {
        UpdateState::Unavailable(_) => None,
        UpdateState::Checking | UpdateState::Installing { .. } => Some(Button::Check { enabled: false }),
        UpdateState::ReadyToRestart { .. } => Some(Button::Restart),
        UpdateState::Available { release } => Some(Button::Install(release.version)),
        UpdateState::Idle | UpdateState::UpToDate { .. } | UpdateState::Failed { .. } => {
            Some(Button::Check { enabled: true })
        }
    }
}

/// The Restart step is pending: a new version replaced the bundle and needs a restart.
pub fn needs_restart(state: &UpdateState) -> bool {
    matches!(state, UpdateState::ReadyToRestart { .. })
}

/// The amber dot on the "Sobre" item and what it says: a version found or installed by the check
/// on open is seen without the tab (SPEC-0035 CA-07, SPEC-0045 CA-03).
pub fn nav_badge(state: &UpdateState) -> Option<&'static str> {
    match state {
        UpdateState::ReadyToRestart { .. } => Some(NAV_HINT),
        UpdateState::Available { .. } => Some(NAV_AVAILABLE),
        _ => None,
    }
}

pub fn restart_warning(state: &UpdateState, sessions_connected: bool) -> Option<&'static str> {
    (needs_restart(state) && sessions_connected).then_some(RESTART_WARNING)
}

#[derive(Debug, PartialEq, Eq)]
pub enum AboutAction {
    Check,
    Install,
    Restart,
}

/// Draws the tab; returns the button pressed, if any.
pub fn show(ui: &mut egui::Ui, view: &UpdateView, sessions_connected: bool) -> Option<AboutAction> {
    theme::reading_column(ui, |ui| {
        // One panel cut by a seam (ADR-0012): who the app is, then whether it is current.
        theme::panel()
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                identity_block(ui, view.running);
                theme::seam(ui);
                updates_block(ui, &view.state, sessions_connected)
            })
            .inner
    })
}

fn identity_block(ui: &mut egui::Ui, running: AppVersion) {
    let (name, version) = identity(running);
    egui::Frame::new().inner_margin(egui::Margin::same(24)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            ui.add(theme::app_icon(64.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add_space(4.0); // the name's cap height meets the icon's visible top, inside its margin
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(egui::RichText::new(name).size(20.0).strong().color(theme::HEADING));
                    version_tag(ui, version);
                });
                let body = egui::RichText::new(DESCRIPTION).size(13.0).line_height(Some(20.0)).color(theme::TEXT_SOFT);
                ui.add(egui::Label::new(body).wrap());
            });
        });
    });
}

/// The running version as an identifier tag, like the session tag in the title bar, set in mono.
fn version_tag(ui: &mut egui::Ui, version: String) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_STRONG))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CHIP))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| ui.label(theme::mono(version).color(theme::TEXT_SOFT)));
}

/// Glyph and ink of each state. The glyph carries the state with the colour, never the colour alone;
/// no glyph means work in progress, drawn as a spinner in the same slot.
fn tone(state: &UpdateState) -> (Option<(theme::Icon, egui::Color32)>, egui::Color32) {
    match state {
        UpdateState::Checking | UpdateState::Installing { .. } => (None, theme::TEXT_SOFT),
        UpdateState::UpToDate { .. } => (Some((theme::Icon::Check, theme::GREEN)), theme::TEXT),
        UpdateState::ReadyToRestart { .. } => (Some((theme::Icon::Check, theme::GREEN)), theme::HEADING),
        UpdateState::Available { .. } => (Some((theme::Icon::Download, theme::ACCENT)), theme::HEADING),
        UpdateState::Failed { .. } => (Some((theme::Icon::Alert, theme::RED)), theme::RED),
        UpdateState::Unavailable(_) | UpdateState::Idle => (Some((theme::Icon::Info, theme::MUTED)), theme::TEXT_SOFT),
    }
}

fn updates_block(ui: &mut egui::Ui, state: &UpdateState, sessions_connected: bool) -> Option<AboutAction> {
    let mut action = None;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.multiply_opacity(state_fade(ui, state));
        // The action sits at the right edge first; the title and the status line wrap in what is left.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if let Some(button) = button(state) {
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    ui.add_space(6.0); // centres the 28pt control on the two text lines beside it
                    action = action_button(ui, button);
                });
                ui.add_space(24.0);
            }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(theme::title("Atualizações"));
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (glyph, ink) = tone(state);
                    let slot = ui.allocate_exact_size(egui::vec2(14.0, 18.0), egui::Sense::hover()).0;
                    let slot = egui::Rect::from_center_size(slot.center(), egui::vec2(14.0, 14.0));
                    match glyph {
                        Some((icon, color)) => icon.image(14.0, color).paint_at(ui, slot),
                        None => {
                            ui.put(slot, egui::Spinner::new().size(14.0).color(theme::MUTED));
                        }
                    }
                    let line = egui::RichText::new(status_line(state)).size(13.0).line_height(Some(18.0)).color(ink);
                    ui.add(egui::Label::new(line).wrap());
                });
            });
        });
        if let Some(warning) = restart_warning(state, sessions_connected) {
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(egui::RichText::new(warning).size(12.0).color(theme::WARN));
                ui.add(theme::Icon::Alert.image(12.0, theme::WARN));
            });
        }
    });
    action
}

fn action_button(ui: &mut egui::Ui, button: Button) -> Option<AboutAction> {
    match button {
        Button::Restart => {
            ui.add(theme::primary_button(RESTART, theme::Icon::Check)).clicked().then_some(AboutAction::Restart)
        }
        Button::Install(version) => {
            let label = install_label(version);
            ui.add(theme::primary_button(&label, theme::Icon::Download)).clicked().then_some(AboutAction::Install)
        }
        Button::Check { enabled } => ui
            .add_enabled(enabled, egui::Button::new(egui::RichText::new(CHECK).size(12.0)))
            .clicked()
            .then_some(AboutAction::Check),
    }
}

pub fn install_label(version: AppVersion) -> String {
    format!("Instalar {version}")
}

/// When the status row's fade starts: at a change seen happening, never when the tab comes into view
/// (screens do not animate, ADR-0012). `before` is the state last drawn and when its fade began.
fn fade_start<K: PartialEq>(before: Option<(K, f64)>, kind: &K, now: f64, drawn_last_frame: bool) -> f64 {
    match before {
        Some((seen, since)) if seen == *kind => since,
        _ if drawn_last_frame => now,
        _ => f64::NEG_INFINITY,
    }
}

/// Opacity of the updates block: a new state fades in over DUR_SHORT, opacity only, so it stays
/// legible with reduced motion; the old one leaves at once.
fn state_fade(ui: &egui::Ui, state: &UpdateState) -> f32 {
    type Seen = (std::mem::Discriminant<UpdateState>, f64, u64); // state, fade start, frame drawn
    let id = egui::Id::new("about_update_state");
    let (now, frame) = (ui.input(|i| i.time), ui.ctx().cumulative_frame_nr());
    let kind = std::mem::discriminant(state);
    let before = ui.data(|d| d.get_temp::<Seen>(id));
    let drawn_last_frame = before.is_some_and(|(.., f)| frame <= f + 1);
    let since = fade_start(before.map(|(k, s, _)| (k, s)), &kind, now, drawn_last_frame);
    ui.data_mut(|d| d.insert_temp(id, (kind, since, frame)));
    let t = ((now - since) as f32 / theme::DUR_SHORT).clamp(0.0, 1.0);
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    theme::EASE_OUT(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: AppVersion = AppVersion { major: 0, minor: 2, patch: 0 };

    #[test]
    fn spec_0039_ca_09_the_collapsed_about_item_tells_of_a_ready_update() {
        assert_eq!(theme::nav_hint("Sobre", Some(NAV_HINT)), "Sobre, versão nova instalada");
        assert_eq!(theme::nav_hint("Sobre", None), "Sobre");
    }

    #[test]
    fn spec_0035_ca_14_identity_shows_rask_the_cargo_version_and_the_description() {
        let running = AppVersion::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert_eq!(identity(running), ("Rask", env!("CARGO_PKG_VERSION").to_string()));
        assert!(DESCRIPTION.starts_with("Debugger desktop para apps React Native."));
        assert!(DESCRIPTION.ends_with("Nenhum dado do app inspecionado sai da sua máquina."));
    }

    #[test]
    fn spec_0035_ca_13_restart_warning_only_with_connected_sessions() {
        let ready = UpdateState::ReadyToRestart { version: V };
        assert_eq!(restart_warning(&ready, true), Some("Reiniciar encerra as sessões de debug conectadas."));
        assert_eq!(restart_warning(&ready, false), None);
        assert_eq!(restart_warning(&UpdateState::Idle, true), None);
    }

    #[test]
    fn spec_0035_ca_07_ready_to_restart_offers_restart_and_marks_the_nav_item() {
        let ready = UpdateState::ReadyToRestart { version: V };
        assert_eq!(button(&ready), Some(Button::Restart));
        assert!(needs_restart(&ready));
        assert_eq!(status_line(&ready), "Versão 0.2.0 instalada. Reinicie o Rask para usar.");
        for other in [UpdateState::Idle, UpdateState::Checking, UpdateState::Installing { version: V }] {
            assert!(!needs_restart(&other));
        }
    }

    fn prefs_with(name: &str, content: Option<&str>) -> (Preferences, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rask-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        if let Some(c) = content {
            std::fs::write(&path, c).unwrap();
        }
        (Preferences::new(path.clone()), path)
    }

    #[test]
    fn spec_0045_ca_01_the_saved_mode_and_its_default() {
        assert_eq!(saved_mode(None), UpdateMode::Automatic);
        for (name, content, want) in [
            ("none", None, UpdateMode::Automatic),
            ("xyz", Some(r#"{"update": {"mode": "xyz"}}"#), UpdateMode::Automatic),
            ("ask", Some(r#"{"update": {"mode": "ask_first"}}"#), UpdateMode::AskFirst),
            ("manual", Some(r#"{"update": {"mode": "manual"}}"#), UpdateMode::Manual),
        ] {
            let (prefs, _) = prefs_with(name, content);
            assert_eq!(saved_mode(Some(&prefs)), want, "{name}");
        }
    }

    #[test]
    fn spec_0045_ca_08_saving_the_mode_keeps_the_other_fields() {
        let (prefs, path) = prefs_with("save", Some(r#"{"metro": {"port": "8082"}}"#));
        for mode in UpdateMode::ALL {
            save_mode(Some(&prefs), mode).unwrap();
            let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(doc["update"]["mode"], mode_key(mode));
            assert_eq!(doc["metro"]["port"], "8082");
            assert_eq!(saved_mode(Some(&prefs)), mode);
        }
    }

    #[test]
    fn spec_0045_section_8_the_three_modes_say_what_they_do() {
        let labels: Vec<_> = UpdateMode::ALL.into_iter().map(|m| mode_text(m).0).collect();
        assert_eq!(labels, ["Automática", "Perguntar antes de instalar", "Só quando eu pedir"]);
        assert!(mode_text(UpdateMode::AskFirst).1.contains("Nada é baixado sem você pedir."));
    }

    #[test]
    fn spec_0045_ca_03_an_available_version_offers_its_install_and_marks_the_nav_item() {
        let release = crate::contexts::update::domain::PublishedRelease {
            version: V,
            dmg_url: "https://example.test/Rask-0.2.0.dmg".into(),
            sha256: "ab".into(),
        };
        let available = UpdateState::Available { release };
        assert_eq!(status_line(&available), "Versão 0.2.0 disponível.");
        assert_eq!(button(&available), Some(Button::Install(V)));
        assert_eq!(install_label(V), "Instalar 0.2.0");
        assert_eq!(nav_badge(&available), Some("versão nova disponível"));
        assert_eq!(theme::nav_hint("Sobre", nav_badge(&available)), "Sobre, versão nova disponível");
        assert_eq!(nav_badge(&UpdateState::ReadyToRestart { version: V }), Some(NAV_HINT));
        assert_eq!(nav_badge(&UpdateState::Idle), None);
        assert_eq!(restart_warning(&available, true), None);
    }

    #[test]
    fn status_fade_starts_only_at_a_change_seen_happening() {
        assert_eq!(fade_start(Some((1, 3.0)), &1, 9.0, true), 3.0); // same state: the fade goes on
        assert_eq!(fade_start(Some((1, 3.0)), &2, 9.0, true), 9.0); // changed on screen: fades in now
        assert_eq!(fade_start(Some((1, 3.0)), &2, 9.0, false), f64::NEG_INFINITY); // changed off screen
        assert_eq!(fade_start(None, &1, 9.0, false), f64::NEG_INFINITY); // the tab opens at rest
    }

    #[test]
    fn spec_0035_section_8_status_lines_and_buttons() {
        let unavailable = UpdateState::Unavailable("sem permissão para escrever em /Applications".into());
        assert_eq!(
            status_line(&unavailable),
            "Atualização indisponível: sem permissão para escrever em /Applications."
        );
        assert_eq!(button(&unavailable), None);
        assert_eq!(status_line(&UpdateState::Idle), "Nenhuma busca feita nesta execução.");
        assert_eq!(button(&UpdateState::Checking), Some(Button::Check { enabled: false }));
        assert_eq!(status_line(&UpdateState::Installing { version: V }), "Instalando a versão 0.2.0…");
        assert_eq!(button(&UpdateState::Installing { version: V }), Some(Button::Check { enabled: false }));
        let up = status_line(&UpdateState::UpToDate { checked_at: 0 });
        assert!(up.starts_with("Você está na versão mais recente. Verificado às ") && up.ends_with('.'), "{up}");
        let failed = UpdateState::Failed { reason: "sem conexão com o GitHub".into(), at: 0 };
        assert_eq!(status_line(&failed), "Não foi possível atualizar: sem conexão com o GitHub.");
        assert_eq!(button(&failed), Some(Button::Check { enabled: true }));
    }
}

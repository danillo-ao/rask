//! Painel do debug console (SPEC-0003 e SPEC-0011 seção 8).
use super::application::{ConsoleService, ConsoleView, EvaluationView, Expansion, LogExport};
use super::domain::{EvaluationState, LogEntry, LogFileSink, LogFileState, LogLevel, LogSource, StructuredValue};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use serde_json::{Map, Value};
use std::sync::Arc;

pub const EMPTY: &str = "Nenhuma saída ainda.";
pub const NO_MATCH: &str = "Nenhuma entrada corresponde aos filtros.";
pub const OBJECT_UNAVAILABLE: &str = "objeto não está mais disponível";
const ROW_HEIGHT: f32 = 26.0;
/// Fits "[exception]" in SF Mono.
const SOURCE_COLUMN: f32 = 84.0;
/// How long "Copiado" replaces "Copiar" after a copy, in seconds.
const COPIED_FEEDBACK: f64 = 1.5;

/// "N entradas · M erros" (errors = the `error` level).
pub fn status_line(view: &ConsoleView) -> String {
    let errors = view.level_counts.iter().find(|(l, _)| *l == LogLevel::Error).map_or(0, |(_, n)| *n);
    format!("{} entradas · {} erros", group_digits(view.total_count as u64), group_digits(errors as u64))
}

fn chip_color(l: LogLevel) -> egui::Color32 {
    match l {
        LogLevel::Warning => theme::WARN,
        LogLevel::Error => theme::RED,
        _ => theme::TAG_TEXT,
    }
}

/// `1.204` (pt-BR digit grouping).
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Line under "Salvar em disco" (SPEC-0029 section 8).
pub fn log_file_status(s: &LogFileSink) -> String {
    match s.state() {
        LogFileState::Failed(reason) => format!("Gravação parou: {reason}"),
        _ => format!("{} entradas gravadas", group_digits(s.written_count())),
    }
}

/// End message of "Exportar".
pub fn export_status(e: &LogExport) -> String {
    match e {
        LogExport::Running => "Exportando…".into(),
        LogExport::Done { path, .. } => format!("Log exportado em {}", path.display()),
        LogExport::Failed(reason) => format!("Falha ao exportar log: {reason}"),
    }
}

/// Details as JSON for "Copiar"; objects become their preview text.
pub fn details_json(v: &StructuredValue) -> Value {
    match v {
        StructuredValue::Text(t) => Value::String(t.clone()),
        StructuredValue::Object { preview, .. } => Value::String(preview.clone()),
        StructuredValue::Fields(f) => {
            Value::Object(f.iter().map(|(k, v)| (k.clone(), details_json(v))).collect::<Map<_, _>>())
        }
    }
}

fn copy_text(e: &LogEntry) -> String {
    match &e.details {
        Some(d) => format!("{}\n{}", e.message, serde_json::to_string_pretty(&details_json(d)).unwrap_or_default()),
        None => e.message.clone(),
    }
}

/// `HH:MM:SS.mmm` in local time.
pub fn format_time(ms: i64) -> String {
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S%.3f").to_string())
}

fn level_color(l: LogLevel) -> egui::Color32 {
    match l {
        LogLevel::Error => theme::RED,
        LogLevel::Warning => theme::WARN,
        LogLevel::Info | LogLevel::Log => theme::TEXT,
        LogLevel::Debug => theme::MUTED,
    }
}

/// Origin tag colour: the level's, except plain info lines that keep the artifact's blue.
fn source_color(e: &LogEntry) -> egui::Color32 {
    match e.level {
        LogLevel::Info | LogLevel::Log => theme::BLUE,
        l => level_color(l),
    }
}

fn level_background(l: LogLevel) -> egui::Color32 {
    match l {
        LogLevel::Error => theme::ERR_BG,
        LogLevel::Warning => theme::WARN_BG,
        _ => egui::Color32::TRANSPARENT,
    }
}

/// First line only, for the one-line row.
fn summary(e: &LogEntry) -> &str {
    e.message.lines().next().unwrap_or("")
}

#[derive(Default)]
pub struct ConsolePanel {
    text: String,
    input: String,
    selected: Option<u64>,
    /// Sequence of the entry last copied and when (egui time).
    copied: Option<(u64, f64)>,
}

impl ConsolePanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: Option<&SessionId>) {
        let Some(id) = id else {
            ui.label(EMPTY);
            return;
        };
        let view = svc.view(id);
        let mut filter = view.filter.clone();
        theme::tool_bar(ui, "console_filters", |ui| {
            // Right group first, so the filters wrap in the width left over instead of running under it.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if theme::icon_button(ui, theme::Icon::Trash, "Limpar").clicked() {
                    svc.clear(id);
                    self.selected = None;
                }
                let running = view.export == Some(LogExport::Running);
                let export = egui::Button::new(egui::RichText::new("Exportar").size(12.0));
                if ui.add_enabled(!view.entries.is_empty() && !running, export).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("rask.log")
                        .add_filter("Texto", &["log"])
                        .add_filter("JSON Lines", &["jsonl"])
                        .save_file()
                {
                    let (svc, id) = (svc.clone(), id.clone());
                    tokio::spawn(async move { svc.export(&id, path).await });
                }
                if let Some(e) = &view.export {
                    let color = if matches!(e, LogExport::Failed(_)) { theme::RED } else { theme::MUTED };
                    ui.label(theme::small(export_status(e)).color(color));
                }
                theme::search_field(ui, &mut self.text, "Filtrar texto", 200.0);
                filter.text.clone_from(&self.text);
                ui.label(theme::muted(format!("{} de {}", view.entries.len(), view.total_count)));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                    let all = filter.min_level == LogLevel::Debug;
                    if theme::chip(ui, format!("Tudo {}", group_digits(view.total_count as u64)), all) {
                        filter.min_level = LogLevel::Debug;
                    }
                    // "Tudo" already starts at debug, so its own chip would repeat it.
                    for (level, n) in view.level_counts.iter().filter(|(l, _)| *l != LogLevel::Debug) {
                        let on = filter.min_level == *level;
                        let label = format!("{} {}", level.label(), group_digits(*n as u64));
                        if theme::chip_tinted(ui, label, on, chip_color(*level)) {
                            filter.min_level = *level;
                        }
                    }
                    ui.add_space(4.0);
                    for s in LogSource::ALL {
                        let on = filter.sources.contains(&s);
                        if theme::chip(ui, s.name(), on) {
                            if on {
                                filter.sources.remove(&s)
                            } else {
                                filter.sources.insert(s)
                            };
                        }
                    }
                    if view.dropped_count > 0 {
                        let text = format!("{} entradas antigas descartadas", view.dropped_count);
                        ui.label(theme::muted(text).color(theme::WARN));
                    }
                });
            });
        });
        egui::SidePanel::left("console_facets")
            .resizable(false)
            .exact_width(200.0)
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(12, 12)))
            .show_inside(ui, |ui| log_file(ui, svc, id, view.log_file.as_ref()));
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        egui::TopBottomPanel::bottom("console_status")
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(16, 4)))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                ui.label(theme::small(status_line(&view)).color(theme::MUTED));
            });
        egui::TopBottomPanel::bottom("console_eval")
            .frame(theme::bar(theme::WELL, egui::Margin::symmetric(16, 10)))
            .show_separator_line(true)
            .show_inside(ui, |ui| self.eval_box(ui, svc, id));
        let selected = view.entries.iter().find(|e| Some(e.sequence) == self.selected).cloned();
        if let Some(e) = &selected {
            egui::SidePanel::right("log_detail")
                .resizable(true)
                .default_width(380.0)
                .frame(theme::bar(theme::SURFACE, egui::Margin::symmetric(16, 12)))
                .show_inside(ui, |ui| self.detail(ui, svc, id, e));
        }
        if view.entries.is_empty() {
            theme::empty_state_with(
                ui,
                Some(theme::Icon::Terminal),
                if view.total_count == 0 { EMPTY } else { NO_MATCH },
                "",
            );
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false; 2]).stick_to_bottom(true).show_rows(
            ui,
            ROW_HEIGHT,
            view.entries.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for e in &view.entries[range] {
                    let on = Some(e.sequence) == self.selected;
                    let fill = if on { theme::SELECTED } else { level_background(e.level) };
                    let color = level_color(e.level);
                    let r = egui::Frame::new()
                        .fill(fill)
                        .inner_margin(egui::Margin::symmetric(16, 0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_height(ROW_HEIGHT);
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.label(theme::mono(format_time(e.timestamp)).color(theme::MUTED));
                                ui.add_sized(
                                    [SOURCE_COLUMN, ROW_HEIGHT],
                                    egui::Label::new(
                                        theme::mono(format!("[{}]", e.source.name())).color(source_color(e)),
                                    )
                                    .truncate(),
                                );
                                if e.expandable() {
                                    ui.add(theme::Icon::ChevronRight.image(12.0, theme::MUTED));
                                }
                                ui.add(egui::Label::new(theme::mono(summary(e)).color(color)).truncate());
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    theme::row_line(ui, r.rect);
                    if r.clicked() {
                        self.selected = if on { None } else { Some(e.sequence) };
                    }
                }
            },
        );
    }

    fn detail(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, e: &LogEntry) {
        let now = ui.input(|i| i.time);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::title("Detalhes"));
                ui.label(theme::small(format_time(e.timestamp)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let copied = self.copied.is_some_and(|(seq, at)| seq == e.sequence && now - at < COPIED_FEEDBACK);
                    let label = if copied { "Copiado" } else { "Copiar" };
                    if ui.button(label).on_hover_text("Copia a mensagem e os detalhes em JSON").clicked() {
                        ui.ctx().copy_text(copy_text(e));
                        self.copied = Some((e.sequence, now));
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED_FEEDBACK));
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(theme::mono(&e.message));
            if let Some(err) = &e.error {
                ui.label(theme::mono(err).color(theme::RED));
            }
            for f in &e.stack_trace {
                ui.label(theme::mono(f).color(theme::MUTED));
            }
            if let Some(StructuredValue::Fields(fields)) = &e.details {
                ui.add_space(8.0);
                for (name, value) in fields {
                    field(ui, svc, id, name, value, e.sequence);
                }
            }
        });
    }
}

/// "Arquivo" section: the "Salvar em disco" switch (SPEC-0029 section 8).
fn log_file(ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, sink: Option<&LogFileSink>) {
    ui.label(theme::small("Arquivo"));
    let on = sink.is_some_and(LogFileSink::is_active);
    if theme::switch(ui, on, "Salvar em disco") {
        if on {
            svc.stop_log_file(id);
        } else if let Some(path) = rfd::FileDialog::new()
            .set_file_name("rask.log")
            .add_filter("Texto", &["log"])
            .add_filter("JSON Lines", &["jsonl"])
            .save_file()
        {
            svc.start_log_file(id, path);
        }
    }
    if let Some(s) = sink.filter(|s| *s.state() != LogFileState::Closed) {
        ui.add(egui::Label::new(theme::small(s.path.display().to_string()).color(theme::MUTED)).truncate());
        let failed = matches!(s.state(), LogFileState::Failed(_));
        ui.label(theme::small(log_file_status(s)).color(if failed { theme::RED } else { theme::TEXT_SOFT }));
    }
    ui.add_space(12.0);
}

/// One name/value pair of the details tree; objects expand on demand.
fn field(ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, name: &str, value: &StructuredValue, salt: u64) {
    match value {
        StructuredValue::Text(t) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::mono(format!("{name}:")).color(theme::MUTED));
                ui.label(theme::mono(t));
            });
        }
        StructuredValue::Fields(fields) => {
            egui::CollapsingHeader::new(theme::mono(name)).id_salt((salt, name)).show(ui, |ui| {
                for (n, v) in fields {
                    field(ui, svc, id, n, v, salt);
                }
            });
        }
        StructuredValue::Object { id: object_id, preview } => {
            let header = egui::CollapsingHeader::new(
                egui::RichText::new(format!("{name}: {preview}")).monospace().color(theme::BLUE),
            )
            .id_salt((salt, name, object_id.as_str()));
            header.show(ui, |ui| match svc.expansion(id, object_id) {
                None => {
                    let (svc, id, obj) = (svc.clone(), id.clone(), object_id.clone());
                    tokio::spawn(async move { svc.expand_object(&id, &obj).await });
                    ui.label(theme::muted("carregando…"));
                }
                Some(Expansion::Loading) => {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                    ui.label(theme::muted("carregando…"));
                }
                Some(Expansion::Unavailable) => {
                    ui.label(theme::muted(OBJECT_UNAVAILABLE));
                }
                Some(Expansion::Loaded(fields)) if fields.is_empty() => {
                    ui.label(theme::muted("sem campos"));
                }
                Some(Expansion::Loaded(fields)) => {
                    for (n, v) in &fields {
                        field(ui, svc, id, n, v, salt);
                    }
                }
            });
        }
    }
}

impl ConsolePanel {
    fn eval_box(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId) {
        let evals: Vec<EvaluationView> = svc.evaluations(id);
        for e in evals.iter().rev().take(5).rev() {
            ui.label(theme::mono(format!("> {}", e.expression)).color(theme::BLUE));
            match e.state {
                EvaluationState::Running => ui.label(theme::muted("…")),
                EvaluationState::Succeeded => ui.label(theme::mono(e.result_text.as_deref().unwrap_or(""))),
                EvaluationState::Failed => {
                    ui.label(theme::mono(e.error_text.as_deref().unwrap_or("")).color(theme::RED))
                }
            };
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(theme::mono(">").color(theme::BLUE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::tag(ui, "Enter para executar", theme::TAG_TEXT);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.eval_input(ui, svc, id));
            });
        });
    }

    fn eval_input(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId) {
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.input)
                .hint_text("Avalie uma expressão JavaScript no app")
                .font(egui::TextStyle::Monospace)
                .frame(false)
                .desired_width(f32::INFINITY),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.input.trim().is_empty() {
            let (svc, id, expr) = (svc.clone(), id.clone(), std::mem::take(&mut self.input));
            tokio::spawn(async move { svc.evaluate(&id, &expr).await });
            r.request_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0011_ca_05_copy_has_the_message_and_details_as_json() {
        let d = StructuredValue::Fields(vec![("user".into(), StructuredValue::Text("a".into()))]);
        assert_eq!(details_json(&d), serde_json::json!({"user": "a"}));
    }

    #[test]
    fn spec_0029_status_texts() {
        assert_eq!(group_digits(1204), "1.204");
        assert_eq!(group_digits(25_000_000), "25.000.000");
        assert_eq!(group_digits(7), "7");
        let done = LogExport::Done { path: "/tmp/a.log".into(), count: 3 };
        assert_eq!(export_status(&done), "Log exportado em /tmp/a.log");
        let (mut s, _) = LogFileSink::new(SessionId("s".into()), "/tmp/a.log".into());
        s.record_written(1204);
        assert_eq!(log_file_status(&s), "1.204 entradas gravadas");
        s.fail("disco cheio".into());
        assert_eq!(log_file_status(&s), "Gravação parou: disco cheio");
    }

    #[test]
    fn spec_0030_ca_05_status_line_counts_entries_and_errors() {
        let view = ConsoleView {
            total_count: 1204,
            level_counts: vec![(LogLevel::Log, 1195), (LogLevel::Error, 9)],
            ..Default::default()
        };
        assert_eq!(status_line(&view), "1.204 entradas · 9 erros");
    }
}

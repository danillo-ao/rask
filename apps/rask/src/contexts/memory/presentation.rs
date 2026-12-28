//! Painel do monitor de memória (SPEC-0006 seção 8, SPEC-0008), no sistema visual do artefato de referência (ADR-0010).
use super::application::{MemoryService, MemoryView, POLL_INTERVAL};
use super::domain::{GcEvent, MemorySample, Millis};
use crate::shared_kernel::{SessionId, now_ms, theme};
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

const WINDOWS_S: [(i64, &str); 3] = [(60, "1 min"), (300, "5 min"), (600, "10 min")];
const CHART_HEIGHT: f32 = 220.0;
/// The chart's right edge trails the wall clock by a bit more than one poll, so each new
/// sample slides in from the edge instead of the whole window jumping when it lands.
/// Pixels at each side of the plot where series are drawn but clipped away, so points entering on the
/// right and leaving on the left are never seen being created or dropped.
const CHART_EDGE_HIDDEN: f32 = 32.0;
/// Width of the soft fade into the panel at each side of the plot.
const CHART_FADE: f32 = 28.0;
const CHART_LAG_MS: i64 = POLL_INTERVAL.as_millis() as i64 * 3 / 2;
/// SPEC-0008: GCs this close to the inspected sample are listed in its tooltip.
const GC_NEAR_MS: Millis = 1_000;

/// SPEC-0008: the sample closest to `t` (ties go to the older one), by binary search over the
/// time-ordered samples, so hovering the 10 min window stays O(log n) per frame.
pub fn nearest_sample(samples: &[MemorySample], t: Millis) -> Option<&MemorySample> {
    let i = samples.partition_point(|s| s.timestamp < t);
    match (i.checked_sub(1).map(|j| &samples[j]), samples.get(i)) {
        (Some(before), Some(after)) => Some(if t - before.timestamp <= after.timestamp - t { before } else { after }),
        (before, after) => before.or(after),
    }
}

pub fn format_mb(bytes: i64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn format_clock(ms: Millis) -> String {
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S").to_string())
}

type Series = (&'static str, egui::Color32, fn(&MemorySample) -> Option<i64>);

const SERIES: [Series; 2] =
    [("Heap", theme::CHART_BLUE, |s| Some(s.heap_usage)), ("Capacidade", theme::MUTED, |s| Some(s.heap_capacity))];

pub struct MemoryPanel {
    window_s: i64,
    /// While set, the chart stops following new samples (sampling goes on).
    paused_at: Option<Millis>,
    /// Timestamp of the sample pinned by a click on the chart (SPEC-0008 `inspected`).
    pinned: Option<Millis>,
}

impl Default for MemoryPanel {
    fn default() -> Self {
        Self { window_s: 60, paused_at: None, pinned: None }
    }
}

impl MemoryPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId) {
        let view = svc.view(id);
        theme::tool_bar(ui, "memory_bar", |ui| self.bar(ui, svc, id, &view));
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                theme::panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    self.current(ui, &view);
                    self.chart(ui, &view);
                    legend(ui, &view);
                });
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, view: &MemoryView) {
        {
            if self.paused_at.is_some() {
                if ui.add(theme::primary_button("Retomar", theme::Icon::Play)).clicked() {
                    self.resume();
                }
            } else if theme::icon_button(ui, theme::Icon::Pause, "Pausar").clicked() {
                self.paused_at = Some(now_ms() - CHART_LAG_MS);
            }
            if ui.add_enabled(!view.busy, egui::Button::new("Forçar GC")).clicked() {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.force_gc(&id).await });
            }
            for (secs, label) in WINDOWS_S {
                if theme::chip(ui, label, self.window_s == secs) {
                    self.window_s = secs;
                }
            }
            if let Some(f) = &view.failure {
                theme::tag_on(ui, f, theme::RED, theme::ERR_BG);
            }
        }
    }

    /// Block header: title, what it measures and the current heap, set large.
    fn current(&self, ui: &mut egui::Ui, view: &MemoryView) {
        ui.horizontal(|ui| {
            ui.label(theme::title("Memória"));
            ui.label(theme::muted("heap do JavaScript"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let heap = view.samples.last().map_or("—".to_string(), |s| format_mb(s.heap_usage));
                ui.label(theme::reading(heap));
            });
        });
    }

    /// SPEC-0008: a click on the chart pins the sample nearest `t` and pauses at `end`; a click while
    /// something is pinned releases it and the chart scrolls again.
    fn click_chart(&mut self, samples: &[MemorySample], t: Millis, end: Millis) {
        if self.pinned.is_some() {
            return self.resume();
        }
        if let Some(s) = nearest_sample(samples, t) {
            self.pinned = Some(s.timestamp);
            self.paused_at = Some(end);
        }
    }

    fn resume(&mut self) {
        self.paused_at = None;
        self.pinned = None;
    }

    fn chart(&mut self, ui: &mut egui::Ui, view: &MemoryView) {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CHART_HEIGHT), egui::Sense::click());
        let painter = ui.painter_at(rect);
        if view.samples.is_empty() {
            return theme_empty(&painter, rect, "Aguardando amostras…");
        }
        let end = self.paused_at.unwrap_or_else(|| {
            ui.ctx().request_repaint(); // SPEC-0006: the window scrolls continuously, every frame
            now_ms() - CHART_LAG_MS
        });
        let start = end - self.window_s * 1000;
        // One sample past each edge keeps the lines running into the (clipped) borders.
        let first = view.samples.iter().rposition(|s| s.timestamp < start).unwrap_or(0);
        let last = view.samples.iter().position(|s| s.timestamp > end).map_or(view.samples.len(), |i| i + 1);
        let visible: Vec<&MemorySample> = view.samples[first..last].iter().collect();
        let target =
            visible.iter().flat_map(|s| SERIES.iter().filter_map(|(_, _, get)| get(s))).max().unwrap_or(1).max(1)
                as f32
                * 1.1;
        // Ease the Y scale too, so a new peak (or one leaving the window) doesn't snap the lines.
        let top = ui.ctx().animate_value_with_time(ui.id().with("memory_chart_top"), target, 0.35);
        let plot = rect.shrink2(egui::vec2(52.0, 14.0)).translate(egui::vec2(24.0, 0.0));
        let track = plot.expand2(egui::vec2(CHART_EDGE_HIDDEN, 0.0));
        let x = |t: Millis| track.left() + (t - start) as f32 / (end - start).max(1) as f32 * track.width();
        let series = painter.with_clip_rect(plot);
        let y = |v: f32| plot.bottom() - v / top * plot.height();
        for i in 0..=4 {
            let v = (top as f64 * i as f64 / 4.0) as i64;
            let yy = y(v as f32);
            painter.hline(plot.x_range(), yy, egui::Stroke::new(1.0_f32, theme::BORDER));
            painter.text(
                egui::pos2(plot.left() - 6.0, yy),
                egui::Align2::RIGHT_CENTER,
                format_mb(v),
                egui::FontId::monospace(10.0),
                theme::MUTED,
            );
        }
        for gc in view.gcs.iter().filter(|g| g.timestamp >= start && g.timestamp <= end) {
            series.vline(x(gc.timestamp), plot.y_range(), egui::Stroke::new(1.0_f32, theme::RED.gamma_multiply(0.6)));
        }
        for (label, color, get) in SERIES {
            let mut pts: Vec<egui::Pos2> =
                visible.iter().filter_map(|s| get(s).map(|v| egui::pos2(x(s.timestamp), y(v as f32)))).collect();
            // Samples land at an uneven pace (one poll plus CDP latency), so the newest one can fall
            // short of the right edge. Ease its value in and hold it flat up to the edge: the head then grows
            // smoothly instead of the line ending early and a whole segment popping in when the next sample lands.
            if let (Some(head), Some(v)) = (pts.last_mut(), visible.iter().rev().find_map(|s| get(s))) {
                head.y = y(ui.ctx().animate_value_with_time(ui.id().with(("memory_head", label)), v as f32, 0.3));
                let held = egui::pos2(head.x.max(track.right()), head.y);
                pts.push(held);
            }
            // Only the heap, the figure this chart is read for, gets an area; it fades toward the axis.
            if label == SERIES[0].0 {
                let mut mesh = egui::Mesh::default();
                for (i, p) in pts.iter().enumerate() {
                    mesh.colored_vertex(*p, color.gamma_multiply(0.22));
                    mesh.colored_vertex(egui::pos2(p.x, plot.bottom()), color.gamma_multiply(0.03));
                    if i > 0 {
                        let b = (i * 2) as u32;
                        mesh.add_triangle(b - 2, b - 1, b);
                        mesh.add_triangle(b - 1, b, b + 1);
                    }
                }
                series.add(mesh);
            }
            series.add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, color)));
        }
        series.add(theme::edge_fade(plot.with_max_x(plot.left() + CHART_FADE), true));
        series.add(theme::edge_fade(plot.with_min_x(plot.right() - CHART_FADE), false));

        // SPEC-0008: inspection. No motion here: the line follows the pointer many times a minute.
        let t_at = |px: f32| start + ((px - track.left()) / track.width() * (end - start) as f32) as Millis;
        let pointer = resp.hover_pos().filter(|p| plot.contains(*p));
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos().filter(|p| plot.contains(*p))
        {
            self.click_chart(&view.samples, t_at(p.x), end);
        }
        let Some(s) = self.pinned.or(pointer.map(|p| t_at(p.x))).and_then(|t| nearest_sample(&view.samples, t)) else {
            return;
        };
        let sx = x(s.timestamp);
        if !(plot.left()..=plot.right()).contains(&sx) {
            return;
        }
        painter.vline(sx, plot.y_range(), egui::Stroke::new(1.0_f32, theme::TEXT_SOFT));
        for (_, color, get) in SERIES {
            if let Some(v) = get(s) {
                painter.circle(egui::pos2(sx, y(v as f32)), 3.5, color, egui::Stroke::new(1.5_f32, theme::SURFACE));
            }
        }
        // Card beside the line, on whichever side has room; it stays put while pinned.
        let right_side = sx < plot.center().x;
        let (pivot, ax) =
            if right_side { (egui::Align2::LEFT_TOP, sx + 10.0) } else { (egui::Align2::RIGHT_TOP, sx - 10.0) };
        egui::Area::new(ui.id().with("memory_inspected"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(ax, plot.top()))
            .pivot(pivot)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| inspected_tooltip(ui, s, &view.gcs, self.pinned.is_some()))
            });
    }
}

fn inspected_tooltip(ui: &mut egui::Ui, s: &MemorySample, gcs: &[GcEvent], pinned: bool) {
    ui.label(theme::title(format_clock(s.timestamp)));
    egui::Grid::new("memory_tip").num_columns(3).spacing([8.0, 2.0]).show(ui, |ui| {
        for (label, color, get) in SERIES {
            theme::swatch(ui, color);
            ui.label(theme::muted(label));
            ui.label(theme::mono(get(s).map_or("—".to_string(), format_mb)));
            ui.end_row();
        }
    });
    for gc in gcs.iter().filter(|g| (g.timestamp - s.timestamp).abs() <= GC_NEAR_MS) {
        ui.label(egui::RichText::new(format!("GC às {}", format_clock(gc.timestamp))).size(12.0).color(theme::RED));
    }
    ui.label(theme::small(if pinned { "Clique no gráfico para soltar." } else { "Clique para fixar e pausar." }));
}

/// Series keys with their latest values, under the chart.
fn legend(ui: &mut egui::Ui, view: &MemoryView) {
    let last = view.samples.last();
    ui.horizontal_wrapped(|ui| {
        for (label, color, get) in SERIES {
            ui.spacing_mut().item_spacing.x = 6.0;
            theme::swatch(ui, color);
            ui.label(egui::RichText::new(label).size(12.0));
            ui.label(theme::mono(last.and_then(get).map_or("—".to_string(), format_mb)).color(theme::TEXT_SOFT));
            ui.add_space(10.0);
        }
        let gcs = view.gcs.len();
        if gcs > 0 {
            ui.label(theme::muted(format!("GC: {gcs} coletas")).color(theme::WARN));
        }
    });
}

fn theme_empty(painter: &egui::Painter, rect: egui::Rect, text: &str) {
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), theme::MUTED);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_megabytes() {
        assert_eq!(format_mb(1_572_864), "1.5 MB");
    }

    fn samples(ts: &[Millis]) -> Vec<MemorySample> {
        ts.iter().map(|&timestamp| MemorySample { timestamp, heap_usage: 1, heap_capacity: 2 }).collect()
    }

    #[test]
    fn spec_0008_ca_01_nearest_sample_picks_the_closest() {
        let s = samples(&[0, 1000, 2000]);
        assert_eq!(nearest_sample(&s, 1400).map(|s| s.timestamp), Some(1000));
        assert_eq!(nearest_sample(&s, -50).map(|s| s.timestamp), Some(0));
        assert_eq!(nearest_sample(&s, 9000).map(|s| s.timestamp), Some(2000));
    }

    #[test]
    fn spec_0008_ca_02_nearest_sample_tie_goes_to_the_older() {
        let s = samples(&[0, 1000]);
        assert_eq!(nearest_sample(&s, 500).map(|s| s.timestamp), Some(0));
    }

    #[test]
    fn spec_0008_ca_03_nearest_sample_of_nothing_is_none() {
        assert!(nearest_sample(&[], 500).is_none());
    }

    #[test]
    fn spec_0008_ca_04_click_pauses_and_pins_the_nearest_sample() {
        let mut panel = MemoryPanel::default();
        panel.click_chart(&samples(&[0, 1000, 2000]), 1700, 5000);
        assert_eq!(panel.paused_at, Some(5000));
        assert_eq!(panel.pinned, Some(2000));
    }

    #[test]
    fn spec_0008_ca_05_resume_drops_the_pin_and_scrolls_again() {
        let mut panel = MemoryPanel::default();
        let s = samples(&[0, 1000]);
        panel.click_chart(&s, 900, 5000);
        panel.resume();
        assert_eq!((panel.paused_at, panel.pinned), (None, None));
        // A second click on the chart releases the pin too (SPEC-0008 section 6).
        panel.click_chart(&s, 900, 5000);
        panel.click_chart(&s, 100, 6000);
        assert_eq!((panel.paused_at, panel.pinned), (None, None));
    }

    #[test]
    fn spec_0008_click_without_samples_is_ignored() {
        let mut panel = MemoryPanel::default();
        panel.click_chart(&[], 900, 5000);
        assert_eq!((panel.paused_at, panel.pinned), (None, None));
    }
}

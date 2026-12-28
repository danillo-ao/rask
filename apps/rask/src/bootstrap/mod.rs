//! Raiz de composição: cria os adaptadores, injeta nos casos de uso e liga o barramento.
use crate::contexts::console::application::ConsoleService;
use crate::contexts::console::infrastructure::CdpConsoleGateway;
use crate::contexts::console::presentation::ConsolePanel;
use crate::contexts::cpu_profiler::application::{CpuProfilerService, MAX_RECORDING};
use crate::contexts::cpu_profiler::infrastructure::CdpCpuGateway;
use crate::contexts::cpu_profiler::presentation::CpuPanel;
use crate::contexts::memory::application::{MemoryService, POLL_INTERVAL as MEMORY_POLL_INTERVAL};
use crate::contexts::memory::infrastructure::CdpMemoryGateway;
use crate::contexts::memory::presentation::MemoryPanel;
use crate::contexts::network::application::{NetworkService, POLL_INTERVAL};
use crate::contexts::network::infrastructure::CdpNetworkGateway;
use crate::contexts::network::presentation::NetworkPanel;
use crate::contexts::session::application::{CdpChannels, DISCOVERY_INTERVAL, SessionService, SessionsSnapshot};
use crate::contexts::session::infrastructure::{METRO_HOST, METRO_PORT, MetroClient};
use crate::contexts::session::presentation as session_ui;
use crate::contexts::session::public::SessionStatus;
use crate::contexts::update::application::UpdateService;
use crate::contexts::update::domain::AppVersion;
use crate::contexts::update::infrastructure::{BundleInstaller, GithubReleaseFeed};
use crate::contexts::update::presentation as about_ui;
use crate::shared_kernel::{AtomicFile, EventBus, LocalAppendFile, Preferences, SystemClock, data_dir, theme};
use eframe::egui;
use std::sync::Arc;
use std::time::Duration;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const REPAINT_EVERY: Duration = Duration::from_millis(100);

struct Services {
    sessions: Arc<SessionService>,
    console: Arc<ConsoleService>,
    network: Arc<NetworkService>,
    cpu: Arc<CpuProfilerService>,
    memory: Arc<MemoryService>,
    update: Arc<UpdateService>,
}

/// Wires every context to the bus and starts looking for Metro.
fn compose() -> Services {
    let bus = EventBus::default();
    let sessions =
        SessionService::new(Arc::new(MetroClient::default()), bus.clone(), HANDSHAKE_TIMEOUT, DISCOVERY_INTERVAL);
    let channels: Arc<dyn CdpChannels> = sessions.clone();
    let console = ConsoleService::new(
        Arc::new(CdpConsoleGateway::new(channels.clone())),
        Arc::new(AtomicFile),
        Arc::new(LocalAppendFile),
        bus.clone(),
    );
    let network = NetworkService::new(
        Arc::new(CdpNetworkGateway::new(channels.clone())),
        Arc::new(AtomicFile),
        bus.clone(),
        POLL_INTERVAL,
    );
    let cpu = CpuProfilerService::new(Arc::new(CdpCpuGateway::new(channels.clone())), bus.clone(), MAX_RECORDING);
    let memory = MemoryService::new(Arc::new(CdpMemoryGateway::new(channels)), bus, MEMORY_POLL_INTERVAL);
    // A Cargo version that is not MAJOR.MINOR.PATCH fails the SPEC-0035 CA-14 test first.
    let running = AppVersion::parse(env!("CARGO_PKG_VERSION")).expect("CARGO_PKG_VERSION is MAJOR.MINOR.PATCH");
    let exe = std::env::current_exe().and_then(|p| p.canonicalize()).unwrap_or_default();
    let update = UpdateService::new(
        Arc::new(GithubReleaseFeed::new(running)),
        Arc::new(BundleInstaller::default()),
        Arc::new(SystemClock),
        running,
        &exe,
    );
    // Subscribers first, so no event of the first discovered app is missed.
    console.start();
    network.start();
    cpu.start();
    memory.start();
    sessions.start();
    update.start(); // once per opening (SPEC-0035 CA-05)
    Services { sessions, console, network, cpu, memory, update }
}

#[derive(PartialEq)]
enum Tab {
    Console,
    Network,
    Cpu,
    Memory,
    About,
}

struct RaskApp {
    svc: Services,
    tab: Tab,
    console: ConsolePanel,
    network: NetworkPanel,
    cpu: CpuPanel,
    memory: MemoryPanel,
    sidebar: session_ui::Sidebar,
}

impl Tab {
    /// In groups: what the app prints and asks for, its performance, Rask itself.
    const ALL: [(Tab, &'static str, theme::Icon); 5] = [
        (Tab::Console, "Debug console", theme::Icon::Terminal),
        (Tab::Network, "Requisições", theme::Icon::Network),
        (Tab::Cpu, "CPU", theme::Icon::Cpu),
        (Tab::Memory, "Memória", theme::Icon::Memory),
        (Tab::About, "Sobre", theme::Icon::Info),
    ];
    /// Index of the first destination of each group after the first.
    const GROUP_STARTS: [usize; 2] = [2, 4];
}

impl RaskApp {
    /// `collapse` is the sidebar's collapse progress (SPEC-0039): below 1 everything keeps its
    /// expanded layout and the narrowing edge covers it; at 1 the sidebar is icons only.
    fn sidebar(&mut self, ui: &mut egui::Ui, snap: &SessionsSnapshot, collapse: f32, now: f64) {
        egui::TopBottomPanel::bottom("apps")
            .frame(theme::bar(theme::WELL, egui::Margin { left: 8, right: 8, top: 12, bottom: 12 }))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                let picker = &mut self.sidebar.picker;
                let action = if collapse >= 1.0 {
                    session_ui::show_compact(ui, snap, picker)
                } else {
                    at_width(ui, theme::SIDEBAR_WIDTH - 16.0, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(theme::small("Apps"));
                        });
                        ui.add_space(2.0);
                        // One card whatever the number of apps: the rest open in the picker (SPEC-0040).
                        session_ui::show(ui, snap, picker)
                    })
                };
                match action {
                    Some(session_ui::SidebarAction::Select(id)) => self.svc.sessions.select(&id),
                    Some(session_ui::SidebarAction::Remove(id)) => self.svc.sessions.remove(&id),
                    Some(session_ui::SidebarAction::Consent(id)) => self.svc.sessions.consent(&id),
                    None => {}
                }
            });
        // Brand row as tall as the title bar, so their hairlines meet across the window. The right
        // margin centres the toggle in the collapsed width, so it rides the edge without a jump.
        egui::TopBottomPanel::top("brand")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(theme::bar(theme::WELL, egui::Margin { left: 16, right: 14, top: 0, bottom: 0 }))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                let row = ui.max_rect();
                let toggle = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    session_ui::sidebar_toggle(ui, self.sidebar.mode())
                });
                if toggle.inner {
                    self.sidebar.toggle(now);
                }
                if collapse < 1.0 {
                    // A child that takes no space: the brand is cut off by the toggle, never widens the sidebar.
                    let room =
                        egui::Rect::from_min_max(row.min, egui::pos2(toggle.response.rect.left() - 8.0, row.max.y));
                    let mut brand = ui.new_child(
                        egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    brand.set_clip_rect(room.intersect(ui.clip_rect()));
                    brand.spacing_mut().item_spacing.x = 8.0;
                    brand.add(theme::app_icon(22.0));
                    brand.label(egui::RichText::new("rask").size(16.0).strong().color(theme::HEADING));
                    brand.label(theme::small("debug tool"));
                }
            });
        let restart_pending = about_ui::needs_restart(&self.svc.update.view().state);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 12)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, (tab, label, icon)) in Tab::ALL.into_iter().enumerate() {
                    if Tab::GROUP_STARTS.contains(&i) {
                        ui.add_space(6.0);
                        let y = ui.cursor().top();
                        let x = ui.max_rect().x_range().shrink(12.0);
                        ui.painter().hline(x, y, egui::Stroke::new(1.0_f32, theme::BORDER));
                        ui.add_space(8.0);
                    }
                    let badge = (tab == Tab::About && restart_pending).then_some(about_ui::NAV_HINT);
                    if theme::nav_item(ui, icon, label, self.tab == tab, badge, collapse) {
                        self.tab = tab;
                    }
                }
            });
        });
    }
}

/// Lays `add` out `width` wide even when `ui` is narrower, the overflow cut off by the panel's clip,
/// and takes only the visible part of the space, so a narrowing panel is never pushed back out.
fn at_width<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, ui.available_height()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
    let inner = add(&mut child);
    let used = child.min_rect();
    ui.advance_cursor_after_rect(used.intersect(egui::Rect::everything_left_of(ui.max_rect().right())));
    inner
}

impl eframe::App for RaskApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(REPAINT_EVERY); // read models are polled; no per-change plumbing
        let snap = self.svc.sessions.current();
        let active = snap.sessions.iter().find(|s| snap.active_id.as_ref() == Some(&s.id));
        egui::TopBottomPanel::bottom("status")
            .exact_height(theme::STATUS_BAR_HEIGHT)
            .frame(theme::bar(theme::WELL, egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    session_ui::metro_status(ui, snap.metro, &format!("{METRO_HOST}:{METRO_PORT}"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let target = active.map(|s| &s.target);
                        let versions = session_ui::versions_line(env!("CARGO_PKG_VERSION"), target);
                        ui.label(theme::mono(versions).size(11.0).color(theme::MUTED));
                    });
                });
            });
        let now = ctx.input(|i| i.time);
        let collapse = self.sidebar.progress(now);
        if self.sidebar.is_animating(now) {
            ctx.request_repaint();
        }
        egui::SidePanel::left("nav")
            .exact_width(session_ui::sidebar_width(collapse))
            .resizable(false)
            .frame(theme::bar(theme::WELL, egui::Margin::ZERO))
            .show(ctx, |ui| self.sidebar(ui, &snap, collapse, now));
        let title = Tab::ALL.iter().find(|(t, ..)| *t == self.tab).map_or("", |(_, l, _)| l);
        egui::TopBottomPanel::top("title")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(20, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(egui::RichText::new(title).size(15.0).strong().color(theme::HEADING));
                    if let Some(s) = active {
                        theme::tag(ui, &s.name, theme::TAG_TEXT);
                    }
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
            if self.tab == Tab::About {
                // Works without a session (SPEC-0035).
                let connected = snap.sessions.iter().any(|s| s.status == SessionStatus::Connected);
                match about_ui::show(ui, &self.svc.update.view(), connected) {
                    Some(about_ui::AboutAction::Check) => self.svc.update.check(),
                    Some(about_ui::AboutAction::Restart) => match self.svc.update.restart() {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close), // `on_exit` still runs
                        Err(e) => eprintln!("Rask não conseguiu agendar o reinício: {e}"),
                    },
                    None => {}
                }
                return;
            }
            let Some(id) = snap.active_id.as_ref() else {
                return session_ui::empty(ui);
            };
            match self.tab {
                Tab::Console => self.console.show(ui, &self.svc.console, Some(id)),
                Tab::Network => self.network.show(ui, &self.svc.network, Some(id)),
                Tab::Cpu => self.cpu.show(ui, &self.svc.cpu, id),
                Tab::Memory => self.memory.show(ui, &self.svc.memory, id),
                Tab::About => {}
            }
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.svc.sessions.stop();
        self.svc.console.stop();
        self.svc.network.stop();
        self.svc.cpu.stop_all();
        self.svc.memory.stop();
    }
}

pub fn run() -> eframe::Result {
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let _guard = rt.enter(); // panels call `tokio::spawn` from the UI thread
    let svc = compose();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rask")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(eframe::icon_data::from_png_bytes(theme::APP_ICON).expect("bundled PNG icon")),
        ..Default::default()
    };
    eframe::run_native(
        "Rask",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let prefs = || data_dir().map(|d| Preferences::new(d.join("preferences.json")));
            Ok(Box::new(RaskApp {
                svc,
                tab: Tab::Console,
                console: ConsolePanel::default(),
                network: NetworkPanel::new(prefs()),
                cpu: CpuPanel::default(),
                memory: MemoryPanel::default(),
                sidebar: session_ui::Sidebar::new(prefs()),
            }))
        }),
    )
}

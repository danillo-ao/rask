//! Barra lateral de sessões (SPEC-0002 seção 8), o recolhimento do menu lateral (SPEC-0039), o
//! seletor flutuante de apps (SPEC-0040) e os blocos Metro e Interface da aba Configurações (SPEC-0044).
use super::application::{MetroStatus, SessionStatus, SessionView, SessionsSnapshot};
use super::domain::{METRO_HOST, MetroPort, SessionTarget};
use crate::shared_kernel::{Preferences, SessionId, save_preference, theme};
use eframe::egui;
use eframe::egui::emath::TSTransform;

/// Whether the sidebar shows labels and app cards or icons only (SPEC-0039): an interface choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMode {
    #[default]
    Expanded,
    Collapsed,
}

impl SidebarMode {
    const SECTION: &str = "sidebar";
    const KEY: &str = "mode";

    fn as_str(self) -> &'static str {
        match self {
            Self::Expanded => "expanded",
            Self::Collapsed => "collapsed",
        }
    }

    /// Anything but "collapsed" (missing, unknown, unreadable) is the default, expanded.
    fn parse(value: Option<&str>) -> Self {
        if value == Some("collapsed") { Self::Collapsed } else { Self::Expanded }
    }

    /// The collapse progress this mode settles at.
    fn end(self) -> f32 {
        match self {
            Self::Expanded => 0.0,
            Self::Collapsed => 1.0,
        }
    }

    /// The toggle's tooltip and its name for screen readers.
    pub fn toggle_hint(self) -> &'static str {
        match self {
            Self::Expanded => "Recolher menu",
            Self::Collapsed => "Expandir menu",
        }
    }
}

/// Sidebar width for a collapse progress, 0 expanded to 1 collapsed.
pub fn sidebar_width(progress: f32) -> f32 {
    egui::lerp(theme::SIDEBAR_WIDTH..=theme::SIDEBAR_COLLAPSED_WIDTH, progress)
}

/// The sidebar's mode, kept between launches, and its width animation.
pub struct Sidebar {
    mode: SidebarMode,
    /// Where the choice is kept between launches; `None` keeps it for this run only.
    prefs: Option<Preferences>,
    /// Progress at the last toggle and when it happened (s): the width eases from there to the
    /// mode's end, so a click mid-way turns back from the current width.
    from: f32,
    since: f64,
    /// The floating app list opened from the apps footer (SPEC-0040).
    pub picker: AppPicker,
}

impl Sidebar {
    pub fn new(prefs: Option<Preferences>) -> Self {
        let mode =
            SidebarMode::parse(prefs.as_ref().and_then(|p| p.get(SidebarMode::SECTION, SidebarMode::KEY)).as_deref());
        Self { mode, prefs, from: mode.end(), since: 0.0, picker: AppPicker::default() } // opens at its width, without animating
    }

    pub fn mode(&self) -> SidebarMode {
        self.mode
    }

    /// Collapse progress at `now` (s): 0 expanded, 1 collapsed, exactly the end once settled.
    pub fn progress(&self, now: f64) -> f32 {
        let t = ((now - self.since) / f64::from(theme::DUR_PANEL)).clamp(0.0, 1.0) as f32;
        if t >= 1.0 { self.mode.end() } else { egui::lerp(self.from..=self.mode.end(), theme::EASE_OUT(t)) }
    }

    /// True while the width is still moving, so the caller keeps frames coming.
    pub fn is_animating(&self, now: f64) -> bool {
        now - self.since < f64::from(theme::DUR_PANEL)
    }

    /// Flips the mode at once; a failed write only means the choice is not kept (SPEC-0039 CA-05).
    pub fn toggle(&mut self, now: f64) {
        let other = match self.mode {
            SidebarMode::Expanded => SidebarMode::Collapsed,
            SidebarMode::Collapsed => SidebarMode::Expanded,
        };
        let _ = self.set_mode(other, now);
    }

    /// Moves to `mode` with the width animation and keeps it; the error says why it could not be
    /// kept, and the mode changes anyway (SPEC-0044 CA-09 and CA-10). The current mode changes nothing.
    pub fn set_mode(&mut self, mode: SidebarMode, now: f64) -> Result<(), String> {
        if mode == self.mode {
            return Ok(());
        }
        self.picker.close(); // anchored to a footer that is about to change (SPEC-0040 CA-11)
        self.from = self.progress(now);
        self.since = now;
        self.mode = mode;
        save_preference(self.prefs.as_ref(), SidebarMode::SECTION, SidebarMode::KEY, mode.as_str())
    }
}

const PORT_SECTION: &str = "metro";
const PORT_KEY: &str = "port";
pub const PORT_BODY: &str =
    "Onde o Metro escuta. Use a mesma porta passada em --port, como em npx react-native start --port 8082.";
pub const PORT_INVALID: &str = "Porta inválida: use um número de 1 a 65535.";
pub const PORT_WARNING: &str = "Trocar a porta encerra as sessões conectadas.";
const SIDEBAR_CHOICES: [&str; 2] = ["Expandido", "Recolhido"];

/// The saved port of Metro; anything missing or not a port is 8081, silently (SPEC-0044 section 7).
pub fn saved_port(prefs: Option<&Preferences>) -> MetroPort {
    prefs.and_then(|p| p.get(PORT_SECTION, PORT_KEY)).and_then(|t| MetroPort::parse(&t)).unwrap_or_default()
}

pub fn save_port(prefs: Option<&Preferences>, port: MetroPort) -> Result<(), String> {
    save_preference(prefs, PORT_SECTION, PORT_KEY, &port.to_string())
}

/// `localhost:<port>`, as the status lines name where Metro is looked for.
pub fn metro_address(port: MetroPort) -> String {
    format!("{METRO_HOST}:{port}")
}

/// The warning under the port, while changing it would end connected sessions (SPEC-0044 CA-07).
pub fn port_warning(snap: &SessionsSnapshot) -> Option<&'static str> {
    snap.sessions.iter().any(|s| s.status == SessionStatus::Connected).then_some(PORT_WARNING)
}

/// The port field: its text while the user edits it, and whether the last confirmed text was refused.
#[derive(Default)]
pub struct PortField {
    text: String,
    editing: bool,
    invalid: bool,
}

impl PortField {
    /// The field was confirmed (Enter, focus moved away) or, with `escape`, abandoned. Returns the
    /// port to look for Metro on; a refused text stays in the field until corrected (SPEC-0044 CA-06).
    pub fn confirm(&mut self, current: MetroPort, escape: bool) -> Option<MetroPort> {
        let port = if escape { Some(current) } else { MetroPort::parse(&self.text) };
        self.invalid = port.is_none();
        if let Some(p) = port {
            self.text = p.to_string();
        }
        port.filter(|_| !escape)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_invalid(&self) -> bool {
        self.invalid
    }
}

/// The "Metro" block of Configurações (SPEC-0044 section 8). Returns the port the user confirmed.
pub fn metro_block(ui: &mut egui::Ui, snap: &SessionsSnapshot, field: &mut PortField) -> Option<MetroPort> {
    if !field.editing && !field.invalid {
        field.text = snap.port.to_string();
    }
    theme::settings_block(ui, "Metro", |ui| {
        let (confirmed, _) = theme::setting_row(
            ui,
            "Porta",
            PORT_BODY,
            |ui| {
                let prefix = format!("{METRO_HOST}:");
                let r = theme::prefixed_field(ui, &prefix, &mut field.text, 48.0, field.invalid, "Porta do Metro");
                let mut confirmed = None;
                if r.lost_focus() {
                    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    confirmed = field.confirm(snap.port, escape);
                }
                field.editing = r.has_focus();
                (confirmed, field.invalid)
            },
            |ui, &(_, invalid)| {
                ui.add_space(6.0);
                metro_status(ui, snap.metro, &metro_address(snap.port));
                if invalid {
                    theme::notice(ui, PORT_INVALID, theme::RED);
                }
                if let Some(warning) = port_warning(snap) {
                    theme::notice(ui, warning, theme::WARN);
                }
            },
        );
        confirmed
    })
}

/// The "Interface" block of Configurações: the sidebar's mode, the same one its button flips.
pub fn interface_block(ui: &mut egui::Ui, mode: SidebarMode) -> Option<SidebarMode> {
    theme::settings_block(ui, "Interface", |ui| {
        theme::setting_row(
            ui,
            "Menu lateral",
            "Recolhido mostra só os ícones.",
            |ui| {
                let selected = usize::from(mode == SidebarMode::Collapsed);
                theme::segmented(ui, &SIDEBAR_CHOICES, selected)
                    .map(|i| if i == 0 { SidebarMode::Expanded } else { SidebarMode::Collapsed })
            },
            |_, _| {},
        )
    })
}

/// The collapse toggle, an icon whose arrow points where the sidebar goes. True when pressed.
pub fn sidebar_toggle(ui: &mut egui::Ui, mode: SidebarMode) -> bool {
    let icon = match mode {
        SidebarMode::Expanded => theme::Icon::PanelLeftOpen,
        SidebarMode::Collapsed => theme::Icon::PanelLeftClose,
    };
    let hint = mode.toggle_hint();
    ui.scope(|ui| {
        // 28 pt square, its icon on the nav icons' column at either width.
        ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
        let button = egui::Button::image(icon.image(16.0, theme::TEXT_SOFT)).frame_when_inactive(false);
        let r = ui.add(button).on_hover_text(hint);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), hint));
        r.clicked()
    })
    .inner
}

pub const EMPTY_STATE: &str =
    "Nenhum app em execução. Inicie o Metro (npx react-native start ou npx expo start) e abra o app em debug.";

pub fn status_label(s: SessionStatus) -> &'static str {
    match s {
        SessionStatus::AwaitingConsent => "Aguardando",
        SessionStatus::Connecting => "Conectando",
        SessionStatus::Connected => "Conectada",
        SessionStatus::Failed => "Falhou",
        SessionStatus::Disconnected => "Encerrada",
    }
}

/// Pill text colour and background.
fn status_colors(s: SessionStatus) -> (egui::Color32, egui::Color32) {
    match s {
        SessionStatus::AwaitingConsent => (theme::WARN, theme::WARN_BG),
        SessionStatus::Connecting => (theme::BLUE, theme::BORDER),
        SessionStatus::Connected => (theme::GREEN, theme::GREEN_BG),
        SessionStatus::Failed => (theme::RED, theme::ERR_BG),
        SessionStatus::Disconnected => (theme::MUTED, theme::BORDER),
    }
}

/// "Pixel 8 · android" with a device; the app id without; "—" with neither (SPEC-0026).
pub fn subtitle_text(s: &SessionView) -> String {
    let t = &s.target;
    match (&t.device_name, &t.platform) {
        (Some(device), Some(platform)) => format!("{device} · {platform}"),
        (Some(device), None) => device.clone(),
        (None, _) => t.app_id.clone().unwrap_or_else(|| "—".into()),
    }
}

/// Status bar text: "Rask X · React Native Y"; only "Rask X" without an active session.
pub fn versions_line(rask: &str, target: Option<&SessionTarget>) -> String {
    let Some(t) = target else { return format!("Rask {rask}") };
    format!("Rask {rask} · React Native {}", t.react_native_version.as_deref().unwrap_or("—"))
}

/// Status bar text for Metro's proxy at `address` (SPEC-0001 section 8).
pub fn metro_status_text(status: MetroStatus, address: &str) -> String {
    match status {
        MetroStatus::Unknown => format!("Procurando o Metro em {address}"),
        MetroStatus::Reachable => format!("Metro em {address}"),
        MetroStatus::Unreachable => format!("Metro não encontrado em {address}"),
    }
}

/// The status bar's Metro line, a dot in the status colour before it.
pub fn metro_status(ui: &mut egui::Ui, status: MetroStatus, address: &str) {
    let color = match status {
        MetroStatus::Unknown => theme::MUTED,
        MetroStatus::Reachable => theme::GREEN,
        MetroStatus::Unreachable => theme::RED,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.0, color);
        ui.label(theme::small(metro_status_text(status, address)).color(theme::TEXT_SOFT));
    });
}

/// What the user did in the sidebar this frame.
#[derive(Debug, PartialEq)]
pub enum SidebarAction {
    Select(SessionId),
    Remove(SessionId),
    /// The user accepted the exclusive connection (SPEC-0041).
    Consent(SessionId),
}

const PICK_APP: &str = "Escolher app";
const NO_APP: &str = "Nenhum app conectado";
const REMOVE: &str = "Remover da lista";
/// Why a session waits, and what connecting costs (SPEC-0041 section 8).
pub const CONSENT_NOTE: &str = "Este app aceita um debugger por vez (React Native abaixo de 0.85). Conectar fecha o React Native DevTools ou o VS Code, se estiver aberto. Abrir um deles depois desconecta o Rask.";
pub const CONSENT: &str = "Conectar mesmo assim";
/// Space between the picker and what opens it.
const PICKER_GAP: f32 = 4.0;
/// The picker's width beside the collapsed sidebar (SPEC-0040).
const PICKER_COMPACT_WIDTH: f32 = 240.0;
/// Room kept between the picker and the window's top edge.
const PICKER_MARGIN: f32 = 8.0;
/// The picker frame's inner margin and stroke, both sides.
const PICKER_INSET: f32 = 10.0;

/// The floating app list opened from the active app's card (SPEC-0040): interface state only,
/// closed on every launch.
#[derive(Default)]
pub struct AppPicker {
    open: bool,
    /// When it opened (s): the entrance runs from here.
    since: f64,
    /// Driven from the keyboard: the list shows focus rings, and closing hands focus back to the trigger.
    keyboard: bool,
    /// Its first frame open: focus goes to the active app and the list scrolls to it.
    arriving: bool,
    /// The trigger takes focus on its next frame.
    refocus: bool,
    /// The trigger, as last drawn.
    trigger: Option<egui::Id>,
    /// Rows and remove buttons top to bottom, as last drawn: where ↑ and ↓ move focus.
    items: Vec<egui::Id>,
}

impl AppPicker {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens on the active app; with no app to pick it stays shut (SPEC-0040, section 5).
    fn open(&mut self, now: f64, apps: usize, keyboard: bool) {
        if apps > 0 {
            *self = Self { open: true, since: now, keyboard, arriving: true, trigger: self.trigger, ..Self::default() };
        }
    }

    /// Closes and leaves focus alone: the sidebar changed width, or no app is left.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Closes from the list or the trigger; focus goes back to the trigger if the keyboard was in use.
    fn dismiss(&mut self) {
        self.refocus = self.open && self.keyboard;
        self.open = false;
    }

    /// The trigger was pressed: opens the picker, or closes it when open.
    fn press(&mut self, now: f64, apps: usize, keyboard: bool) {
        if self.open {
            self.keyboard |= keyboard;
            self.dismiss();
        } else {
            self.open(now, apps, keyboard);
        }
    }

    /// Choosing an app closes the picker; removing one keeps it open while an app is left.
    fn after(&mut self, action: &SidebarAction, apps_left: usize) {
        match action {
            SidebarAction::Select(_) => self.dismiss(),
            SidebarAction::Remove(_) if apps_left == 0 => self.close(),
            // The status turns to "Conectando" in place, so the list stays to show it.
            SidebarAction::Remove(_) | SidebarAction::Consent(_) => {}
        }
    }

    /// Entrance progress at `now`: 0 just opened, 1 settled.
    fn entrance(&self, now: f64) -> f32 {
        theme::EASE_OUT(((now - self.since) / f64::from(theme::DUR_MICRO)).clamp(0.0, 1.0) as f32)
    }

    /// Takes the trigger's response: keeps its id, gives it back focus, opens or closes on a press.
    fn trigger(&mut self, r: &egui::Response, apps: usize) {
        self.trigger = Some(r.id);
        if std::mem::take(&mut self.refocus) {
            r.request_focus();
        }
        if r.clicked() {
            // A mouse click never gives focus, so a focused trigger was pressed from the keyboard.
            self.press(r.ctx.input(|i| i.time), apps, r.has_focus());
            r.ctx.request_repaint();
        }
    }

    /// Draws the open picker where `at` says and returns what the user did in it.
    fn show(&mut self, ctx: &egui::Context, snap: &SessionsSnapshot, at: &Placement) -> Option<SidebarAction> {
        if !self.open {
            return None;
        }
        let t = self.entrance(ctx.input(|i| i.time));
        if t < 1.0 {
            ctx.request_repaint();
        }
        // It grows out of the edge that meets the trigger, from 96% to full size.
        let id = egui::Id::new("app_picker");
        let o = at.origin.to_vec2();
        let grow = TSTransform::from_translation(o)
            * TSTransform::from_scaling(egui::lerp(0.96..=1.0, t))
            * TSTransform::from_translation(-o);
        ctx.set_transform_layer(egui::LayerId::new(egui::Order::Foreground, id), grow);
        let keyboard = self.keyboard;
        let mut arriving = self.arriving;
        let mut action = None;
        let mut items = Vec::new();
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(at.pos)
            .pivot(at.pivot)
            .fade_in(false)
            .show(ctx, |ui| {
                // A new area's first frame only measures it: scrolling to a row there sticks to the
                // wrong offset, so focus and scroll wait for the first frame that draws.
                arriving &= !ui.is_sizing_pass();
                self.arriving &= !arriving;
                ui.multiply_opacity(t);
                egui::Frame::popup(ui.style()).fill(theme::RAISED).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                    ui.set_width(at.width - PICKER_INSET);
                    egui::ScrollArea::vertical().max_height(at.room - PICKER_INSET).auto_shrink([false, true]).show(
                        ui,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for s in &snap.sessions {
                                let active = snap.active_id.as_ref() == Some(&s.id);
                                if let Some(a) = picker_row(ui, s, active, keyboard, arriving, &mut items) {
                                    action = Some(a);
                                }
                            }
                        },
                    );
                });
            });
        if arriving
            && active_of(snap).is_none()
            && let Some(first) = items.first()
        {
            ctx.memory_mut(|m| m.request_focus(*first));
        }
        self.items = items;
        self.navigate(ctx);
        let outside = ctx.input(|i| {
            i.pointer.any_click()
                && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !at.trigger.contains(p))
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.keyboard = true;
            self.dismiss();
        } else if let Some(a) = &action {
            let left = snap.sessions.len() - usize::from(matches!(a, SidebarAction::Remove(_)));
            self.after(a, left);
        } else if outside {
            // The click goes on to whatever it landed on, and so does focus.
            self.close();
        }
        if !self.open {
            ctx.request_repaint();
        }
        action
    }

    /// ↑ and ↓ move focus through the list, round from the last item to the first, never out of it.
    fn navigate(&mut self, ctx: &egui::Context) {
        let Some(focused) = ctx.memory(|m| m.focused()) else { return };
        let Some(i) = self.items.iter().position(|id| *id == focused) else { return };
        // The list handles the vertical arrows, so egui does not also move focus by position.
        let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
        ctx.memory_mut(|m| m.set_focus_lock_filter(focused, filter));
        let (down, up, tab) = ctx.input(|i| {
            (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Tab))
        });
        self.keyboard |= down || up || tab;
        let n = self.items.len();
        let next = if down {
            (i + 1) % n
        } else if up {
            (i + n - 1) % n
        } else {
            return;
        };
        ctx.memory_mut(|m| m.request_focus(self.items[next]));
    }
}

/// Where the picker opens: the point it hangs from and which corner sits there, its width, the
/// point it grows from, the height it may take, and the trigger (a click there is the trigger's).
struct Placement {
    pos: egui::Pos2,
    pivot: egui::Align2,
    width: f32,
    origin: egui::Pos2,
    room: f32,
    trigger: egui::Rect,
}

impl Placement {
    /// Above the expanded sidebar's card, as wide as it.
    fn above(card: egui::Rect, screen: egui::Rect) -> Self {
        let bottom = card.top() - PICKER_GAP;
        Self {
            pos: egui::pos2(card.left(), bottom),
            pivot: egui::Align2::LEFT_BOTTOM,
            width: card.width(),
            origin: egui::pos2(card.center().x, bottom),
            room: bottom - screen.top() - PICKER_MARGIN,
            trigger: card,
        }
    }

    /// Right of the collapsed sidebar, whose right edge is `edge`, its bottom on the item's.
    fn beside(item: egui::Rect, edge: f32, screen: egui::Rect) -> Self {
        let left = edge + PICKER_GAP;
        Self {
            pos: egui::pos2(left, item.bottom()),
            pivot: egui::Align2::LEFT_BOTTOM,
            width: PICKER_COMPACT_WIDTH,
            origin: egui::pos2(left, item.center().y),
            room: item.bottom() - screen.top() - PICKER_MARGIN,
            trigger: item,
        }
    }
}

fn active_of(snap: &SessionsSnapshot) -> Option<&SessionView> {
    snap.sessions.iter().find(|s| snap.active_id.as_ref() == Some(&s.id))
}

/// The trigger's name for screen readers (SPEC-0040 CA-09).
pub fn trigger_hint(active: Option<&SessionView>) -> String {
    match active {
        Some(s) => format!("Trocar app, atual: {} · {}", s.name, status_label(s.status)),
        None => PICK_APP.into(),
    }
}

/// The apps footer with the sidebar expanded (SPEC-0040): the active app's card, which opens the
/// picker above it.
pub fn show(ui: &mut egui::Ui, snap: &SessionsSnapshot, picker: &mut AppPicker) -> Option<SidebarAction> {
    if snap.sessions.is_empty() {
        picker.close();
        ui.label(theme::muted(NO_APP));
        return None;
    }
    let (r, consent) = trigger_card(ui, active_of(snap), picker.is_open());
    picker.trigger(&r, snap.sessions.len());
    picker.show(ui.ctx(), snap, &Placement::above(r.rect, ui.ctx().screen_rect())).or(consent)
}

/// The active app's card, all of it the trigger; "Escolher app" when no app is active.
/// Also hands back a press of the card's own button (SPEC-0041).
fn trigger_card(
    ui: &mut egui::Ui,
    active: Option<&SessionView>,
    open: bool,
) -> (egui::Response, Option<SidebarAction>) {
    let mut action = None;
    // The card's click sense must be registered before its children, so it comes first in Tab order.
    let card = egui::UiBuilder::new().sense(egui::Sense::click());
    let inner = ui.scope_builder(card, |ui| {
        let bg = ui.painter().add(egui::Shape::Noop);
        // Selectable text would take the click off the card.
        ui.style_mut().interaction.selectable_labels = false;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            let unfold = |ui: &mut egui::Ui| {
                ui.add(theme::Icon::UnfoldMore.image(14.0, theme::MUTED));
            };
            match active {
                Some(s) => {
                    header(ui, egui::RichText::new(&s.name).size(13.0).strong().color(theme::HEADING), unfold);
                    subtitle(ui, s);
                    if let Some(reason) = &s.failure_reason {
                        ui.add(egui::Label::new(theme::small(reason).color(theme::RED)).wrap());
                    }
                    if consent_ask(ui, s).is_some_and(|b| b.clicked()) {
                        action = Some(SidebarAction::Consent(s.id.clone()));
                    }
                    details(ui, s);
                }
                None => header(ui, egui::RichText::new(PICK_APP).size(13.0).color(theme::MUTED), unfold),
            }
        });
        bg
    });
    let r = inner.response;
    // Hover and open lift the edge; keyboard focus rings it in amber.
    let t = ui.ctx().animate_bool_with_time_and_easing(r.id, r.hovered() || open, theme::DUR_MICRO, theme::EASE_OUT);
    let radius = egui::CornerRadius::same(theme::RADIUS_PANEL);
    let edge = egui::Stroke::new(1.0_f32, theme::BORDER.lerp_to_gamma(theme::BORDER_STRONG, t));
    ui.painter()
        .set(inner.inner, egui::epaint::RectShape::new(r.rect, radius, theme::SURFACE, edge, egui::StrokeKind::Inside));
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect, radius, egui::Stroke::new(1.5_f32, theme::FOCUS), egui::StrokeKind::Inside);
    }
    let hint = trigger_hint(active);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hint));
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = if open { r } else { r.on_hover_text(if active.is_some() { "Trocar app" } else { PICK_APP }) };
    (r, action)
}

/// For a session awaiting consent: what connecting costs and the button that accepts it (SPEC-0041).
/// Registered after the card or row, so it sits on top and takes its own clicks.
fn consent_ask(ui: &mut egui::Ui, s: &SessionView) -> Option<egui::Response> {
    if s.status != SessionStatus::AwaitingConsent {
        return None;
    }
    ui.add(egui::Label::new(theme::small(CONSENT_NOTE).color(theme::TEXT_SOFT)).wrap().selectable(false));
    ui.add_space(2.0);
    let b = ui.add(theme::primary_button(CONSENT, theme::Icon::Play));
    if b.has_focus() {
        // The amber fill hides egui's amber focus edge: ring it just outside instead.
        let radius = egui::CornerRadius::same(theme::RADIUS_CONTROL);
        ui.painter().rect_stroke(
            b.rect.expand(2.0),
            radius,
            egui::Stroke::new(1.5_f32, theme::FOCUS),
            egui::StrokeKind::Outside,
        );
    }
    Some(b)
}

/// One app in the picker: name and, once it ended, its remove button; the card's second line; why it failed.
fn picker_row(
    ui: &mut egui::Ui,
    s: &SessionView,
    active: bool,
    keyboard: bool,
    arriving: bool,
    items: &mut Vec<egui::Id>,
) -> Option<SidebarAction> {
    let mut action = None;
    let mut remove = None;
    let mut consent = None;
    // The row's click sense must be registered before its children, or it sits on top and eats the remove click.
    let row = egui::UiBuilder::new().sense(egui::Sense::click());
    let inner = ui.scope_builder(row, |ui| {
        let bg = ui.painter().add(egui::Shape::Noop);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            let color = if active { theme::HEADING } else { theme::TEXT };
            header(ui, egui::RichText::new(&s.name).size(13.0).strong().color(color), |ui| {
                if s.status == SessionStatus::Disconnected {
                    let b = ui.add(
                        egui::Button::image(theme::Icon::Trash.image(14.0, theme::MUTED)).frame_when_inactive(false),
                    );
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, REMOVE));
                    remove = Some(b.id);
                    if b.on_hover_text(REMOVE).clicked() {
                        action = Some(SidebarAction::Remove(s.id.clone()));
                    }
                }
            });
            subtitle(ui, s);
            if let Some(reason) = &s.failure_reason {
                ui.add(egui::Label::new(theme::small(reason).color(theme::RED)).wrap());
            }
            if let Some(b) = consent_ask(ui, s) {
                consent = Some(b.id);
                if b.clicked() {
                    action = Some(SidebarAction::Consent(s.id.clone()));
                }
            }
        });
        bg
    });
    let r = inner.response;
    items.push(r.id);
    items.extend(remove);
    items.extend(consent);
    // The active app is lifted and marked with the amber bar, as the current destination in the nav.
    let t = ui.ctx().animate_bool_with_time_and_easing(r.id, r.hovered() && !active, theme::DUR_MICRO, theme::EASE_OUT);
    let radius = egui::CornerRadius::same(theme::RADIUS_CONTROL);
    let fill = if active { theme::HOVER } else { theme::HOVER.gamma_multiply(t) };
    ui.painter().set(inner.inner, egui::epaint::RectShape::filled(r.rect, radius, fill));
    if active {
        let bar = egui::Rect::from_min_max(
            egui::pos2(r.rect.left(), r.rect.top() + 7.0),
            egui::pos2(r.rect.left() + 2.0, r.rect.bottom() - 7.0),
        );
        ui.painter().rect_filled(bar, egui::CornerRadius::same(1), theme::ACCENT);
    }
    if keyboard && r.has_focus() {
        ui.painter().rect_stroke(r.rect, radius, egui::Stroke::new(1.5_f32, theme::FOCUS), egui::StrokeKind::Inside);
    }
    let hint = compact_hint(s);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, &hint));
    if arriving && active {
        r.request_focus();
        r.scroll_to_me(None);
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && action.is_none() {
        action = Some(SidebarAction::Select(s.id.clone()));
    }
    action
}

/// A collapsed app's tooltip and name for screen readers: "name · status", and why it failed (SPEC-0039 CA-08).
pub fn compact_hint(s: &SessionView) -> String {
    let head = format!("{} · {}", s.name, status_label(s.status));
    match &s.failure_reason {
        Some(reason) => format!("{head}\n{reason}"),
        None => head,
    }
}

/// The apps footer with the sidebar collapsed (SPEC-0039, SPEC-0040): one phone icon for the
/// active app, a dot in its status colour on the corner, which opens the picker beside the sidebar.
pub fn show_compact(ui: &mut egui::Ui, snap: &SessionsSnapshot, picker: &mut AppPicker) -> Option<SidebarAction> {
    if snap.sessions.is_empty() {
        picker.close();
        return None;
    }
    let active = active_of(snap);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time_and_easing(
        r.id,
        (r.hovered() || picker.is_open()) && active.is_none(),
        theme::DUR_MICRO,
        theme::EASE_OUT,
    );
    let radius = egui::CornerRadius::same(theme::RADIUS_CONTROL);
    let fill = if active.is_some() { theme::SURFACE } else { theme::RAISED.gamma_multiply(t) };
    ui.painter().rect_filled(rect, radius, fill);
    if active.is_some() {
        ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.0_f32, theme::BORDER), egui::StrokeKind::Inside);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.5_f32, theme::FOCUS), egui::StrokeKind::Inside);
    }
    // Same x as the nav icons above, so the column of icons reads as one.
    let icon_rect =
        egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), egui::vec2(16.0, 16.0));
    let tint = if active.is_some() { theme::HEADING } else { theme::MUTED.lerp_to_gamma(theme::TEXT, t) };
    theme::Icon::Smartphone.image(16.0, tint).paint_at(ui, icon_rect);
    if let Some(s) = active {
        // A ring of the item's own fill separates the dot from the icon's stroke.
        let dot = icon_rect.right_bottom() + egui::vec2(-1.0, -2.0);
        ui.painter().circle_filled(dot, 4.5, theme::SURFACE);
        ui.painter().circle_filled(dot, 3.0, status_colors(s.status).0);
    }
    let hint = active.map_or_else(|| PICK_APP.to_string(), compact_hint);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hint));
    let r = if picker.is_open() { r } else { r.on_hover_text(hint) };
    picker.trigger(&r, snap.sessions.len());
    picker.show(ui.ctx(), snap, &Placement::beside(rect, ui.clip_rect().right(), ui.ctx().screen_rect()))
}

/// A fixed-height row; unbounded, a right-to-left layout takes all the height left.
fn row<R>(ui: &mut egui::Ui, layout: egui::Layout, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 20.0), layout, |ui| {
        // A sizing pass (the picker's first frame) would shrink the row to its text and misjudge the list.
        ui.set_min_height(20.0);
        add(ui)
    })
    .inner
}

/// The name on its own line, so it gets the card's width; only `trailing` shares it, on the right.
fn header(ui: &mut egui::Ui, name: egui::RichText, trailing: impl FnOnce(&mut egui::Ui)) {
    row(ui, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        trailing(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let full = name.text().to_string();
            ui.add(egui::Label::new(name).truncate().selectable(false)).on_hover_text(full);
        });
    });
}

/// Device and platform on the left, status pill on the right.
fn subtitle(ui: &mut egui::Ui, s: &SessionView) {
    row(ui, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let (color, bg) = status_colors(s.status);
        theme::tag_on(ui, status_label(s.status), color, bg);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let text = theme::small(subtitle_text(s)).color(theme::MUTED);
            let r = ui.add(egui::Label::new(text).truncate().selectable(false));
            if let Some(app_id) = &s.target.app_id {
                r.on_hover_text(app_id);
            }
        });
    });
}

/// Label/value lines on a darker inset, as the artifact's connection panel.
fn details(ui: &mut egui::Ui, s: &SessionView) {
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(theme::WELL)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            ui.spacing_mut().interact_size.y = 14.0; // label rows, not control rows
            for (label, value) in [
                ("App", &s.target.app_id),
                ("Plataforma", &s.target.platform),
                ("React Native", &s.target.react_native_version),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::small(label).color(theme::MUTED));
                    ui.label(theme::mono(value.as_deref().unwrap_or("—")).size(11.0).color(theme::TEXT_SOFT));
                });
            }
        });
}

/// Main area while no app is selected.
pub fn empty(ui: &mut egui::Ui) {
    theme::empty_card(ui, theme::Icon::Smartphone, "Nenhum app React Native em execução", EMPTY_STATE);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(device: Option<&str>) -> SessionView {
        SessionView {
            id: SessionId("s".into()),
            name: "app".into(),
            status: SessionStatus::Connected,
            failure_reason: None,
            target: SessionTarget {
                device_name: device.map(str::to_string),
                app_id: Some("com.example.pedidos".into()),
                platform: Some("android".into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn spec_0026_ca_02_card_shows_device_or_falls_back_to_the_app_id() {
        assert_eq!(subtitle_text(&view(Some("Pixel 8"))), "Pixel 8 · android");
        assert_eq!(subtitle_text(&view(None)), "com.example.pedidos");
        let mut bare = view(None);
        bare.target.app_id = None;
        assert_eq!(subtitle_text(&bare), "—");
    }

    #[test]
    fn spec_0026_ca_04_status_bar_version_with_a_dash_when_unknown() {
        let t = SessionTarget { react_native_version: Some("0.85.0".into()), ..Default::default() };
        assert_eq!(versions_line("0.1.0", Some(&t)), "Rask 0.1.0 · React Native 0.85.0");
        assert_eq!(versions_line("0.1.0", Some(&SessionTarget::default())), "Rask 0.1.0 · React Native —");
        assert_eq!(versions_line("0.1.0", None), "Rask 0.1.0");
    }

    #[test]
    fn spec_0001_ca_05_status_bar_says_whether_metro_answers() {
        let at = "localhost:8081";
        assert_eq!(metro_status_text(MetroStatus::Reachable, at), "Metro em localhost:8081");
        assert_eq!(metro_status_text(MetroStatus::Unreachable, at), "Metro não encontrado em localhost:8081");
        assert_eq!(metro_status_text(MetroStatus::Unknown, at), "Procurando o Metro em localhost:8081");
    }

    /// A fresh `preferences.json` path in its own temp folder; `content` is written first when given.
    fn prefs_with(name: &str, content: Option<&str>) -> (Preferences, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rask-sidebar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        if let Some(c) = content {
            std::fs::write(&path, c).unwrap();
        }
        (Preferences::new(path.clone()), path)
    }

    #[test]
    fn spec_0039_ca_01_without_preferences_the_sidebar_is_expanded() {
        let (prefs, _) = prefs_with("ca01", None);
        assert_eq!(Sidebar::new(Some(prefs)).mode(), SidebarMode::Expanded);
        assert_eq!(Sidebar::new(None).mode(), SidebarMode::Expanded);
    }

    #[test]
    fn spec_0039_ca_02_a_saved_collapse_opens_collapsed_at_its_width() {
        let (prefs, _) = prefs_with("ca02", Some(r#"{"sidebar": {"mode": "collapsed"}}"#));
        let sidebar = Sidebar::new(Some(prefs));
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed);
        // egui's clock starts at 0: the first frame already has the collapsed width.
        assert_eq!(sidebar_width(sidebar.progress(0.0)), theme::SIDEBAR_COLLAPSED_WIDTH);
        assert_eq!(theme::SIDEBAR_COLLAPSED_WIDTH, 56.0);
    }

    #[test]
    fn spec_0039_ca_03_invalid_or_unknown_preferences_mean_expanded() {
        for (name, content) in [("ca03-json", "{not json"), ("ca03-value", r#"{"sidebar": {"mode": "hidden"}}"#)] {
            let (prefs, _) = prefs_with(name, Some(content));
            assert_eq!(Sidebar::new(Some(prefs)).mode(), SidebarMode::Expanded, "{name}");
        }
    }

    #[test]
    fn spec_0039_ca_04_collapsing_saves_the_mode_and_keeps_other_fields() {
        let (prefs, path) = prefs_with("ca04", Some(r#"{"network": {"detail_placement": "right"}}"#));
        let mut sidebar = Sidebar::new(Some(prefs));
        sidebar.toggle(1.0);
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["sidebar"]["mode"], "collapsed");
        assert_eq!(doc["network"]["detail_placement"], "right");
    }

    #[test]
    fn spec_0039_ca_05_a_failed_write_still_collapses() {
        let prefs = Preferences::new("/dev/null/rask/preferences.json".into());
        let mut sidebar = Sidebar::new(Some(prefs));
        sidebar.toggle(1.0);
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed);
    }

    #[test]
    fn spec_0044_ca_02_without_a_valid_saved_port_metro_is_on_8081() {
        assert_eq!(saved_port(None), MetroPort::DEFAULT);
        for (name, content) in [
            ("p-none", None),
            ("p-json", Some("{not json")),
            ("p-missing", Some(r#"{"sidebar": {"mode": "collapsed"}}"#)),
            ("p-text", Some(r#"{"metro": {"port": "abc"}}"#)),
            ("p-zero", Some(r#"{"metro": {"port": "0"}}"#)),
        ] {
            let (prefs, _) = prefs_with(name, content);
            assert_eq!(saved_port(Some(&prefs)), MetroPort::DEFAULT, "{name}");
        }
        let (prefs, _) = prefs_with("p-8082", Some(r#"{"metro": {"port": "8082"}}"#));
        assert_eq!(saved_port(Some(&prefs)).get(), 8082);
    }

    #[test]
    fn spec_0044_ca_03_saving_the_port_keeps_the_other_fields() {
        let (prefs, path) = prefs_with("p-save", Some(r#"{"sidebar": {"mode": "collapsed"}}"#));
        save_port(Some(&prefs), MetroPort::new(8082).unwrap()).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["metro"]["port"], "8082");
        assert_eq!(doc["sidebar"]["mode"], "collapsed");
    }

    #[test]
    fn spec_0044_ca_06_an_invalid_port_is_refused_and_escape_brings_back_the_current_one() {
        let current = MetroPort::DEFAULT;
        let mut field = PortField { text: "80a".into(), ..PortField::default() };
        assert_eq!(field.confirm(current, false), None);
        assert!(field.is_invalid());
        assert_eq!(field.text(), "80a", "the typed text stays until corrected");
        assert_eq!(PORT_INVALID, "Porta inválida: use um número de 1 a 65535.");
        assert_eq!(field.confirm(current, true), None);
        assert!(!field.is_invalid());
        assert_eq!(field.text(), "8081");
        field.text = " 8082 ".into();
        assert_eq!(field.confirm(current, false), MetroPort::new(8082));
        assert_eq!((field.text(), field.is_invalid()), ("8082", false));
    }

    #[test]
    fn spec_0044_ca_07_the_port_warns_only_with_connected_sessions() {
        let mut snap = SessionsSnapshot { sessions: vec![view(None)], ..SessionsSnapshot::default() };
        assert_eq!(port_warning(&snap), Some("Trocar a porta encerra as sessões conectadas."));
        snap.sessions[0].status = SessionStatus::AwaitingConsent;
        assert_eq!(port_warning(&snap), None);
        assert_eq!(port_warning(&SessionsSnapshot::default()), None);
    }

    #[test]
    fn spec_0044_ca_08_status_lines_name_the_port_in_force() {
        let at = metro_address(MetroPort::new(8082).unwrap());
        assert_eq!(metro_status_text(MetroStatus::Unknown, &at), "Procurando o Metro em localhost:8082");
        assert_eq!(metro_status_text(MetroStatus::Reachable, &at), "Metro em localhost:8082");
        assert_eq!(metro_status_text(MetroStatus::Unreachable, &at), "Metro não encontrado em localhost:8082");
    }

    #[test]
    fn spec_0044_ca_09_the_settings_and_the_button_change_the_same_mode() {
        let (prefs, path) = prefs_with("ca09-settings", None);
        let mut sidebar = Sidebar::new(Some(prefs));
        sidebar.set_mode(SidebarMode::Collapsed, 1.0).unwrap();
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed);
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["sidebar"]["mode"], "collapsed");
        sidebar.toggle(2.0);
        assert_eq!(sidebar.mode(), SidebarMode::Expanded, "the tab draws what the button left");
        let failing = Preferences::new("/dev/null/rask/preferences.json".into());
        let mut sidebar = Sidebar::new(Some(failing));
        assert!(sidebar.set_mode(SidebarMode::Collapsed, 1.0).is_err());
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed, "the choice holds for this run");
    }

    #[test]
    fn spec_0039_ca_06_width_follows_the_progress_and_icons_only_wait_for_the_end() {
        assert_eq!(sidebar_width(0.0), 224.0);
        assert_eq!(sidebar_width(1.0), 56.0);
        assert_eq!(sidebar_width(0.5), 140.0);
        let mut sidebar = Sidebar::new(None);
        sidebar.toggle(10.0);
        let dur = f64::from(theme::DUR_PANEL);
        let mid = sidebar.progress(10.0 + dur / 2.0);
        assert!(0.0 < mid && mid < 1.0, "mid-way {mid}");
        assert!(sidebar.progress(10.0 + dur * 0.99) < 1.0, "the compact form waits for the very end");
        assert!(sidebar.is_animating(10.0 + dur / 2.0));
        assert_eq!(sidebar.progress(10.0 + dur), 1.0);
        assert!(!sidebar.is_animating(10.0 + dur));
        // A click mid-way turns back from the current width, without a jump.
        sidebar.toggle(10.0 + dur / 2.0);
        assert_eq!(sidebar.progress(10.0 + dur / 2.0), mid);
        assert!(sidebar.progress(10.0 + dur) < mid);
        assert_eq!(sidebar.progress(10.0 + dur * 1.5), 0.0);
    }

    #[test]
    fn spec_0039_ca_07_the_toggle_is_named_after_what_it_does() {
        assert_eq!(SidebarMode::Expanded.toggle_hint(), "Recolher menu");
        assert_eq!(SidebarMode::Collapsed.toggle_hint(), "Expandir menu");
    }

    #[test]
    fn spec_0039_ca_08_a_collapsed_app_tells_its_name_status_and_failure() {
        let mut s = view(None);
        s.name = "financee".into();
        assert_eq!(compact_hint(&s), "financee · Conectada");
        s.status = SessionStatus::Failed;
        s.failure_reason = Some("o debugger recusou a conexão".into());
        assert_eq!(compact_hint(&s), "financee · Falhou\no debugger recusou a conexão");
    }

    fn session(id: &str, name: &str, status: SessionStatus) -> SessionView {
        SessionView { id: SessionId(id.into()), name: name.into(), status, ..view(None) }
    }

    fn snap(sessions: Vec<SessionView>, active: Option<&str>) -> SessionsSnapshot {
        SessionsSnapshot {
            sessions,
            active_id: active.map(|a| SessionId(a.into())),
            metro: MetroStatus::Reachable,
            ..Default::default()
        }
    }

    /// financee (active), app_pedidos and loja, all connected.
    fn three() -> SessionsSnapshot {
        snap(
            vec![
                session("a", "financee", SessionStatus::Connected),
                session("b", "app_pedidos", SessionStatus::Connected),
                session("c", "loja", SessionStatus::Connected),
            ],
            Some("a"),
        )
    }

    /// The apps footer at the bottom of a sidebar in a headless 960x600 window, frame by frame. It
    /// finds things the way a screen reader does, by their name in the accessibility tree.
    struct Footer {
        ctx: egui::Context,
        picker: AppPicker,
        compact: bool,
        time: f64,
        /// Every named widget of the last frame, in tree order, with where it was drawn.
        named: Vec<(String, egui::Rect)>,
        /// The name of the widget with keyboard focus after the last frame.
        focus: Option<String>,
    }

    impl Footer {
        fn new(compact: bool) -> Self {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            ctx.enable_accesskit();
            Self { ctx, picker: AppPicker::default(), compact, time: 0.0, named: vec![], focus: None }
        }

        /// One frame with `events`, a fifth of a second after the last (past any entrance): the
        /// texts it painted and what the user did.
        fn frame(&mut self, snap: &SessionsSnapshot, events: Vec<egui::Event>) -> (Vec<String>, Option<SidebarAction>) {
            self.time += 0.2;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 600.0));
            let input =
                egui::RawInput { screen_rect: Some(screen), time: Some(self.time), events, ..Default::default() };
            let width = if self.compact { theme::SIDEBAR_COLLAPSED_WIDTH } else { theme::SIDEBAR_WIDTH };
            let (compact, picker) = (self.compact, &mut self.picker);
            let mut action = None;
            let out = self.ctx.run(input, |ctx| {
                egui::SidePanel::left("nav").exact_width(width).resizable(false).show(ctx, |ui| {
                    egui::TopBottomPanel::bottom("apps").show_inside(ui, |ui| {
                        action = if compact { show_compact(ui, snap, picker) } else { show(ui, snap, picker) };
                    });
                });
            });
            let tree = out.platform_output.accesskit_update.expect("accesskit is on");
            let label = |node: &egui::accesskit::Node| node.label().map(str::to_string);
            self.named = tree
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    let b = node.bounds()?;
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    );
                    Some((label(node)?, rect))
                })
                .collect();
            self.focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus).and_then(|(_, node)| label(node));
            let texts = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect();
            (texts, action)
        }

        /// A frame with no input.
        fn idle(&mut self, snap: &SessionsSnapshot) -> Vec<String> {
            self.frame(snap, vec![]).0
        }

        /// The first frames: the theme's fonts load on the second, and the bottom panel takes its
        /// content's height on the third.
        fn settle(&mut self, snap: &SessionsSnapshot) {
            for _ in 0..3 {
                self.idle(snap);
            }
        }

        /// Where the widget named `name` was drawn last frame (any of them, if several share it).
        fn rect(&self, name: &str) -> egui::Rect {
            self.named.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no widget named {name:?}")).1
        }

        /// Where the widget named `name` inside the one named `within` was drawn last frame.
        fn rect_in(&self, name: &str, within: &str) -> egui::Rect {
            let outer = self.rect(within);
            let found = self.named.iter().find(|(n, r)| n == name && outer.contains_rect(*r));
            found.unwrap_or_else(|| panic!("no {name:?} in {within:?}")).1
        }

        /// Moves the pointer onto the first widget named `name`, presses and releases there.
        fn click(&mut self, snap: &SessionsSnapshot, name: &str) -> Option<SidebarAction> {
            let at = self.rect(name).center();
            self.click_at(snap, at)
        }

        fn click_at(&mut self, snap: &SessionsSnapshot, at: egui::Pos2) -> Option<SidebarAction> {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(snap, vec![egui::Event::PointerMoved(at)]);
            self.frame(snap, vec![button(true)]);
            self.frame(snap, vec![button(false)]).1
        }

        fn key(&mut self, snap: &SessionsSnapshot, key: egui::Key) -> Option<SidebarAction> {
            let press = egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            self.frame(snap, vec![press]).1
        }
    }

    /// Of `names`, the ones painted, in painting order.
    fn shown<'a>(texts: &[String], names: &[&'a str]) -> Vec<&'a str> {
        texts.iter().filter_map(|t| names.iter().find(|n| **n == t.as_str()).copied()).collect()
    }

    const NAMES: [&str; 3] = ["financee", "app_pedidos", "loja"];
    const TRIGGER: &str = "Trocar app, atual: financee · Conectada";

    /// A footer settled on `snap` with the picker opened by a click on the expanded trigger.
    fn opened(snap: &SessionsSnapshot) -> Footer {
        let mut footer = Footer::new(false);
        footer.settle(snap);
        let trigger = trigger_hint(active_of(snap));
        footer.click(snap, &trigger);
        footer.idle(snap);
        assert!(footer.picker.is_open());
        footer
    }

    #[test]
    fn spec_0040_ca_01_closed_the_footer_shows_only_the_active_app() {
        let snap = three();
        let mut footer = Footer::new(false);
        footer.settle(&snap);
        assert_eq!(shown(&footer.idle(&snap), &NAMES), ["financee"]);
        assert!(!footer.picker.is_open());
    }

    #[test]
    fn spec_0040_ca_02_the_trigger_opens_the_picker_with_every_app_in_list_order() {
        let snap = three();
        let mut footer = opened(&snap);
        // The trigger card first, then the picker's rows in the list's order, top to bottom above the card.
        assert_eq!(shown(&footer.idle(&snap), &NAMES), ["financee", "financee", "app_pedidos", "loja"]);
        let rows = ["financee · Conectada", "app_pedidos · Conectada", "loja · Conectada"].map(|n| footer.rect(n));
        assert!(rows.windows(2).all(|w| w[0].bottom() <= w[1].top()), "rows top to bottom: {rows:?}");
        assert!(rows[2].bottom() <= footer.rect(TRIGGER).top(), "above the card");
    }

    #[test]
    fn spec_0040_ca_03_choosing_an_app_selects_it_and_closes_the_picker() {
        let snap = three();
        let mut footer = opened(&snap);
        assert_eq!(footer.click(&snap, "app_pedidos · Conectada"), Some(SidebarAction::Select(SessionId("b".into()))));
        assert!(!footer.picker.is_open());
    }

    #[test]
    fn spec_0040_ca_04_escape_a_click_outside_or_the_trigger_again_close_without_choosing() {
        let snap = three();
        for how in ["escape", "outside", "trigger"] {
            let mut footer = opened(&snap);
            let action = match how {
                "escape" => footer.key(&snap, egui::Key::Escape),
                "outside" => footer.click_at(&snap, egui::pos2(600.0, 300.0)),
                _ => footer.click(&snap, TRIGGER),
            };
            assert_eq!(action, None, "{how}");
            assert!(!footer.picker.is_open(), "{how}");
        }
    }

    #[test]
    fn spec_0040_ca_05_only_ended_apps_can_be_removed_and_the_picker_stays_open() {
        let snap = snap(
            vec![
                session("a", "financee", SessionStatus::Disconnected),
                session("b", "app_pedidos", SessionStatus::Connected),
                session("c", "loja", SessionStatus::Disconnected),
            ],
            Some("b"),
        );
        let mut footer = opened(&snap);
        assert_eq!(footer.named.iter().filter(|(n, _)| n == REMOVE).count(), 2);
        assert_eq!(footer.picker.items.len(), 5, "row a, its remove, row b, row c, its remove");
        let remove = footer.rect_in(REMOVE, "financee · Encerrada").center();
        assert_eq!(footer.click_at(&snap, remove), Some(SidebarAction::Remove(SessionId("a".into()))));
        assert!(footer.picker.is_open());
    }

    #[test]
    fn spec_0040_ca_06_removing_the_last_app_closes_the_picker() {
        let one = snap(vec![session("a", "financee", SessionStatus::Disconnected)], Some("a"));
        let mut footer = opened(&one);
        assert_eq!(footer.click(&one, REMOVE), Some(SidebarAction::Remove(SessionId("a".into()))));
        assert!(!footer.picker.is_open());
        assert!(footer.idle(&snap(vec![], None)).iter().any(|t| t == NO_APP));
    }

    #[test]
    fn spec_0040_ca_07_without_an_active_app_the_trigger_offers_to_pick_one() {
        let mut snap = three();
        snap.active_id = None;
        let mut footer = Footer::new(false);
        footer.settle(&snap);
        assert!(footer.idle(&snap).iter().any(|t| t == PICK_APP));
        footer.click(&snap, PICK_APP);
        assert!(footer.picker.is_open());
        footer.idle(&snap);
        footer.idle(&snap);
        assert_eq!(footer.focus.as_deref(), Some("financee · Conectada"), "focus on the first app");
    }

    #[test]
    fn spec_0040_ca_08_without_apps_there_is_no_trigger() {
        let empty = snap(vec![], None);
        let mut footer = Footer::new(false);
        footer.settle(&empty);
        assert!(footer.idle(&empty).iter().any(|t| t == NO_APP));
        assert_eq!(footer.picker.trigger, None);
        let mut picker = AppPicker::default();
        picker.open(1.0, 0, false);
        assert!(!picker.is_open());
    }

    #[test]
    fn spec_0040_ca_09_the_trigger_is_named_after_the_active_app() {
        let snap = three();
        assert_eq!(trigger_hint(snap.sessions.first()), TRIGGER);
        assert_eq!(trigger_hint(None), "Escolher app");
        let mut footer = Footer::new(false);
        footer.settle(&snap);
        footer.rect(TRIGGER);
    }

    #[test]
    fn spec_0040_ca_10_collapsed_one_item_opens_the_same_picker() {
        let mut snap = three();
        snap.sessions[2].status = SessionStatus::Disconnected;
        let mut footer = Footer::new(true);
        footer.settle(&snap);
        assert_eq!(shown(&footer.idle(&snap), &NAMES), Vec::<&str>::new(), "icons only");
        assert_eq!(footer.named.iter().filter(|(n, _)| n.contains(" · ")).count(), 1, "one item");
        footer.click(&snap, "financee · Conectada");
        assert!(footer.picker.is_open());
        assert_eq!(shown(&footer.idle(&snap), &NAMES), NAMES);
        let row = footer.rect("loja · Encerrada");
        assert!(row.left() >= theme::SIDEBAR_COLLAPSED_WIDTH, "beside the sidebar: {row:?}");
        assert_eq!(footer.click(&snap, REMOVE), Some(SidebarAction::Remove(SessionId("c".into()))));
        assert!(footer.picker.is_open());
    }

    #[test]
    fn spec_0040_ca_11_collapsing_or_expanding_the_sidebar_closes_the_picker() {
        let mut sidebar = Sidebar::new(None);
        for _ in 0..2 {
            sidebar.picker.open(0.0, 3, false);
            sidebar.toggle(1.0);
            assert!(!sidebar.picker.is_open());
        }
    }

    #[test]
    fn spec_0040_ca_12_status_changes_show_at_once_and_keep_the_picker_open() {
        let mut snap = three();
        snap.sessions[1].status = SessionStatus::Connecting;
        let mut footer = opened(&snap);
        assert!(footer.idle(&snap).iter().any(|t| t == "Conectando"));
        snap.sessions[1].status = SessionStatus::Connected;
        let texts = footer.idle(&snap);
        assert!(!texts.iter().any(|t| t == "Conectando"));
        assert_eq!(texts.iter().filter(|t| *t == "Conectada").count(), 4, "the card and three rows");
        assert!(footer.picker.is_open());
    }

    #[test]
    fn spec_0040_ca_13_enter_opens_on_the_active_app_and_down_moves_to_the_next() {
        let mut snap = three();
        snap.active_id = Some(SessionId("b".into()));
        let trigger = "Trocar app, atual: app_pedidos · Conectada";
        let mut footer = Footer::new(false);
        footer.settle(&snap);
        let id = footer.picker.trigger.unwrap();
        footer.ctx.memory_mut(|m| m.request_focus(id));
        footer.idle(&snap);
        assert_eq!(footer.focus.as_deref(), Some(trigger));
        footer.key(&snap, egui::Key::Enter);
        assert!(footer.picker.is_open());
        footer.idle(&snap);
        footer.idle(&snap);
        assert_eq!(footer.focus.as_deref(), Some("app_pedidos · Conectada"), "on the active app");
        footer.key(&snap, egui::Key::ArrowDown);
        footer.idle(&snap);
        assert_eq!(footer.focus.as_deref(), Some("loja · Conectada"), "on the next app");
        footer.key(&snap, egui::Key::ArrowDown);
        footer.idle(&snap);
        assert_eq!(footer.focus.as_deref(), Some("financee · Conectada"), "round to the first app");
        footer.key(&snap, egui::Key::Escape);
        assert!(!footer.picker.is_open());
        footer.idle(&snap);
        assert_eq!(footer.focus.as_deref(), Some(trigger), "back on the trigger");
    }

    /// financee waiting for consent (active), loja connected.
    fn waiting() -> SessionsSnapshot {
        snap(
            vec![
                session("a", "financee", SessionStatus::AwaitingConsent),
                session("c", "loja", SessionStatus::Connected),
            ],
            Some("a"),
        )
    }

    #[test]
    fn spec_0041_ca_07_a_waiting_app_explains_and_offers_to_connect() {
        let snap = waiting();
        let mut footer = Footer::new(false);
        footer.settle(&snap);
        let texts = footer.idle(&snap);
        assert_eq!(shown(&texts, &["Aguardando", CONSENT_NOTE]), ["Aguardando", CONSENT_NOTE]);
        assert_eq!(compact_hint(&snap.sessions[0]), "financee · Aguardando");
        // The card's button connects; it does not open the picker.
        assert_eq!(footer.click(&snap, CONSENT), Some(SidebarAction::Consent(SessionId("a".into()))));
        assert!(!footer.picker.is_open());
        // The picker's row offers it too, and the picker stays to show the status change.
        let trigger = trigger_hint(active_of(&snap));
        footer.click_at(&snap, footer.rect(&trigger).left_top() + egui::vec2(24.0, 12.0));
        footer.idle(&snap);
        assert!(footer.picker.is_open());
        let button = footer.rect_in(CONSENT, "financee · Aguardando").center();
        assert_eq!(footer.picker.items.len(), 3, "row a, its button, row c");
        assert_eq!(footer.click_at(&snap, button), Some(SidebarAction::Consent(SessionId("a".into()))));
        assert!(footer.picker.is_open());
    }

    #[test]
    fn spec_0041_ca_07_no_other_status_offers_to_connect() {
        for status in
            [SessionStatus::Connecting, SessionStatus::Connected, SessionStatus::Failed, SessionStatus::Disconnected]
        {
            let snap = snap(vec![session("a", "financee", status)], Some("a"));
            let mut footer = opened(&snap);
            assert!(footer.named.iter().all(|(n, _)| n != CONSENT), "{status:?}");
            assert!(!footer.idle(&snap).iter().any(|t| t == CONSENT_NOTE), "{status:?}");
        }
    }
}

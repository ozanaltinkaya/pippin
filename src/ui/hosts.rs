//! The Hosts window: saved Macs in a sidebar on the left, the selected
//! one's details on the right. Opened from the tray menu.
//!
//! [`HostsUi`] is the form, independent of any window so tests can render
//! it; [`HostsWindow`] puts it in a winit window.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align, Color32, Frame, Id, Layout, Margin, RichText, Sense, TextEdit, Ui, vec2};
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use super::theme::{self, Icon, Kind, Palette};
use crate::credentials::Store;
use crate::hosts::{Host, Session};

const LOGO: &[u8] = include_bytes!("../../assets/icons/pippin-256.png");
const SIDEBAR_WIDTH: f32 = 264.0;
const FIELD_WIDTH: f32 = 300.0;

/// What the window asks of the app.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Connect(String),
    Disconnect,
    /// The host list was edited; save it and refresh the tray.
    Changed,
}

/// A message above the details, e.g. why a connection didn't start.
struct Notice {
    host: String,
    text: String,
}

pub struct HostsUi {
    pal: Palette,
    store: Arc<dyn Store>,
    /// The keyring answers; without one passwords can't be kept.
    keyring: bool,
    selected: Option<String>,
    /// A typed password not yet in the keyring.
    password: String,
    reveal: bool,
    /// The port as typed, for the selected host.
    port_text: String,
    /// Whether the keyring holds a password, by account. Asked once per
    /// account, since each lookup is a D-Bus call.
    saved: HashMap<String, bool>,
    /// The account each host's password is stored under, so editing the
    /// address or user can move it along.
    committed: HashMap<String, String>,
    confirm_remove: Option<String>,
    focus_address: bool,
    notice: Option<Notice>,
    logo: Option<egui::TextureHandle>,
}

impl HostsUi {
    pub fn new(ctx: &egui::Context, pal: Palette, store: Arc<dyn Store>, keyring: bool) -> Self {
        theme::apply(ctx, &pal);
        Self {
            pal,
            store,
            keyring,
            selected: None,
            password: String::new(),
            reveal: false,
            port_text: String::new(),
            saved: HashMap::new(),
            committed: HashMap::new(),
            confirm_remove: None,
            focus_address: false,
            notice: None,
            logo: None,
        }
    }

    /// Selects a host, optionally with a message for it.
    pub fn select(&mut self, hosts: &[Host], id: Option<&str>, notice: Option<String>) {
        if let Some(h) = id.and_then(|id| hosts.iter().find(|h| h.id == id)) {
            self.switch_to(hosts, Some(h.id.clone()));
            self.notice = notice.map(|text| Notice { host: h.id.clone(), text });
        }
    }

    fn switch_to(&mut self, hosts: &[Host], id: Option<String>) {
        if self.selected == id {
            return;
        }
        self.flush(hosts);
        self.password.clear();
        self.reveal = false;
        self.notice = None;
        self.port_text = id
            .as_deref()
            .and_then(|id| hosts.iter().find(|h| h.id == id))
            .map(|h| h.port.to_string())
            .unwrap_or_default();
        self.selected = id;
    }

    /// Saves what's pending for the selected host: a typed password, and
    /// the keyring entry's move after an address or user change. Called on
    /// focus changes, on switching hosts and before the window closes.
    pub fn flush(&mut self, hosts: &[Host]) {
        let Some(h) = self.selected.as_deref().and_then(|id| hosts.iter().find(|h| h.id == id)) else { return };
        let h = h.clone();
        self.commit_account(&h);
        if !self.password.is_empty() && h.ready() && self.keyring {
            match self.store.set(&h.account(), &self.password) {
                Ok(()) => {
                    self.password.clear();
                    self.saved.insert(h.account(), true);
                    if self.notice.as_ref().is_some_and(|n| n.host == h.id) {
                        self.notice = None;
                    }
                }
                Err(e) => {
                    tracing::warn!("keyring unavailable: {e:#}");
                    self.notice = Some(Notice { host: h.id.clone(), text: "Couldn't save the password to the keyring.".into() });
                }
            }
        }
    }

    /// Moves a stored password when the host's account name changed.
    fn commit_account(&mut self, h: &Host) {
        let new = h.account();
        let Some(old) = self.committed.insert(h.id.clone(), new.clone()) else { return };
        if old == new || !self.keyring {
            return;
        }
        let moved = (|| -> Result<bool> {
            let Some(pw) = self.store.get(&old)? else { return Ok(false) };
            if self.store.get(&new)?.is_none() {
                self.store.set(&new, &pw)?;
            }
            self.store.delete(&old)?;
            Ok(true)
        })();
        match moved {
            Ok(true) => tracing::debug!("moved stored password from {old} to {new}"),
            Ok(false) => {}
            Err(e) => tracing::warn!("keyring unavailable: {e:#}"),
        }
        self.saved.remove(&old);
        self.saved.remove(&new);
    }

    /// The account the password of `h` is stored under right now.
    fn account_of(&mut self, h: &Host) -> String {
        self.committed.entry(h.id.clone()).or_insert_with(|| h.account()).clone()
    }

    fn has_saved(&mut self, account: &str) -> bool {
        if !self.keyring {
            return false;
        }
        let store = &self.store;
        *self.saved.entry(account.to_owned()).or_insert_with(|| matches!(store.get(account), Ok(Some(_))))
    }

    /// Forgets cached keyring answers, e.g. after a session dropped a
    /// rejected password.
    pub fn refresh_saved(&mut self) {
        self.saved.clear();
    }

    pub fn ui(&mut self, ui: &mut Ui, hosts: &mut Vec<Host>, connected: Option<&str>) -> Vec<Action> {
        // Fonts set in `new` take effect from the next pass.
        if !ui.ctx().fonts(|f| f.definitions().families.contains_key(&theme::semibold())) {
            ui.ctx().request_repaint();
            return Vec::new();
        }
        let before = hosts.clone();
        let mut actions = Vec::new();
        if self.selected.as_ref().is_none_or(|id| !hosts.iter().any(|h| &h.id == id)) {
            let first = hosts.first().map(|h| h.id.clone());
            self.selected = None;
            self.switch_to(hosts, first);
        }
        if self.logo.is_none() {
            self.logo = load_logo(ui.ctx());
        }
        let pal = self.pal;
        egui::Panel::left("hosts-sidebar")
            .resizable(false)
            .exact_size(SIDEBAR_WIDTH)
            .frame(Frame::new().fill(pal.sidebar).inner_margin(Margin { left: 12, right: 12, top: 18, bottom: 10 }))
            .show(ui, |ui| self.sidebar(ui, hosts, connected));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.bg).inner_margin(Margin { left: 32, right: 32, top: 26, bottom: 20 }))
            .show(ui, |ui| {
                let selected = self.selected.clone().and_then(|id| hosts.iter().position(|h| h.id == id));
                match selected {
                    Some(i) => self.details(ui, hosts, i, connected, &mut actions),
                    None => self.empty(ui, hosts),
                }
            });
        self.remove_dialog(ui.ctx(), hosts, connected, &mut actions);
        if *hosts != before {
            actions.push(Action::Changed);
        }
        actions
    }

    fn add_host(&mut self, hosts: &mut Vec<Host>) {
        let host = Host::default();
        let id = host.id.clone();
        hosts.push(host);
        self.switch_to(hosts, Some(id));
        self.focus_address = true;
    }

    fn sidebar(&mut self, ui: &mut Ui, hosts: &mut Vec<Host>, connected: Option<&str>) {
        let pal = self.pal;
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            // The bottom bar: add and remove.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if theme::icon_button(ui, &pal, Icon::Plus, 28.0, true).on_hover_text("Add a host").clicked() {
                    self.add_host(hosts);
                }
                let can_remove = self.selected.is_some();
                if theme::icon_button(ui, &pal, Icon::Minus, 28.0, can_remove)
                    .on_hover_text("Remove the selected host")
                    .clicked()
                {
                    self.confirm_remove = self.selected.clone();
                }
            });
            let y = ui.cursor().bottom() - 4.0;
            ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, pal.border));
            ui.add_space(10.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("HOSTS").font(theme::font_semibold(11.0)).color(pal.weak).extra_letter_spacing(0.6));
                });
                ui.add_space(2.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut pick = None;
                    for h in hosts.iter() {
                        let selected = self.selected.as_deref() == Some(&h.id);
                        let on = connected == Some(h.id.as_str());
                        if self.host_row(ui, h, selected, on).clicked() {
                            pick = Some(h.id.clone());
                        }
                    }
                    if let Some(id) = pick {
                        self.switch_to(hosts, Some(id));
                    }
                    if hosts.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            ui.label(RichText::new("No hosts yet").color(pal.weak));
                        });
                    }
                });
            });
        });
    }

    fn host_row(&self, ui: &mut Ui, h: &Host, selected: bool, connected: bool) -> egui::Response {
        let pal = self.pal;
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
        let p = ui.painter();
        let fill = if selected {
            pal.selected
        } else if response.hovered() {
            pal.hover
        } else {
            Color32::TRANSPARENT
        };
        p.rect_filled(rect, 10.0, fill);
        let size = 34.0;
        let av = egui::Rect::from_min_size(rect.min + vec2(10.0, (rect.height() - size) / 2.0), vec2(size, size));
        let ring = if selected { pal.selected } else if response.hovered() { pal.hover } else { pal.sidebar };
        theme::avatar(p, &pal, av, &h.id, h.display_name(), connected, ring);
        let x = av.right() + 12.0;
        let width = rect.right() - x - 8.0;
        let line = |text: &str, font: egui::FontId, color: Color32| {
            let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
            job.wrap = TextWrapping::truncate_at_width(width);
            ui.painter().layout_job(job)
        };
        let name = line(h.display_name(), theme::font_semibold(14.0), pal.text);
        let sub = if connected {
            "Connected".to_owned()
        } else if h.ready() {
            format!("{}@{}", h.user.trim(), h.address.trim())
        } else {
            "Not set up".to_owned()
        };
        let sub_color = if connected { pal.success } else { pal.weak };
        let sub = line(&sub, theme::font(12.0), sub_color);
        let top = rect.center().y - (name.size().y + sub.size().y + 2.0) / 2.0;
        let sub_top = top + name.size().y + 2.0;
        p.galley(egui::pos2(x, top), name, pal.text);
        p.galley(egui::pos2(x, sub_top), sub, sub_color);
        response
    }

    fn empty(&mut self, ui: &mut Ui, hosts: &mut Vec<Host>) {
        let pal = self.pal;
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add_space((ui.available_height() / 2.0 - 150.0).max(20.0));
            if let Some(logo) = &self.logo {
                ui.add(egui::Image::new(logo).fit_to_exact_size(vec2(96.0, 96.0)));
            }
            ui.add_space(14.0);
            ui.label(RichText::new("Add your first Mac").font(theme::font_semibold(22.0)).color(pal.text));
            ui.add_space(2.0);
            ui.label(
                RichText::new("Turn on Screen Sharing on the Mac in System Settings → General → Sharing,\nthen add it here. It will show up in pippin's tray menu.")
                    .font(theme::font(14.0))
                    .color(pal.weak),
            );
            ui.add_space(16.0);
            if theme::button(ui, &pal, Kind::Primary, Some(Icon::Plus), "Add Host", true).clicked() {
                self.add_host(hosts);
            }
        });
    }

    fn details(&mut self, ui: &mut Ui, hosts: &mut [Host], i: usize, connected: Option<&str>, actions: &mut Vec<Action>) {
        let pal = self.pal;
        let account = self.account_of(&hosts[i]);
        let saved = self.has_saved(&account);
        let h = &mut hosts[i];
        let is_connected = connected == Some(h.id.as_str());
        let other_connected = connected.is_some() && !is_connected;
        let can_connect = h.ready() && (saved || !self.password.is_empty());

        // Header: avatar, name and status, and the main action.
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let av = egui::Rect::from_min_size(header.min, vec2(56.0, 56.0));
        theme::avatar(ui.painter(), &pal, av, &h.id, h.display_name(), is_connected, pal.bg);
        let (dot, status) = if is_connected {
            (pal.success, "Connected")
        } else if !h.ready() {
            (pal.weak, "Add an address and user to connect")
        } else if !saved && self.keyring {
            (Color32::from_rgb(0xe8, 0xa3, 0x3d), "Needs a password")
        } else {
            (pal.weak, "Not connected")
        };
        let text = egui::Rect::from_min_max(egui::pos2(av.right() + 16.0, header.top() + 4.0), header.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(h.display_name()).font(theme::font_semibold(22.0)).color(pal.text));
            theme::status(ui, dot, status, pal.weak);
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(header).layout(Layout::right_to_left(Align::Center)), |ui| {
            if is_connected {
                if theme::button(ui, &pal, Kind::Danger, Some(Icon::Stop), "Disconnect", true).clicked() {
                    actions.push(Action::Disconnect);
                }
            } else {
                let label = if other_connected { "Switch to This Mac" } else { "Connect" };
                if theme::button(ui, &pal, Kind::Primary, Some(Icon::Play), label, can_connect).clicked() {
                    actions.push(Action::Connect(h.id.clone()));
                }
            }
        });
        ui.add_space(22.0);

        if let Some(n) = self.notice.as_ref().filter(|n| n.host == h.id) {
            Frame::new()
                .fill(pal.accent.gamma_multiply(0.14))
                .stroke(egui::Stroke::new(1.0, pal.accent.gamma_multiply(0.5)))
                .corner_radius(10)
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&n.text).color(pal.text));
                });
            ui.add_space(6.0);
        }

        let mut lost_focus = false;
        let mut submit = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::section_title(ui, &pal, "Connection");
            theme::card(ui, &pal, |ui| {
                theme::row(ui, &pal, true, "Name", None, |ui| {
                    field(ui, &mut h.name, "Studio", FIELD_WIDTH);
                });
                theme::row(ui, &pal, false, "Address", Some("Host name or IPv4 address"), |ui| {
                    let port = field(ui, &mut self.port_text, "5900", 64.0);
                    if port.changed()
                        && let Ok(p) = self.port_text.trim().parse::<u16>()
                        && p > 0
                    {
                        h.port = p;
                    }
                    if port.lost_focus() {
                        self.port_text = h.port.to_string();
                        lost_focus = true;
                    }
                    ui.label(RichText::new(":").color(pal.weak));
                    let r = field(ui, &mut h.address, "my-mac.local", FIELD_WIDTH - 64.0 - 18.0);
                    if std::mem::take(&mut self.focus_address) {
                        r.request_focus();
                    }
                    lost_focus |= r.lost_focus();
                });
                theme::row(ui, &pal, false, "User", Some("The macOS account name"), |ui| {
                    lost_focus |= field(ui, &mut h.user, "alice", FIELD_WIDTH).lost_focus();
                });
                let caption = if !self.keyring {
                    "No keyring available"
                } else if saved {
                    "Saved in your keyring"
                } else {
                    "Kept in your keyring"
                };
                theme::row(ui, &pal, false, "Password", Some(caption), |ui| {
                    let eye = if self.reveal { Icon::EyeOff } else { Icon::Eye };
                    if theme::icon_button(ui, &pal, eye, 28.0, true)
                        .on_hover_text(if self.reveal { "Hide password" } else { "Show password" })
                        .clicked()
                    {
                        self.reveal = !self.reveal;
                    }
                    let hint = if saved { "••••••••  (saved)" } else { "Required" };
                    let r = ui.add(
                        TextEdit::singleline(&mut self.password)
                            .password(!self.reveal)
                            .hint_text(hint)
                            .desired_width(FIELD_WIDTH - 34.0)
                            .min_size(vec2(0.0, theme::CONTROL_HEIGHT))
                            .margin(vec2(10.0, 7.0))
                            .font(theme::font(14.0)),
                    );
                    lost_focus |= r.lost_focus();
                    submit |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
            });

            ui.add_space(18.0);
            theme::section_title(ui, &pal, "Session");
            theme::card(ui, &pal, |ui| {
                theme::row(ui, &pal, true, "Screen", Some("Whose desktop the window shows"), |ui| {
                    theme::segmented(
                        ui,
                        &pal,
                        &mut h.session,
                        &[(Session::Share, "Shared screen"), (Session::Alt, "Separate login")],
                    );
                });
                theme::row(ui, &pal, false, "Half resolution", Some("Less bandwidth, softer text"), |ui| {
                    theme::toggle(ui, &pal, &mut h.half_resolution);
                });
                theme::row(ui, &pal, false, "Start with sound on", Some("Switch it any time from the session toolbar"), |ui| {
                    theme::toggle(ui, &pal, &mut h.sound);
                });
                theme::row(ui, &pal, false, "Swap Ctrl and ⌘", Some("Ctrl acts as Command, Super as Control"), |ui| {
                    theme::toggle(ui, &pal, &mut h.swap_ctrl_cmd);
                });
            });
            if is_connected {
                ui.add_space(10.0);
                ui.label(RichText::new("Changes apply the next time you connect.").font(theme::font(12.0)).color(pal.weak));
            }
            ui.add_space(8.0);
        });

        if lost_focus {
            self.flush(hosts);
        }
        if submit && hosts[i].ready() && self.has_saved(&hosts[i].account()) && connected.is_none() {
            actions.push(Action::Connect(hosts[i].id.clone()));
        }
        // Connecting saves the typed password first.
        if actions.iter().any(|a| matches!(a, Action::Connect(_))) {
            self.flush(hosts);
        }
    }

    fn remove_dialog(&mut self, ctx: &egui::Context, hosts: &mut Vec<Host>, connected: Option<&str>, actions: &mut Vec<Action>) {
        let Some(id) = self.confirm_remove.clone() else { return };
        let Some(h) = hosts.iter().find(|h| h.id == id) else {
            self.confirm_remove = None;
            return;
        };
        let pal = self.pal;
        let name = h.display_name().to_owned();
        let mut close = false;
        let mut remove = false;
        let modal = egui::Modal::new(Id::new("remove-host"))
            .backdrop_color(Color32::from_black_alpha(if pal.dark { 140 } else { 70 }))
            .frame(
                Frame::new()
                    .fill(pal.card)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .corner_radius(14)
                    .inner_margin(Margin::same(22))
                    .shadow(ctx.global_style().visuals.window_shadow),
            )
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new(format!("Remove “{name}”?")).font(theme::font_semibold(17.0)).color(pal.text));
                ui.add_space(4.0);
                ui.label(RichText::new("Its saved password is deleted from the keyring too.").color(pal.weak));
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if theme::button(ui, &pal, Kind::Danger, None, "Remove", true).clicked() {
                        remove = true;
                    }
                    if theme::button(ui, &pal, Kind::Secondary, None, "Cancel", true).clicked() {
                        close = true;
                    }
                });
            });
        if modal.should_close() || close {
            self.confirm_remove = None;
        }
        if remove {
            self.confirm_remove = None;
            let account = self.committed.remove(&id).unwrap_or_else(|| h.account());
            if self.keyring
                && let Err(e) = self.store.delete(&account)
            {
                tracing::warn!("keyring unavailable: {e:#}");
            }
            self.saved.remove(&account);
            if connected == Some(id.as_str()) {
                actions.push(Action::Disconnect);
            }
            let index = hosts.iter().position(|h| h.id == id).unwrap_or(0);
            hosts.retain(|h| h.id != id);
            self.selected = None;
            let next = hosts.get(index.min(hosts.len().saturating_sub(1))).map(|h| h.id.clone());
            self.switch_to(hosts, next);
        }
    }
}

fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .min_size(vec2(0.0, theme::CONTROL_HEIGHT))
            .margin(vec2(10.0, 7.0))
            .font(theme::font(14.0)),
    )
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(LOGO).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("pippin-logo", color, egui::TextureOptions::LINEAR))
}

/// The palette for the desktop's color scheme: the freedesktop appearance
/// portal, then the window's theme, then dark.
pub fn system_palette(window_theme: Option<winit::window::Theme>) -> Palette {
    match crate::portal::color_scheme() {
        Some(crate::portal::Scheme::Dark) => Palette::dark(),
        Some(crate::portal::Scheme::Light) => Palette::light(),
        None => match window_theme {
            Some(winit::window::Theme::Light) => Palette::light(),
            _ => Palette::dark(),
        },
    }
}

/// [`HostsUi`] in a window of its own.
pub struct HostsWindow {
    pub window: Arc<Window>,
    gpu: super::surface::EguiSurface,
    pub ui: HostsUi,
    pub repaint_at: Option<Instant>,
}

impl HostsWindow {
    pub fn open(
        el: &ActiveEventLoop,
        instance: &wgpu::Instance,
        store: Arc<dyn Store>,
        keyring: bool,
        token: Option<String>,
    ) -> Result<Self> {
        use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
        let mut attrs = super::app_window_attributes()
            .with_title("pippin")
            .with_inner_size(LogicalSize::new(920.0, 700.0))
            .with_min_inner_size(LogicalSize::new(760.0, 500.0));
        if let Some(token) = token {
            attrs = attrs.with_activation_token(winit::window::ActivationToken::from_raw(token));
        }
        let window = Arc::new(el.create_window(attrs).context("creating the Hosts window")?);
        let ctx = egui::Context::default();
        let pal = system_palette(window.theme());
        let gpu = super::surface::EguiSurface::new(instance, window.clone(), ctx.clone(), pal.bg)?;
        let ui = HostsUi::new(&ctx, pal, store, keyring);
        window.request_redraw();
        Ok(Self { window, gpu, ui, repaint_at: None })
    }

    /// Feeds a window event; returns true when the window asked to close.
    pub fn event(&mut self, event: &WindowEvent) -> bool {
        let repaint = self.gpu.on_window_event(event);
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::Resized(size) => self.gpu.resize(*size),
            _ => {}
        }
        if repaint {
            self.window.request_redraw();
        }
        false
    }

    pub fn redraw(&mut self, hosts: &mut Vec<Host>, connected: Option<&str>) -> Vec<Action> {
        let mut actions = Vec::new();
        let ui = &mut self.ui;
        let delay = self.gpu.frame(|root| actions = ui.ui(root, hosts, connected));
        self.repaint_at = delay.filter(|d| *d < Duration::from_secs(3600)).map(|d| Instant::now() + d);
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::tests::Mem;

    fn studio() -> Host {
        Host {
            id: "studio".into(),
            name: "Studio".into(),
            address: "studio.local".into(),
            user: "alice".into(),
            ..Default::default()
        }
    }

    fn render(
        name: &str,
        pal: Palette,
        hosts: Vec<Host>,
        connected: Option<&'static str>,
        store: Arc<Mem>,
        setup: fn(&mut HostsUi, &[Host]),
    ) {
        let state = (None::<HostsUi>, hosts);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(920.0, 700.0))
            .with_pixels_per_point(1.0)
            .build_ui_state(
                move |ui, state: &mut (Option<HostsUi>, Vec<Host>)| {
                    let hosts_ui = state.0.get_or_insert_with(|| {
                        let mut h = HostsUi::new(ui.ctx(), pal, store.clone(), true);
                        setup(&mut h, &state.1);
                        h
                    });
                    hosts_ui.ui(ui, &mut state.1, connected);
                },
                state,
            );
        harness.run_steps(4);
        // Screenshots for eyeballing the design go to PIPPIN_UI_SHOTS.
        if let Some(dir) = std::env::var_os("PIPPIN_UI_SHOTS") {
            match harness.render() {
                Ok(img) => img.save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap(),
                Err(e) => eprintln!("no renderer: {e}"),
            }
        }
    }

    #[test]
    #[ignore = "renders with a GPU or software adapter; set PIPPIN_UI_SHOTS to keep the images"]
    fn renders_hosts_window() {
        let store = Arc::new(Mem::default());
        store.set("alice@studio.local:5900", "pw").unwrap();
        let office = Host {
            id: "office".into(),
            name: "Office iMac".into(),
            address: "10.0.0.42".into(),
            user: "bob".into(),
            ..Default::default()
        };
        let hosts = vec![studio(), office, Host { id: "new".into(), ..Default::default() }];
        for (name, pal) in [("dark", Palette::dark()), ("light", Palette::light())] {
            render(&format!("hosts-{name}"), pal, hosts.clone(), Some("studio"), store.clone(), |_, _| {});
            render(&format!("empty-{name}"), pal, Vec::new(), None, store.clone(), |_, _| {});
            render(&format!("office-{name}"), pal, hosts.clone(), None, store.clone(), |ui, hosts| {
                ui.select(hosts, Some("office"), Some("Enter your password for Office iMac to connect.".into()));
            });
            render(&format!("remove-{name}"), pal, hosts.clone(), None, store.clone(), |ui, hosts| {
                ui.select(hosts, Some("new"), None);
                ui.confirm_remove = Some("new".into());
            });
        }
    }

    #[test]
    fn editing_the_address_moves_the_saved_password() {
        let store = Arc::new(Mem::default());
        store.set("alice@studio.local:5900", "pw").unwrap();
        let ctx = egui::Context::default();
        let mut ui = HostsUi::new(&ctx, Palette::dark(), store.clone(), true);
        let mut hosts = vec![studio()];
        ui.select(&hosts, Some("studio"), None);
        assert_eq!(ui.account_of(&hosts[0]), "alice@studio.local:5900");
        hosts[0].address = "studio.lan".into();
        ui.flush(&hosts);
        assert_eq!(store.get("alice@studio.lan:5900").unwrap().as_deref(), Some("pw"));
        assert_eq!(store.get("alice@studio.local:5900").unwrap(), None);
    }

    #[test]
    fn a_typed_password_is_saved_once_the_host_is_ready() {
        let store = Arc::new(Mem::default());
        let ctx = egui::Context::default();
        let mut ui = HostsUi::new(&ctx, Palette::dark(), store.clone(), true);
        let mut hosts = vec![Host { id: "n".into(), ..Default::default() }];
        ui.select(&hosts, Some("n"), None);
        ui.password = "secret".into();
        ui.flush(&hosts);
        assert_eq!(ui.password, "secret", "kept until there is an account to save it under");
        hosts[0].address = "mac".into();
        hosts[0].user = "bob".into();
        ui.flush(&hosts);
        assert!(ui.password.is_empty());
        assert_eq!(store.get("bob@mac:5900").unwrap().as_deref(), Some("secret"));
    }
}

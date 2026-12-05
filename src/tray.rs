// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 pippin contributors.

//! Tray mode: what `pippin` runs without a host. An icon in the panel lists
//! the saved hosts; picking one starts a session, and "Hosts…" opens the
//! Hosts window to add, edit and remove them.
//!
//! Each session is a separate `pippin <host>` process, so the viewer runs
//! exactly as it does from the command line and a crash in it can't take
//! the tray down. The media ports are fixed, so there is one session at a
//! time; picking another host replaces it.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ksni::blocking::TrayMethods;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::credentials::{self, Store};
use crate::hosts::{self, Host};
use crate::ui::hosts::{Action, HostsWindow};

/// The tray glyph at 22, 32, 48 and 64 px: idle and connected, each in a
/// light version for dark panels and a dark one for light panels.
macro_rules! glyphs {
    ($name:literal) => {
        [
            include_bytes!(concat!("../assets/icons/tray-", $name, "-22.png")).as_slice(),
            include_bytes!(concat!("../assets/icons/tray-", $name, "-32.png")).as_slice(),
            include_bytes!(concat!("../assets/icons/tray-", $name, "-48.png")).as_slice(),
            include_bytes!(concat!("../assets/icons/tray-", $name, "-64.png")).as_slice(),
        ]
    };
}
const GLYPHS_LIGHT: [&[u8]; 4] = glyphs!("light");
const GLYPHS_LIGHT_CONNECTED: [&[u8]; 4] = glyphs!("light-connected");
const GLYPHS_DARK: [&[u8]; 4] = glyphs!("dark");
const GLYPHS_DARK_CONNECTED: [&[u8]; 4] = glyphs!("dark-connected");

#[derive(Debug)]
pub enum Event {
    /// Start a session with a saved host. `token` is the XDG activation
    /// token of the click, passed on so the viewer window gets focus.
    Connect { id: String, token: Option<String> },
    Disconnect,
    ShowHosts { token: Option<String> },
    Quit,
    SessionEnded { pid: u32, ok: bool },
}

/// What the tray shows; kept in step with the app by [`App::sync_tray`].
struct Tray {
    /// The panel is light, so the glyph is drawn dark.
    light_panel: bool,
    /// Id and name of each saved host, in order.
    hosts: Vec<(String, String)>,
    connected: Option<String>,
    proxy: EventLoopProxy<Event>,
}

/// The token of the click being handled. It can arrive a little after the
/// click (KDE), or never.
fn click_token() -> Option<String> {
    for _ in 0..20 {
        if let Some(t) = ksni::current_xdg_activation_token() {
            return Some(t);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    None
}

/// Menu labels treat `_` as a mnemonic marker; show it literally.
fn label(text: &str) -> String {
    text.replace('_', "__")
}

impl ksni::Tray for Tray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "pippin".into()
    }

    fn title(&self) -> String {
        "pippin".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        static ICONS: OnceLock<[Vec<ksni::Icon>; 4]> = OnceLock::new();
        let icons = ICONS.get_or_init(|| {
            [GLYPHS_LIGHT, GLYPHS_LIGHT_CONNECTED, GLYPHS_DARK, GLYPHS_DARK_CONNECTED].map(|set| pixmaps(&set))
        });
        icons[usize::from(self.light_panel) * 2 + usize::from(self.connected.is_some())].clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let name = self.connected.as_ref().and_then(|id| self.hosts.iter().find(|(h, _)| h == id));
        ksni::ToolTip {
            title: "pippin".into(),
            description: match name {
                Some((_, name)) => format!("Connected to {name}"),
                None => "Not connected".into(),
            },
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{CheckmarkItem, StandardItem};
        let mut items: Vec<ksni::MenuItem<Self>> = Vec::new();
        if self.hosts.is_empty() {
            items.push(StandardItem { label: "No hosts yet".into(), enabled: false, ..Default::default() }.into());
        }
        for (id, name) in &self.hosts {
            if self.connected.as_ref() == Some(id) {
                items.push(
                    CheckmarkItem {
                        label: label(name),
                        checked: true,
                        // Already showing; nothing to do.
                        activate: Box::new(|_| {}),
                        ..Default::default()
                    }
                    .into(),
                );
            } else {
                let id = id.clone();
                items.push(
                    StandardItem {
                        label: label(name),
                        icon_name: "computer".into(),
                        activate: Box::new(move |t: &mut Self| {
                            let _ = t.proxy.send_event(Event::Connect { id: id.clone(), token: click_token() });
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }
        items.push(ksni::MenuItem::Separator);
        if self.connected.is_some() {
            items.push(
                StandardItem {
                    label: "Disconnect".into(),
                    icon_name: "network-disconnect".into(),
                    activate: Box::new(|t: &mut Self| {
                        let _ = t.proxy.send_event(Event::Disconnect);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(
            StandardItem {
                label: "Hosts…".into(),
                icon_name: "configure".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.proxy.send_event(Event::ShowHosts { token: click_token() });
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(ksni::MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.proxy.send_event(Event::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

/// PNGs as the ARGB32 (network byte order) pixmaps the tray protocol wants.
fn pixmaps(pngs: &[&[u8]]) -> Vec<ksni::Icon> {
    pngs.iter()
        .filter_map(|png| {
            let img = image::load_from_memory(png).ok()?.into_rgba8();
            let data = img.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            Some(ksni::Icon { width: img.width() as i32, height: img.height() as i32, data })
        })
        .collect()
}

struct Running {
    host: String,
    pid: u32,
    /// We asked it to stop, so its exit status means nothing.
    stopping: bool,
}

struct App {
    proxy: EventLoopProxy<Event>,
    instance: wgpu::Instance,
    store: Arc<dyn Store>,
    keyring: bool,
    path: PathBuf,
    hosts: Vec<Host>,
    tray: Option<ksni::blocking::Handle<Tray>>,
    window: Option<HostsWindow>,
    session: Option<Running>,
    /// A session to start once the running one has exited.
    pending: Option<(String, Option<String>)>,
    /// Open the Hosts window once the event loop runs, with this token.
    open_on_start: Option<Option<String>>,
}

impl App {
    fn connected(&self) -> Option<&str> {
        self.session.as_ref().filter(|s| !s.stopping).map(|s| s.host.as_str())
    }

    fn sync_tray(&self) {
        let Some(tray) = &self.tray else { return };
        let hosts = self.hosts.iter().map(|h| (h.id.clone(), h.display_name().to_owned())).collect();
        let connected = self.connected().map(str::to_owned);
        tray.update(move |t| {
            t.hosts = hosts;
            t.connected = connected;
        });
    }

    fn save(&self) {
        if let Err(e) = hosts::save(&self.path, &self.hosts) {
            tracing::warn!("couldn't save hosts: {e:#}");
        }
    }

    fn redraw_window(&self) {
        if let Some(w) = &self.window {
            w.window.request_redraw();
        }
    }

    /// Opens the Hosts window, or brings it forward; optionally selects a
    /// host and says why.
    fn show_hosts(&mut self, el: &ActiveEventLoop, token: Option<String>, select: Option<(&str, String)>) {
        if self.window.is_none() {
            match HostsWindow::open(el, &self.instance, self.store.clone(), self.keyring, token) {
                Ok(w) => self.window = Some(w),
                Err(e) => {
                    tracing::error!("{e:#}");
                    notify(&format!("Couldn't open the Hosts window: {e:#}"));
                    return;
                }
            }
        } else if let Some(w) = &self.window {
            w.window.focus_window();
        }
        if let Some(w) = &mut self.window {
            if let Some((id, notice)) = select {
                w.ui.select(&self.hosts, Some(id), Some(notice));
            }
            w.window.request_redraw();
        }
    }

    fn connect(&mut self, el: &ActiveEventLoop, id: &str, token: Option<String>) {
        let Some(host) = self.hosts.iter().find(|h| h.id == id).cloned() else { return };
        if !host.ready() {
            let notice = "Add the Mac's address and your user name to connect.".to_owned();
            return self.show_hosts(el, token, Some((id, notice)));
        }
        if self.keyring && !matches!(self.store.get(&host.account()), Ok(Some(_))) {
            let notice = format!("Enter your password for {} to connect.", host.display_name());
            return self.show_hosts(el, token, Some((id, notice)));
        }
        match &mut self.session {
            Some(s) if s.host == id && !s.stopping => {}
            Some(s) => {
                // One session at a time: start this one when that one exits.
                s.stopping = true;
                terminate(s.pid);
                self.pending = Some((id.to_owned(), token));
            }
            None => self.spawn(&host, token),
        }
        self.sync_tray();
        self.redraw_window();
    }

    fn spawn(&mut self, host: &Host, token: Option<String>) {
        match spawn_session(host, token, self.proxy.clone()) {
            Ok(pid) => {
                tracing::info!("started a session with {} (pid {pid})", host.display_name());
                self.session = Some(Running { host: host.id.clone(), pid, stopping: false });
            }
            Err(e) => {
                tracing::error!("{e:#}");
                notify(&format!("Couldn't start a session: {e:#}"));
            }
        }
    }

    fn disconnect(&mut self) {
        self.pending = None;
        if let Some(s) = &mut self.session
            && !s.stopping
        {
            s.stopping = true;
            terminate(s.pid);
        }
        self.sync_tray();
        self.redraw_window();
    }

    fn handle(&mut self, el: &ActiveEventLoop, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Connect(id) => self.connect(el, &id, None),
                Action::Disconnect => self.disconnect(),
                Action::Changed => {
                    self.save();
                    self.sync_tray();
                }
            }
        }
    }

    fn close_window(&mut self, el: &ActiveEventLoop) {
        if let Some(mut w) = self.window.take() {
            w.ui.flush(&self.hosts);
        }
        // Without a tray the window is all there is.
        if self.tray.is_none() {
            self.quit(el);
        }
    }

    fn quit(&mut self, el: &ActiveEventLoop) {
        if let Some(w) = &mut self.window {
            w.ui.flush(&self.hosts);
        }
        self.pending = None;
        if let Some(s) = &self.session {
            terminate(s.pid);
        }
        if let Some(tray) = self.tray.take() {
            tray.shutdown().wait();
        }
        el.exit();
    }
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(token) = self.open_on_start.take() {
            self.show_hosts(el, token, None);
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: Event) {
        tracing::debug!("tray event: {event:?}");
        match event {
            Event::Connect { id, token } => self.connect(el, &id, token),
            Event::Disconnect => self.disconnect(),
            Event::ShowHosts { token } => self.show_hosts(el, token, None),
            Event::Quit => self.quit(el),
            Event::SessionEnded { pid, ok } => {
                let Some(s) = self.session.take_if(|s| s.pid == pid) else { return };
                if !ok && !s.stopping {
                    // It may have dropped a rejected password.
                    if let Some(w) = &mut self.window {
                        w.ui.refresh_saved();
                    }
                }
                if let Some((id, token)) = self.pending.take()
                    && let Some(host) = self.hosts.iter().find(|h| h.id == id).cloned()
                {
                    self.spawn(&host, token);
                }
                self.sync_tray();
                self.redraw_window();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(w) = self.window.as_mut().filter(|w| w.window.id() == id) else { return };
        if matches!(event, WindowEvent::RedrawRequested) {
            let connected = self.session.as_ref().filter(|s| !s.stopping).map(|s| s.host.clone());
            let actions = w.redraw(&mut self.hosts, connected.as_deref());
            return self.handle(el, actions);
        }
        if w.event(&event) {
            self.close_window(el);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(w) = &mut self.window else {
            return el.set_control_flow(ControlFlow::Wait);
        };
        match w.repaint_at {
            Some(t) if Instant::now() >= t => {
                w.repaint_at = None;
                w.window.request_redraw();
                el.set_control_flow(ControlFlow::Wait);
            }
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

/// Starts `pippin <host>` and reports its exit as [`Event::SessionEnded`].
fn spawn_session(host: &Host, token: Option<String>, proxy: EventLoopProxy<Event>) -> Result<u32> {
    // After an upgrade the running binary may be gone; fall back to PATH.
    let exe = std::env::current_exe().ok().filter(|p| p.exists()).unwrap_or_else(|| PathBuf::from("pippin"));
    let mut cmd = Command::new(exe);
    cmd.args(host.args()).stdin(Stdio::null());
    match token {
        Some(t) => cmd.env("XDG_ACTIVATION_TOKEN", t),
        None => cmd.env_remove("XDG_ACTIVATION_TOKEN"),
    };
    let mut child = cmd.spawn().context("starting the viewer")?;
    let pid = child.id();
    std::thread::Builder::new()
        .name("session-wait".into())
        .spawn(move || {
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            let _ = proxy.send_event(Event::SessionEnded { pid, ok });
        })
        .context("spawning the session watcher")?;
    Ok(pid)
}

fn terminate(pid: u32) {
    // SAFETY: kill has no memory effects; pid is our own child.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

/// A desktop notification; best effort, as the tray has no terminal.
fn notify(message: &str) {
    let _ = Command::new("notify-send")
        .args(["--app-name=pippin", "--icon=pippin", "pippin", message])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Where a running tray listens for other launches.
fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    // SAFETY: getuid has no failure modes.
    dir.join(format!("pippin-{}.sock", unsafe { libc::getuid() }))
}

/// Asks a running tray to show its window. Returns false if none answers.
fn signal_running(path: &Path, token: Option<&str>) -> bool {
    let Ok(mut stream) = UnixStream::connect(path) else { return false };
    writeln!(stream, "show {}", token.unwrap_or("")).is_ok()
}

/// Takes over the socket and forwards each launch's request as an event.
fn listen(path: &Path, proxy: EventLoopProxy<Event>) -> Result<()> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))?;
    std::thread::Builder::new().name("tray-socket".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_ok()
                && let Some(rest) = line.trim_end().strip_prefix("show")
            {
                let token = Some(rest.trim().to_owned()).filter(|t| !t.is_empty());
                let _ = proxy.send_event(Event::ShowHosts { token });
            }
        }
    })?;
    Ok(())
}

pub fn run(store: Arc<dyn Store>) -> Result<()> {
    let launch_token = std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty());
    let socket = socket_path();
    if signal_running(&socket, launch_token.as_deref()) {
        tracing::info!("pippin is already running; showing its Hosts window");
        return Ok(());
    }
    let path = hosts::default_path()?;
    let hosts = hosts::load(&path).unwrap_or_else(|e| {
        tracing::error!("{e:#}");
        notify(&format!("Couldn't read the saved hosts: {e:#}"));
        Vec::new()
    });
    let event_loop = EventLoop::<Event>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    if let Err(e) = listen(&socket, proxy.clone()) {
        tracing::warn!("other launches won't find this one: {e:#}");
    }
    // Panels follow the color scheme; with no preference, assume a dark one.
    let light_panel = crate::portal::color_scheme() == Some(crate::portal::Scheme::Light);
    let tray = Tray { light_panel, hosts: Vec::new(), connected: None, proxy: proxy.clone() };
    let tray = match tray.spawn() {
        Ok(handle) => Some(handle),
        Err(e) => {
            tracing::warn!("no system tray ({e}); showing the Hosts window instead");
            None
        }
    };
    // The window opens by itself on first run, or when there is no tray to
    // open it from.
    let open = (hosts.is_empty() || tray.is_none()).then_some(launch_token);
    let keyring = credentials::available(store.as_ref(), "pippin-probe");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
        event_loop.owned_display_handle(),
    )));
    let mut app = App {
        proxy,
        instance,
        store,
        keyring,
        path,
        hosts,
        tray,
        window: None,
        session: None,
        pending: None,
        open_on_start: open,
    };
    app.sync_tray();
    let result = event_loop.run_app(&mut app);
    let _ = std::fs::remove_file(&socket);
    result.context("running the event loop")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixmaps_are_argb() {
        let icons = pixmaps(&GLYPHS_LIGHT);
        assert_eq!(icons.len(), 4);
        let i = &icons[0];
        assert_eq!((i.width, i.height, i.data.len()), (22, 22, 22 * 22 * 4));
        // The corner is transparent; the inner window is opaque.
        assert_eq!(i.data[0], 0);
        let pip = ((12 * 22) + 13) * 4;
        assert_eq!(i.data[pip], 255);
    }

    #[test]
    fn labels_escape_mnemonics() {
        assert_eq!(label("my_mac"), "my__mac");
    }

    #[test]
    fn a_second_launch_reaches_the_first() {
        let path = std::env::temp_dir().join(format!("pippin-test-{}.sock", uuid::Uuid::new_v4()));
        assert!(!signal_running(&path, None));
        let listener = UnixListener::bind(&path).unwrap();
        assert!(signal_running(&path, Some("tok")));
        let (stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        assert_eq!(line, "show tok\n");
        std::fs::remove_file(&path).unwrap();
    }
}

// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 pippin contributors. Protocol knowledge derived from
// iShareScreen (https://github.com/renegadelink/iShareScreen), AGPL-3.0-or-later.

//! pippin: a native client for macOS Screen Sharing's high-performance
//! (HEVC) mode.

mod audio;
mod clipboard;
mod credentials;
mod errors;
mod hosts;
#[cfg(test)]
mod interop_tests;
mod portal;
mod proto;
mod rtp;
mod session;
mod tray;
mod ui;
mod video;

use std::io::{BufRead, IsTerminal};
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use clap::Parser;

use proto::handshake::SessionMode;
use rtp::assembler::HoldMode;
use video::decoder::DecoderKind;

#[derive(Parser)]
#[command(version, about = "Connect to a Mac's built-in Screen Sharing in high-performance mode")]
struct Cli {
    /// Host name or IPv4 address of the Mac. Without one, pippin runs in
    /// the system tray with the saved hosts.
    host: Option<String>,
    /// macOS account name.
    #[arg(short, long, env = "PIPPIN_USER")]
    user: Option<String>,
    /// Name for the window title instead of the host; the tray passes the
    /// saved host's name.
    #[arg(long, hide = true)]
    name: Option<String>,
    /// Account password. Otherwise taken from the keyring or prompted for.
    #[arg(long, env = "PIPPIN_PASSWORD", hide_env_values = true)]
    password: Option<String>,
    /// Read the password from the first line of stdin.
    #[arg(long, conflicts_with = "password")]
    password_stdin: bool,
    /// Save the password to the keyring once it authenticates, without
    /// asking. Otherwise only a prompted password is offered for saving.
    #[arg(long)]
    save_password: bool,
    /// Delete the keyring entry for this account and exit.
    #[arg(long)]
    forget_password: bool,
    #[arg(long, default_value_t = 5900)]
    port: u16,
    /// Share the console user's screen, or open a separate login session.
    #[arg(long, value_enum, default_value_t = SessionMode::Share)]
    session: SessionMode,
    /// Initial window size in logical pixels, e.g. 1600x900.
    #[arg(long, value_parser = parse_size, default_value = "1600x900")]
    size: (u32, u32),
    /// Backing scale for the virtual display (1 = flat, 2 = Retina).
    /// Defaults to 2 on HiDPI screens, else 1.
    #[arg(long)]
    scale: Option<f64>,
    /// Fraction of the window's pixels the Mac renders and streams; the
    /// picture is scaled up locally. 0.5 on a Retina screen streams a quarter
    /// of the pixels: less bandwidth and smaller keyframes for slow links, at
    /// the cost of softer text. The Mac's layout is unchanged. macOS doesn't
    /// render below 1x, so on a 1x window the Mac gets a smaller desktop,
    /// which appears twice as large.
    #[arg(long, default_value_t = 1.0)]
    render_scale: f64,
    /// Hold frames with missing packets for NACK retransmissions. auto stops
    /// holding when the host doesn't retransmit.
    #[arg(long, value_enum, default_value_t = HoldMode::Auto)]
    hold: HoldMode,
    /// What to show between a loss and the next keyframe: idr freezes the
    /// picture (drops everything until the keyframe); conceal keeps decoding
    /// whatever arrived, so the picture keeps moving but is smeared.
    #[arg(long, value_enum, default_value_t = session::AfterLoss::Idr)]
    after_loss: session::AfterLoss,
    /// Append one JSON line of link and recovery metrics per second to this
    /// file, for experiments.
    #[arg(long)]
    stats_json: Option<PathBuf>,
    /// Keep the remote resolution fixed instead of following the window.
    #[arg(long)]
    no_auto_resize: bool,
    /// Send Ctrl as Command and Super as Control.
    #[arg(long)]
    swap_ctrl_cmd: bool,
    /// Video decoder. auto tries CUDA, then VAAPI, then software, and falls
    /// back further if a hardware decoder can't handle the stream.
    #[arg(long, value_enum, default_value_t = DecoderKind::Auto)]
    decoder: DecoderKind,
    /// Same as --decoder software.
    #[arg(long)]
    no_hw: bool,
    /// DRM render node for VAAPI decoding, e.g. /dev/dri/renderD129.
    /// Default: FFmpeg's choice.
    #[arg(long, env = "PIPPIN_VAAPI_DEVICE")]
    vaapi_device: Option<String>,
    /// Software decode threads. Pictures are split by CTU row (wavefront),
    /// so more threads add no latency; gains level off around 4-5.
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=16))]
    decode_threads: u32,
    /// Show each frame's tiles together. Prevents horizontal tearing while
    /// windows move, but holds early tiles until the last one is decoded.
    #[arg(long)]
    sync_tiles: bool,
    /// Don't play the Mac's sound (and ask it not to send any).
    #[arg(long)]
    no_audio: bool,
    /// Start with sound on. Otherwise it starts off; switch it with the
    /// toolbar's speaker button.
    #[arg(long, conflicts_with = "no_audio")]
    sound: bool,
    /// Skip the preliminary connection that wakes the host's daemon.
    #[arg(long)]
    no_warmup: bool,
    /// Exit when the connection drops instead of reconnecting. This also
    /// makes `restart` on the PIPPIN_CONTROL_FIFO exit.
    #[arg(long)]
    no_reconnect: bool,
    /// More logging; repeat for debug output.
    #[arg(short, long, action = clap::ArgAction::Count)]
    verbose: u8,
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s.split_once(['x', 'X']).ok_or("expected WIDTHxHEIGHT")?;
    let w = w.trim().parse().map_err(|_| "bad width")?;
    let h = h.trim().parse().map_err(|_| "bad height")?;
    if w < 320 || h < 200 {
        return Err("size too small".into());
    }
    Ok((w, h))
}

fn resolve_ipv4(host: &str, port: u16) -> Result<Ipv4Addr> {
    (host, port)
        .to_socket_addrs()
        .with_context(|| format!("resolving {host}"))?
        .find_map(|a| match a {
            SocketAddr::V4(v4) => Some(*v4.ip()),
            SocketAddr::V6(_) => None,
        })
        .with_context(|| format!("{host} has no IPv4 address"))
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            // Session failures arrive already classified; full chains for
            // everything are at debug level.
            tracing::debug!("{e:?}");
            eprintln!("pippin: {e:#}");
            if !std::io::stdin().is_terminal() {
                // Launched from a desktop entry: stderr goes nowhere, so try
                // a notification. Missing notify-send is fine.
                let _ = std::process::Command::new("notify-send")
                    .args(["pippin", &format!("{e:#}")])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let default_filter = match cli.verbose {
        0 => "pippin=info,wgpu=error,naga=error",
        1 => "pippin=debug,wgpu=warn",
        _ => "pippin=trace,wgpu=info",
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_filter)),
        )
        .with_target(false)
        .init();
    video::decoder::set_log_level(cli.verbose > 0);

    if let Some(s) = cli.scale
        && !(1.0..=3.0).contains(&s) {
            bail!("--scale must be between 1 and 3");
        }
    if cli.render_scale != 1.0 && cli.render_scale != 0.5 {
        bail!("--render-scale must be 1 or 0.5 (macOS only renders at whole scales)");
    }
    let store: Arc<dyn credentials::Store> = Arc::new(credentials::Keyring);
    if cli.forget_password {
        let (Some(host), Some(user)) = (&cli.host, &cli.user) else {
            bail!("--forget-password needs the host and --user");
        };
        let account = credentials::account(user, host, cli.port);
        match store.delete(&account) {
            Ok(true) => println!("removed stored password for {account}"),
            Ok(false) => println!("no stored password for {account}"),
            Err(e) => return Err(e.context("keyring unavailable")),
        }
        return Ok(());
    }
    let Some(host) = cli.host.clone() else {
        return tray::run(store);
    };
    let Some(user) = cli.user.clone() else {
        bail!("--user is required with a host");
    };
    let tty = std::io::stdin().is_terminal();
    let mut stdin = cli.password_stdin.then(|| std::io::stdin().lock());
    let account = credentials::account(&user, &host, cli.port);
    let found = credentials::lookup(
        cli.password.clone(),
        stdin.as_mut().map(|s| s as &mut dyn BufRead),
        store.as_ref(),
        &account,
    )?;
    drop(stdin);
    let mut event_loop = ui::event_loop()?;
    let mut save = cli.save_password;
    let (host, user, password, source) = match (credentials::choose(found.is_some(), tty), found) {
        (credentials::Mode::Direct, Some((p, s))) => (host, user, p, s),
        (credentials::Mode::Terminal, _) => {
            let (h, u) = (host, user);
            let p = rpassword::prompt_password(format!("Password for {u}@{h}: "))?;
            // Asked up front, while the user is at the terminal; the password
            // is only stored once the host accepts it.
            if !cli.save_password
                && credentials::available(store.as_ref(), &credentials::account(&u, &h, cli.port))
                && credentials::confirm_save(&mut std::io::stdin().lock())
            {
                save = true;
            }
            (h, u, p, credentials::Source::Prompt)
        }
        _ => bail!(
            "no saved password for {account}: run this from a terminal to type it, \
             or save it in the Hosts window (run pippin without a host)"
        ),
    };
    connect(&mut event_loop, &cli, &store, &host, &user, password, source, save)
}

/// Runs one session.
#[allow(clippy::too_many_arguments)]
fn connect(
    event_loop: &mut winit::event_loop::EventLoop<ui::Tagged>,
    cli: &Cli,
    store: &Arc<dyn credentials::Store>,
    host_name: &str,
    user: &str,
    password: String,
    source: credentials::Source,
    save: bool,
) -> Result<()> {
    let host = resolve_ipv4(host_name, cli.port)?;
    let account = credentials::account(user, host_name, cli.port);
    // Set on the first accepted login. The hook runs for every reconnect
    // too, so saving happens at most once.
    let authed = Arc::new(AtomicBool::new(false));
    let on_auth: session::AuthHook = {
        let (store, account, password) = (store.clone(), account.clone(), password.clone());
        let authed = authed.clone();
        Arc::new(move |ok| {
            if ok && authed.swap(true, Ordering::SeqCst) {
                return;
            }
            // Runs on the control thread; never asks here.
            credentials::after_auth(store.as_ref(), &account, &password, source, ok, save, || false);
        })
    };
    let audio = if cli.no_audio {
        None
    } else {
        audio::Player::new(!cli.sound)
            .inspect_err(|e| tracing::warn!("no sound: {e:#}"))
            .ok()
    };
    let cfg = session::Config {
        host,
        port: cli.port,
        user: user.to_owned(),
        password: password.clone(),
        session_mode: cli.session,
        decoder: if cli.no_hw { DecoderKind::Software } else { cli.decoder },
        vaapi_device: cli.vaapi_device.clone(),
        decode_threads: cli.decode_threads,
        sync_tiles: cli.sync_tiles,
        warmup: !cli.no_warmup,
        on_auth: Some(on_auth),
        resumed: false,
        op: Arc::new(parking_lot::Mutex::new(session::OperatingPoint {
            render_scale: cli.render_scale,
            // Frame rate, keyframe request kind and LTR are experiment
            // knobs on the control FIFO only; none made a measurable
            // difference on a lossy link, as the Mac doesn't retransmit.
            fps: session::Fps::Sixty,
            recovery: rtp::rtcp::Recovery::FirPli,
            hold: cli.hold,
            ltr: true,
            after_loss: cli.after_loss,
        })),
        stats_json: cli.stats_json.clone(),
        // Debug only: switch operating-point levers mid-session by writing
        // lines such as `fps 30` or `hold off` to this FIFO.
        control_fifo: std::env::var_os("PIPPIN_CONTROL_FIFO").map(PathBuf::from),
        audio: audio.clone(),
    };
    let opts = ui::Options {
        title: format!("{} — pippin", cli.name.as_deref().unwrap_or(host_name)),
        host_name: host_name.to_owned(),
        size: cli.size,
        scale: cli.scale,
        auto_resize: !cli.no_auto_resize,
        swap_ctrl_cmd: cli.swap_ctrl_cmd,
        reconnect: !cli.no_reconnect,
    };
    ui::run(event_loop, cfg, opts)
}

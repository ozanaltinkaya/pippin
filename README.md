# pippin

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/jonesy827)

`pippin` brings macOS High-Performance Screen Sharing to Linux. Website: [getpippin.dev](https://getpippin.dev).

Normally reserved for Mac-to-Mac connections, Apple's high-performance mode delivers low-latency, color-accurate remote desktop sessions. `pippin` is a native Rust client that connects directly to your Mac's built-in screen sharing server—no third-party software required on macOS.

### Features
* **Crisp Video & Audio:** Streams sharp HEVC 4:4:4 video with system audio.
* **Dynamic Display:** Automatically resizes the Mac's resolution to fit your Linux window.
* **Zero-Lag Cursor:** Renders the cursor locally so mouse movement always feels instant.
* **GPU-Accelerated:** Uses hardware decoding via CUDA or VAAPI whenever supported.
* **Two-Way Clipboard:** Copy and paste text and images seamlessly between Linux and macOS.
* **Lives in the Tray:** Your Macs are one click away in the system tray; passwords stay in your keyring.

## Requirements

* **Host (Mac):** Apple Silicon running macOS Sonoma (14.0) or later.
* **Client (Linux):** X11 or Wayland with a `wgpu`-supported GPU (Vulkan or OpenGL).
* **System Tray:** Any panel that supports StatusNotifierItem (KDE Plasma, Xfce, Cinnamon, and most others). GNOME needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/). Without a tray, `pippin` opens its Hosts window instead.
* **Network:** IPv4 with UDP ports `5900` and `5901` open.
* **Audio (Optional):** Install `libfdk-aac` (`pacman -S libfdk-aac`, `apt install libfdk-aac2`, or `fdk-aac` from RPM Fusion nonfree on Fedora). Without it, `pippin` runs silently. Fedora's own `fdk-aac-free` leaves out the SBR the Mac's audio needs; replace it with `sudo dnf swap fdk-aac-free fdk-aac`.

## Quick Start

1. On your Mac, enable **System Settings → General → Sharing → Screen Sharing**.
2. On Linux, install `pippin` (see below) and start it from your application menu, or run `pippin`. It settles in the system tray.
3. The first time, the Hosts window opens. Add your Mac's address, your user name and your password.
4. Click the tray icon and pick your Mac.

You can also connect straight from a terminal:

```sh
pippin my-mac.local -u alice
```

## Installation

### Arch Linux
Official AUR packages (`pippin` and `pippin-git`) are ready and will be published as soon as AUR account registration reopens. In the meantime, you can build and install the `pacman` package directly from the repository (which includes the desktop entry and icon):

```sh
git clone https://github.com/jonesy827/pippin
cd pippin/packaging/aur/pippin-git
makepkg -si
```

### Nix
A flake is provided for Nix users. Run it directly, or enter a development shell:

```sh
# Run without installing
nix run github:jonesy827/pippin -- my-mac.local -u alice

# Build and install into your profile
nix profile install github:jonesy827/pippin

# Development shell (Rust toolchain, clang, FFmpeg headers, etc.)
nix develop
```

### Cargo (All Other Distros)
Building from source requires **Rust 1.95 or newer** (use [rustup](https://rustup.rs) if your distro's package is older), along with `clang`, `pkg-config`, FFmpeg development headers, and ALSA:

```sh
# Debian 13 / Ubuntu 24.04
sudo apt install build-essential pkg-config clang libclang-dev libavcodec-dev libavutil-dev libasound2-dev

# Fedora
sudo dnf install gcc pkgconf-pkg-config clang clang-devel libavcodec-free-devel libavutil-free-devel alsa-lib-devel
```

Then install the binary via Cargo:

```sh
cargo install --locked --git https://github.com/jonesy827/pippin
```

*Optional:* `cargo install` only installs the binary. To launch `pippin` from your desktop application menu, install the `.desktop` entry and icon from a local checkout of this repository:

```sh
install -Dm644 assets/pippin.desktop ~/.local/share/applications/pippin.desktop
install -Dm644 assets/pippin.svg ~/.local/share/icons/hicolor/scalable/apps/pippin.svg
```

## Tray & Hosts

Run `pippin` without a host and it stays in the system tray. Click the icon for its menu:

* **Your Macs** are listed at the top. Pick one to connect; the one you're connected to has a check mark. Picking another Mac ends the current session first, since only one can run at a time.
* **Disconnect** ends the session (shown while connected).
* **Hosts…** opens the Hosts window.
* **Quit** closes the tray and any session.

The Hosts window lists your Macs on the left and the selected one's settings on the right. Add a Mac with **+** and remove it with **−**. Each Mac has a name, an address and port, a user name and a password, plus session settings: the shared screen or a separate login, half resolution, starting with sound on, and swapping Ctrl and ⌘. Changes are saved as you type, to `~/.config/pippin/hosts.toml`. Passwords go to your desktop keyring, never to that file.

Each session runs in its own window, exactly as `pippin <host>` would. Launching `pippin` again while it's running opens the Hosts window. To start `pippin` when you log in, copy its desktop entry to `~/.config/autostart/`.

## Authentication

When connecting from a terminal, `pippin` checks for your password in the following order:
1. `--password <PASS>` or the `PIPPIN_PASSWORD` environment variable
2. Standard input via `--password-stdin`
3. Your desktop keyring (the same entries the Hosts window saves)
4. An interactive terminal prompt

```sh
# Example using pass
pass show mac | pippin my-mac.local -u alice --password-stdin
```

When prompted interactively, `pippin` offers to save your password to the desktop keyring. You can also pass `--save-password` to save it automatically, or `--forget-password` to remove an existing entry.

## Options

| Flag | Description |
|---|---|
| `--session share\|alt` | Share the active user's screen (default), or log into a separate background session. |
| `--scale N` | Set display scale. Defaults to `2` on HiDPI screens, `1` otherwise. |
| `--no-auto-resize` | Keep the Mac's display resolution fixed instead of resizing with the window. |
| `--render-scale 0.5` | Stream at half resolution. Softens text slightly in exchange for a 75% bandwidth reduction; on a 1× display the Mac's desktop also appears twice as large. |
| `--decoder <TYPE>` | Choose video decoder: `auto` (default), `cuda`, `vaapi`, or `software`. Use `--vaapi-device` to specify a render node. |
| `--after-loss idr\|conceal` | On packet loss, freeze until the next keyframe (`idr`, default) or continue with visual artifacts (`conceal`). |
| `--sound` | Start with sound on. Sound starts off otherwise; the toolbar's speaker button switches it during the session. |
| `--no-audio` | Mute audio and instruct the Mac not to stream sound. |
| `--swap-ctrl-cmd` | Map `Ctrl` to `⌘`. By default, `Super` is `⌘` and `Alt` is `⌥`. |
| `-v`, `-vv` | Enable debug or trace logging (passwords and clipboard contents are never logged). |

## Session Toolbar

A small handle rests at the top of the viewer. Point at it to expand the toolbar:

* **½** streams at half resolution: a quarter of the pixels, so less bandwidth and softer text. On a 2× screen the Mac's layout is unchanged; on a 1× screen the Mac's desktop also appears twice as large.
* **Speaker** switches the Mac's sound on or off. Sound starts off unless you pass `--sound` (or turn on **Start with sound on** for the host). The button is missing with `--no-audio` or when audio can't play (see **Audio** under Requirements).
* **Fullscreen** toggles borderless fullscreen (also **Ctrl+Alt+Enter**).
* **Restart** reconnects the session, even with `--no-reconnect`.
* **ⓘ** shows the connection status, the active decoder and the shortcuts. It turns amber while connecting.

Drag the toolbar, by its grip or anywhere on it, to move it out of the way; it keeps its place across resizes and fullscreen. **Ctrl+Alt+M** hides or shows it. These shortcuts use the physical Ctrl and Alt keys even with `--swap-ctrl-cmd`; every other key, including Esc, goes to the Mac.

The toolbar never takes the keyboard, and it only takes the mouse while the pointer is over it. Resolution persists across reconnects during this run, and changing it also resizes the remote display with `--no-auto-resize`.

## Performance & Troubleshooting

### Hardware Decoding
macOS streams exclusively in HEVC 4:4:4, which requires specific hardware support:
* **NVIDIA:** Supported on Turing (GTX 16-series / RTX 20-series) or newer via CUDA.
* **Intel:** Supported on Ice Lake (10th Gen) or newer via VAAPI (verify by checking `vainfo` for `VAProfileHEVCMain444`).
* **AMD:** Hardware decoding is not supported for HEVC 4:4:4. `pippin` automatically falls back to CPU decoding, which works well at the cost of higher CPU usage.

By default, `pippin` tries `cuda` → `vaapi` → `software`.

### Slow or Lossy Networks
Apple's protocol does not retransmit dropped video packets—any lost packet stalls the video until a full keyframe arrives. Even 1% packet loss can freeze the display half the time. To smooth out unstable connections:
* Pass `--render-scale 0.5` to shrink keyframe sizes and cut bandwidth usage.
* Pass `--after-loss conceal` to keep the video moving through packet drops (the image will smear briefly until the next keyframe, rather than freezing).

### 4K Streaming
Switching to 4K can briefly backlog incoming video in the kernel (~670 KB) while the decoder initializes. If you experience dropped frames at 4K, raise Linux's maximum UDP receive buffer:

```sh
sudo sysctl -w net.core.rmem_max=8388608
```

## Limitations

* **Clipboard:** Supports text and images, but not file transfers.
* **Single Instance / IPv4:** Media ports are fixed, limiting `pippin` to IPv4 and one active session per client machine. Picking another Mac in the tray replaces the running session.

## Development

Run the test suite with:

```sh
cargo test
```

* **Wire Format Tests:** `src/interop_tests.rs` verifies the protocol byte-for-byte against reference test vectors.
* **Hosts Window:** `PIPPIN_UI_SHOTS=/tmp/shots cargo test renders_hosts_window -- --ignored` renders the Hosts window in light and dark to PNGs, no display needed.
* **Icons:** The window icon (`assets/pippin.svg`) and the tray glyph (`assets/icons/tray.svg`) are rendered to the embedded PNGs by `assets/icons/render.sh`; run it after editing either.
* **Decoder Tests:** Marked `--ignored` by default as they require sample HEVC streams in `PIPPIN_TEST_HEVC_DIR`. You can generate these using FFmpeg (`testsrc2` + `libx265`); see `src/video/decoder.rs` for expected filenames.
* **Network Telemetry:** Pass `--stats-json FILE` to log per-second metrics (schema in `src/session/metrics.rs`).
* **Live Control:** Set `PIPPIN_CONTROL_FIFO=/tmp/pippin.ctl` to adjust parameters on the fly (e.g., `echo 'render_scale 0.5' > /tmp/pippin.ctl`). Supported commands (`render_scale`, `after_loss`, `hold`, `recovery`, `ltr`, `fps`, `keyframe`, `restart`) are documented in `src/session/operating.rs`.
* **AUR Packaging:** AUR package definitions live in `packaging/aur/`. After tagging a release, bump `pkgver` in `packaging/aur/pippin/PKGBUILD`, then run `updpkgsums` and `makepkg --printsrcinfo > .SRCINFO` before pushing to the AUR.

## Support

If `pippin` is useful to you, you can support its development on [Ko-fi](https://ko-fi.com/jonesy827).

## Contributing

Bug reports and pull requests are welcome, including AI-assisted ones. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits & License

`pippin` is an independent Rust implementation built on the protocol reverse-engineering work of [iShareScreen](https://github.com/renegadelink/iShareScreen). 

Licensed under **AGPL-3.0**. See [LICENSE](LICENSE) for details.

// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 pippin contributors.

//! Saved hosts: the Macs listed in the tray menu and the Hosts window. They
//! live in `$XDG_CONFIG_HOME/pippin/hosts.toml`; passwords stay in the
//! keyring under the same account names the command line uses.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::credentials;

/// Which screen a session shows; the command line's `--session`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Session {
    /// The active user's screen.
    #[default]
    Share,
    /// A separate background login.
    Alt,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Host {
    pub id: String,
    /// What the menu shows; the address when empty.
    pub name: String,
    pub address: String,
    pub user: String,
    pub port: u16,
    pub session: Session,
    pub half_resolution: bool,
    /// Start sessions with sound on; the toolbar switches it either way.
    pub sound: bool,
    pub swap_ctrl_cmd: bool,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            address: String::new(),
            user: String::new(),
            port: 5900,
            session: Session::Share,
            half_resolution: false,
            sound: false,
            swap_ctrl_cmd: false,
        }
    }
}

impl Host {
    pub fn display_name(&self) -> &str {
        match (self.name.trim(), self.address.trim()) {
            ("", "") => "New Host",
            ("", a) => a,
            (n, _) => n,
        }
    }

    /// Has what a connection needs, apart from the password.
    pub fn ready(&self) -> bool {
        !self.address.trim().is_empty() && !self.user.trim().is_empty()
    }

    /// The keyring account holding this host's password.
    pub fn account(&self) -> String {
        credentials::account(self.user.trim(), self.address.trim(), self.port)
    }

    /// Arguments for a `pippin` process that connects to this host. The
    /// password comes from the keyring in that process.
    pub fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            self.address.trim().into(),
            "--user".into(),
            self.user.trim().into(),
            "--port".into(),
            self.port.to_string().into(),
            "--session".into(),
            match self.session {
                Session::Share => "share",
                Session::Alt => "alt",
            }
            .into(),
            "--name".into(),
            self.display_name().into(),
        ];
        if self.half_resolution {
            args.extend(["--render-scale".into(), "0.5".into()]);
        }
        if self.sound {
            args.push("--sound".into());
        }
        if self.swap_ctrl_cmd {
            args.push("--swap-ctrl-cmd".into());
        }
        args
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default, rename = "host")]
    hosts: Vec<Host>,
}

/// `$XDG_CONFIG_HOME/pippin/hosts.toml`, or `~/.config/pippin/hosts.toml`.
pub fn default_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .context("neither XDG_CONFIG_HOME nor HOME is set")?;
    Ok(base.join("pippin").join("hosts.toml"))
}

/// Reads the saved hosts; a missing file is an empty list.
pub fn load(path: &Path) -> Result<Vec<Host>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let file: File = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    Ok(file.hosts)
}

/// Writes the hosts atomically, so a crash never leaves half a file.
pub fn save(path: &Path, hosts: &[Host]) -> Result<()> {
    let dir = path.parent().context("hosts path has no directory")?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let text = toml::to_string_pretty(&File { hosts: hosts.to_vec() }).context("encoding hosts")?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac() -> Host {
        Host {
            id: "a".into(),
            name: "Studio".into(),
            address: " studio.local ".into(),
            user: "alice".into(),
            ..Default::default()
        }
    }

    #[test]
    fn round_trips_through_the_file() {
        let dir = std::env::temp_dir().join(format!("pippin-hosts-{}", uuid::Uuid::new_v4()));
        let path = dir.join("hosts.toml");
        assert_eq!(load(&path).unwrap(), Vec::new());
        let hosts = vec![mac(), Host { session: Session::Alt, sound: true, ..mac() }];
        save(&path, &hosts).unwrap();
        assert_eq!(load(&path).unwrap(), hosts);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_fields_take_defaults() {
        let file: File = toml::from_str("[[host]]\naddress = \"mac\"\nuser = \"bob\"\n").unwrap();
        let h = &file.hosts[0];
        assert_eq!((h.port, h.session, h.sound), (5900, Session::Share, false));
        assert!(!h.id.is_empty());
    }

    #[test]
    fn display_name_falls_back_to_the_address() {
        assert_eq!(mac().display_name(), "Studio");
        assert_eq!(Host { name: " ".into(), ..mac() }.display_name(), "studio.local");
        assert_eq!(Host::default().display_name(), "New Host");
    }

    #[test]
    fn args_match_the_command_line() {
        let h = Host { half_resolution: true, sound: true, swap_ctrl_cmd: true, ..mac() };
        let args: Vec<_> = h.args().into_iter().map(|a| a.into_string().unwrap()).collect();
        assert_eq!(
            args,
            [
                "studio.local", "--user", "alice", "--port", "5900", "--session", "share", "--name", "Studio",
                "--render-scale", "0.5", "--sound", "--swap-ctrl-cmd",
            ]
        );
        assert_eq!(h.account(), "alice@studio.local:5900");
    }

    #[test]
    fn ready_needs_address_and_user() {
        assert!(mac().ready());
        assert!(!Host { user: " ".into(), ..mac() }.ready());
        assert!(!Host::default().ready());
    }
}

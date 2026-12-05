// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 pippin contributors.

//! The desktop's light or dark preference, from the freedesktop settings
//! portal (`org.freedesktop.appearance color-scheme`). KDE and GNOME both
//! provide it; winit doesn't report it on Wayland.

use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}

/// `None` when there is no portal or it states no preference.
pub fn color_scheme() -> Option<Scheme> {
    // A wedged portal must not hold up opening a window.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read());
    });
    match rx.recv_timeout(Duration::from_millis(500)) {
        Ok(Ok(scheme)) => scheme,
        Ok(Err(e)) => {
            tracing::debug!("no color scheme from the settings portal: {e:#}");
            None
        }
        Err(_) => {
            tracing::debug!("the settings portal didn't answer");
            None
        }
    }
}

fn read() -> zbus::Result<Option<Scheme>> {
    let conn = zbus::blocking::Connection::session()?;
    let reply = conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Settings"),
        "ReadOne",
        &("org.freedesktop.appearance", "color-scheme"),
    )?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize()?;
    Ok(from_value(&value))
}

fn from_value(value: &zbus::zvariant::Value) -> Option<Scheme> {
    match value {
        // 1: prefer dark, 2: prefer light, 0: no preference.
        zbus::zvariant::Value::U32(1) => Some(Scheme::Dark),
        zbus::zvariant::Value::U32(2) => Some(Scheme::Light),
        zbus::zvariant::Value::Value(inner) => from_value(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn reads_the_scheme_values() {
        assert_eq!(from_value(&Value::U32(1)), Some(Scheme::Dark));
        assert_eq!(from_value(&Value::U32(2)), Some(Scheme::Light));
        assert_eq!(from_value(&Value::U32(0)), None);
        assert_eq!(from_value(&Value::Value(Box::new(Value::U32(1)))), Some(Scheme::Dark));
    }
}

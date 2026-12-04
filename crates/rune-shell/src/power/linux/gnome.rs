//! GNOME SessionManager's registered-client logout protocol, on both X11 and Wayland.

use rune_dbus::{Connection, MatchRule, Message, ObjectPath, PollSource, SubscriptionId, poll_until};
use winit::event_loop::EventLoopProxy;

use super::{RPC_TIMEOUT, StopSignal};
use crate::quit::linux::SessionEnd;
use crate::window::WakeEvent;

const MANAGER_IFACE: &str = "org.gnome.SessionManager";
const MANAGER_PATH: &str = "/org/gnome/SessionManager";
const CLIENT_IFACE: &str = "org.gnome.SessionManager.ClientPrivate";

#[derive(Debug, PartialEq, Eq)]
enum Signal {
    Query,
    EndSession,
    Stop,
}

fn client_signal(message: &Message) -> Option<Signal> {
    match message.header.member.as_deref()? {
        "QueryEndSession" if message.decode_body::<u32>().is_ok() => Some(Signal::Query),
        "EndSession" if message.decode_body::<u32>().is_ok() => Some(Signal::EndSession),
        "Stop" if message.decode_body::<()>().is_ok() => Some(Signal::Stop),
        _ => None,
    }
}

fn register(conn: &Connection) -> Option<(String, ObjectPath, SubscriptionId)> {
    // Only register with an already-running session manager; don't activate one.
    let owner: String = conn.call(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"), "GetNameOwner", &(MANAGER_IFACE,), RPC_TIMEOUT).ok()?;
    // Subscribe before registration so signals immediately following it aren't lost.
    let rule = MatchRule::signal().sender(&owner).interface(CLIENT_IFACE);
    let sub = conn.subscribe(rule, RPC_TIMEOUT).ok()?;
    let app = crate::app::app_args::app_id().unwrap_or("Rune");
    let startup_id = rune_core::env::var("DESKTOP_AUTOSTART_ID").unwrap_or_default();
    let path = conn.call(Some(&owner), MANAGER_PATH, Some(MANAGER_IFACE), "RegisterClient",
        &(app, startup_id), RPC_TIMEOUT).ok()?;
    Some((owner, path, sub))
}

pub(super) fn watch(proxy: &EventLoopProxy<WakeEvent>, stop: &StopSignal) {
    let Ok(conn) = Connection::session_timeout(RPC_TIMEOUT) else { return };
    let Some((owner, path, sub)) = register(&conn) else { conn.close(); return };

    'signals: while !stop.is_stopped() {
        while let Some(message) = conn.try_next_signal(sub) {
            if message.header.path.as_ref() != Some(&path) {
                continue;
            }
            match client_signal(&message) {
                Some(Signal::Query) => {
                    // This phase can still be cancelled. Acknowledge it without running hooks.
                }
                Some(Signal::EndSession) => {
                    let (ack, done) = std::sync::mpsc::sync_channel(1);
                    if proxy.send_event(WakeEvent::LinuxSessionEnd(SessionEnd::Prepare(ack))).is_err()
                        || done.recv().is_err()
                    {
                        break 'signals;
                    }
                }
                Some(Signal::Stop) => {
                    if proxy.send_event(WakeEvent::LinuxSessionEnd(SessionEnd::End(None))).is_ok() {
                        // Keep the client registered until the event loop finishes closing windows.
                        let _ = poll_until(&mut [PollSource::read(stop.wakeup.as_fd())], None);
                    }
                    break 'signals;
                }
                None => continue,
            }
            if conn.call::<_, ()>(Some(&owner), path.as_str(), Some(CLIENT_IFACE),
                "EndSessionResponse", &(true, ""), RPC_TIMEOUT).is_err()
            {
                break 'signals;
            }
        }
        let mut sources = [PollSource::read(conn.as_fd()), PollSource::read(stop.wakeup.as_fd())];
        if poll_until(&mut sources, None).is_err() || stop.is_stopped() {
            break;
        }
        if sources[0].is_readable() && conn.pump_incoming().is_err() {
            break;
        }
    }
    conn.close();
}

#[cfg(test)]
#[path = "gnome_tests.rs"]
mod tests;

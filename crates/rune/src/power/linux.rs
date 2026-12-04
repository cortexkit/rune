//! Linux power and session-end watcher. logind handles sleep, screen lock and system shutdown;
//! the desktop session manager handles logout independently of logind.

#[path = "linux/gnome.rs"]
mod gnome;

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::time::Duration;

use futures_lite::{FutureExt, StreamExt, future};
use winit::event_loop::EventLoopProxy;
use zbus::zvariant::{OwnedFd as DbusFd, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Message, Proxy};

use super::{PowerEmit, map_logind_prepare_for_sleep, step_logind_locked_hint};
use crate::PowerEvent;
use crate::platform::portal;
use crate::quit::linux::SessionEnd;
use crate::window::WakeEvent;

const LOGIN1_DEST: &str = "org.freedesktop.login1";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER_IFACE: &str = "org.freedesktop.login1.Manager";
const LOGIN1_SESSION_IFACE: &str = "org.freedesktop.login1.Session";
const DBUS_PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const RPC_TIMEOUT: Duration = Duration::from_secs(10);

/// Background D-Bus watcher for system power and session-end events.
/// Dropping closes the stop channel so the worker exits without blocking the UI thread.
pub(super) struct LinuxPowerWatch {
    _stop: async_channel::Sender<()>,
}

impl LinuxPowerWatch {
    pub(super) fn new(emit: PowerEmit, proxy: EventLoopProxy<WakeEvent>) -> Option<Self> {
        let (stop_tx, stop_rx) = async_channel::bounded::<()>(1);
        let spawned = std::thread::Builder::new()
            .name("rune-power-watch".into())
            .spawn(move || {
                async_io::block_on(async {
                    // The desktop session bus can work even if logind is unavailable.
                    async { stop_rx.recv().await.ok(); }
                        .or(async {
                            future::zip(watch_logind(emit, &proxy), gnome::watch(&proxy)).await;
                        })
                        .await;
                });
            });
        spawned.ok().map(|_| Self { _stop: stop_tx })
    }
}

fn bool_value(value: &Value<'_>) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Value(inner) => bool_value(inner),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ManagerSignal {
    Power(PowerEvent),
    Shutdown,
}

// The manager proxy filters the sender, object path and interface.
fn manager_signal(message: &Message) -> Option<ManagerSignal> {
    match message.header().member()?.as_str() {
        "PrepareForSleep" => {
            let sleeping = message.body().deserialize::<bool>().ok()?;
            Some(ManagerSignal::Power(map_logind_prepare_for_sleep(sleeping)))
        }
        "PrepareForShutdown" if message.body().deserialize::<bool>().ok()? => {
            Some(ManagerSignal::Shutdown)
        }
        _ => None,
    }
}

async fn watch_logind(emit: PowerEmit, proxy: &EventLoopProxy<WakeEvent>) {
    let setup = portal::timeout(RPC_TIMEOUT, async {
        let conn = Connection::system().await.ok()?;
        let manager = Proxy::new(&conn, LOGIN1_DEST, LOGIN1_PATH, LOGIN1_MANAGER_IFACE)
            .await
            .ok()?;
        let signals = manager.receive_all_signals().await.ok()?;
        Some((conn, manager, signals))
    })
    .await
    .flatten();
    let Some((conn, manager, mut signals)) = setup else { return };

    future::zip(
        async {
            // Subscribe before taking the inhibitor so a shutdown can't be missed while it is held.
            let mut inhibitor = portal::timeout(RPC_TIMEOUT, async {
                let app = crate::tooling::app_id().unwrap_or("Rune");
                manager
                    .call::<_, _, DbusFd>("Inhibit", &("shutdown", app, "Run quit hooks", "delay"))
                    .await
                    .ok()
                    .map(OwnedFd::from)
            })
            .await
            .flatten();
            while let Some(message) = signals.next().await {
                match manager_signal(&message) {
                    Some(ManagerSignal::Power(event)) => emit(event),
                    Some(ManagerSignal::Shutdown) => {
                        // Transfer the lock to the UI thread; if delivery fails, dropping the
                        // undelivered event releases it too.
                        let event = SessionEnd::End(inhibitor.take());
                        drop(proxy.send_event(WakeEvent::LinuxSessionEnd(event)));
                    }
                    None => {}
                }
            }
        },
        watch_session_lock(&conn, &manager, &emit),
    )
    .await;
}

async fn watch_session_lock(conn: &Connection, manager: &Proxy<'_>, emit: &PowerEmit) {
    let setup = portal::timeout(RPC_TIMEOUT, async {
        // Session lock/unlock tracking is best-effort: containers or headless scopes may lack a
        // logind session while still receiving system-wide PrepareForSleep signals.
        let session_path: Option<OwnedObjectPath> = match manager
            .call::<_, _, OwnedObjectPath>("GetSessionByPID", &(std::process::id(),))
            .await
        {
            Ok(path) => Some(path),
            Err(_) => manager
                .call::<_, _, OwnedObjectPath>("GetSession", &("auto",))
                .await
                .ok(),
        };
        match session_path {
            Some(path) => match Proxy::new(conn, LOGIN1_DEST, path, DBUS_PROPS_IFACE).await {
                Ok(proxy) => proxy.receive_signal("PropertiesChanged").await.ok(),
                Err(_) => None,
            },
            None => None,
        }
    })
    .await
    .flatten();

    let Some(mut session_props) = setup else { return };
    let mut last_locked: Option<bool> = None;

    while let Some(message) = session_props.next().await {
        let Ok((iface, changed, _invalidated)) = message
            .body()
            .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
        else {
            continue;
        };
        if iface == LOGIN1_SESSION_IFACE
            && let Some(val) = changed.get("LockedHint")
            && let Some(locked) = bool_value(val)
            && let Some(event) = step_logind_locked_hint(&mut last_locked, locked)
        {
            emit(event);
        }
    }
}

#[cfg(test)]
#[path = "linux/tests.rs"]
mod tests;

//! Linux power and session-end watcher. logind handles sleep, screen lock and system shutdown;
//! the desktop session manager handles logout independently of logind.

#[path = "linux/gnome.rs"]
mod gnome;

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::OnceLock;
use std::time::Duration;

use futures_lite::{FutureExt, StreamExt, future};
use winit::event_loop::EventLoopProxy;
use zbus::zvariant::{OwnedFd as DbusFd, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Message, Proxy};

use super::{
    AsyncIdleCache, PowerEmit, linux_mutter_idle_from_ms, linux_screensaver_idle_from_secs,
    map_logind_prepare_for_sleep, step_logind_locked_hint,
};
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

const MUTTER_IDLE_DEST: &str = "org.gnome.Mutter.IdleMonitor";
const MUTTER_IDLE_PATH: &str = "/org/gnome/Mutter/IdleMonitor/Core";
const MUTTER_IDLE_IFACE: &str = "org.gnome.Mutter.IdleMonitor";

const SCREENSAVER_DEST: &str = "org.freedesktop.ScreenSaver";
const SCREENSAVER_PRIMARY_PATH: &str = "/org/freedesktop/ScreenSaver";
const SCREENSAVER_FALLBACK_PATH: &str = "/ScreenSaver";
const SCREENSAVER_IFACE: &str = "org.freedesktop.ScreenSaver";

const IDLE_RPC_TIMEOUT: Duration = Duration::from_millis(500);
const IDLE_CACHE_REFRESH: Duration = Duration::from_millis(250);
const IDLE_CACHE_UNAVAILABLE_RETRY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq)]
enum IdleBackend {
    Mutter,
    ScreenSaverPrimary,
    ScreenSaverFallback,
}

const ALL_IDLE_BACKENDS: [IdleBackend; 3] = [
    IdleBackend::Mutter,
    IdleBackend::ScreenSaverPrimary,
    IdleBackend::ScreenSaverFallback,
];

struct IdleSession {
    conn: Option<Connection>,
    backend: Option<IdleBackend>,
}

impl IdleSession {
    const fn new() -> Self {
        Self { conn: None, backend: None }
    }

    fn reset(&mut self) {
        self.conn = None;
        self.backend = None;
    }
}

enum ProbeOutcome {
    Ok(Duration),
    Unavailable,
    ConnectionLost,
}

fn is_connection_error(err: &zbus::Error) -> bool {
    matches!(err, zbus::Error::InputOutput(_) | zbus::Error::Connection(_, _))
}

async fn query_screensaver(conn: &Connection, path: &str) -> ProbeOutcome {
    let reply = portal::timeout(
        IDLE_RPC_TIMEOUT,
        conn.call_method(
            Some(SCREENSAVER_DEST),
            path,
            Some(SCREENSAVER_IFACE),
            "GetSessionIdleTime",
            &(),
        ),
    )
    .await;
    match reply {
        Some(Ok(msg)) => match msg.body().deserialize::<u32>() {
            Ok(secs) => ProbeOutcome::Ok(linux_screensaver_idle_from_secs(secs)),
            Err(_) => ProbeOutcome::Unavailable,
        },
        Some(Err(err)) if is_connection_error(&err) => ProbeOutcome::ConnectionLost,
        Some(Err(_)) | None => ProbeOutcome::Unavailable,
    }
}

async fn query_backend(conn: &Connection, backend: IdleBackend) -> ProbeOutcome {
    match backend {
        IdleBackend::Mutter => {
            let reply = portal::timeout(
                IDLE_RPC_TIMEOUT,
                conn.call_method(
                    Some(MUTTER_IDLE_DEST),
                    MUTTER_IDLE_PATH,
                    Some(MUTTER_IDLE_IFACE),
                    "GetIdletime",
                    &(),
                ),
            )
            .await;
            match reply {
                Some(Ok(msg)) => match msg.body().deserialize::<u64>() {
                    Ok(ms) => ProbeOutcome::Ok(linux_mutter_idle_from_ms(ms)),
                    Err(_) => ProbeOutcome::Unavailable,
                },
                Some(Err(err)) if is_connection_error(&err) => ProbeOutcome::ConnectionLost,
                Some(Err(_)) | None => ProbeOutcome::Unavailable,
            }
        }
        IdleBackend::ScreenSaverPrimary => query_screensaver(conn, SCREENSAVER_PRIMARY_PATH).await,
        IdleBackend::ScreenSaverFallback => query_screensaver(conn, SCREENSAVER_FALLBACK_PATH).await,
    }
}

async fn query_system_idle_time(session: &mut IdleSession) -> Option<Duration> {
    if session.conn.is_none() {
        let conn = portal::timeout(IDLE_RPC_TIMEOUT, Box::pin(Connection::session()))
            .await?
            .ok()?;
        session.conn = Some(conn);
    }
    let conn = session.conn.clone()?;
    let preferred = session.backend;

    if let Some(backend) = preferred {
        match query_backend(&conn, backend).await {
            ProbeOutcome::Ok(idle) => return Some(idle),
            ProbeOutcome::Unavailable => {}
            ProbeOutcome::ConnectionLost => {
                session.reset();
                return None;
            }
        }
    }

    for backend in ALL_IDLE_BACKENDS {
        if preferred == Some(backend) {
            continue;
        }
        match query_backend(&conn, backend).await {
            ProbeOutcome::Ok(idle) => {
                session.backend = Some(backend);
                return Some(idle);
            }
            ProbeOutcome::Unavailable => {}
            ProbeOutcome::ConnectionLost => {
                session.reset();
                return None;
            }
        }
    }

    session.backend = None;
    None
}

static IDLE_CACHE: OnceLock<AsyncIdleCache> = OnceLock::new();

pub(super) fn system_idle_time() -> Option<Duration> {
    IDLE_CACHE
        .get_or_init(|| {
            let mut session = IdleSession::new();
            AsyncIdleCache::new(IDLE_CACHE_REFRESH, IDLE_CACHE_UNAVAILABLE_RETRY, move || {
                async_io::block_on(query_system_idle_time(&mut session))
            })
        })
        .query()
}

/// Background D-Bus watcher for systemd-logind sleep/wake and session-lock events.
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

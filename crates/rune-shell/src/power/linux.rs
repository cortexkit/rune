//! Linux power and session-end watcher. logind handles sleep, screen lock and system shutdown;
//! the desktop session manager handles logout independently of logind.

#[path = "linux/gnome.rs"]
mod gnome;

use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rune_dbus::{Connection, MatchRule, Message, ObjectPath, PollSource, SubscriptionId, Value, VarDict, Wakeup, poll_until};
use winit::event_loop::EventLoopProxy;

use super::{
    AsyncIdleCache, PowerEmit, PowerEvent, linux_mutter_idle_from_ms, linux_screensaver_idle_from_secs,
    map_logind_prepare_for_sleep, step_logind_locked_hint,
};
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
        if let Some(conn) = self.conn.take() {
            conn.close();
        }
        self.backend = None;
    }
}

enum ProbeOutcome {
    Ok(Duration),
    Unavailable,
    ConnectionLost,
}

fn query_screensaver(conn: &Connection, path: &str) -> ProbeOutcome {
    match conn.call::<_, u32>(
        Some(SCREENSAVER_DEST),
        path,
        Some(SCREENSAVER_IFACE),
        "GetSessionIdleTime",
        &(),
        IDLE_RPC_TIMEOUT,
    ) {
        Ok(secs) => ProbeOutcome::Ok(linux_screensaver_idle_from_secs(secs)),
        Err(err) if err.is_disconnect() => ProbeOutcome::ConnectionLost,
        Err(_) => ProbeOutcome::Unavailable,
    }
}

fn query_backend(conn: &Connection, backend: IdleBackend) -> ProbeOutcome {
    match backend {
        IdleBackend::Mutter => match conn.call::<_, u64>(
            Some(MUTTER_IDLE_DEST),
            MUTTER_IDLE_PATH,
            Some(MUTTER_IDLE_IFACE),
            "GetIdletime",
            &(),
            IDLE_RPC_TIMEOUT,
        ) {
            Ok(ms) => ProbeOutcome::Ok(linux_mutter_idle_from_ms(ms)),
            Err(err) if err.is_disconnect() => ProbeOutcome::ConnectionLost,
            Err(_) => ProbeOutcome::Unavailable,
        },
        IdleBackend::ScreenSaverPrimary => query_screensaver(conn, SCREENSAVER_PRIMARY_PATH),
        IdleBackend::ScreenSaverFallback => query_screensaver(conn, SCREENSAVER_FALLBACK_PATH),
    }
}

fn query_system_idle_time(session: &mut IdleSession) -> Option<Duration> {
    if session.conn.is_none() {
        let conn = Connection::session_timeout(IDLE_RPC_TIMEOUT).ok()?;
        session.conn = Some(conn);
    }
    let conn = session.conn.clone()?;
    let preferred = session.backend;

    if let Some(backend) = preferred {
        match query_backend(&conn, backend) {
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
        match query_backend(&conn, backend) {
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

#[doc(hidden)] pub fn system_idle_time() -> Option<Duration> {
    IDLE_CACHE
        .get_or_init(|| {
            let mut session = IdleSession::new();
            AsyncIdleCache::new(IDLE_CACHE_REFRESH, IDLE_CACHE_UNAVAILABLE_RETRY, move || {
                query_system_idle_time(&mut session)
            })
        })
        .query()
}

struct StopSignal {
    stopped: AtomicBool,
    wakeup: Wakeup,
}

impl StopSignal {
    fn new() -> std::io::Result<Self> {
        Ok(Self { stopped: AtomicBool::new(false), wakeup: Wakeup::new()? })
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wakeup.wake();
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

/// Background D-Bus watchers for system power and session-end events.
/// Dropping signals the wakeup FD so the worker exits without blocking the UI thread.
#[doc(hidden)] pub struct LinuxPowerWatch {
    stop: Arc<StopSignal>,
}

impl Drop for LinuxPowerWatch {
    fn drop(&mut self) {
        self.stop.stop();
    }
}

impl LinuxPowerWatch {
    #[doc(hidden)] pub fn new(emit: PowerEmit, proxy: EventLoopProxy<WakeEvent>) -> Option<Self> {
        let stop = Arc::new(StopSignal::new().ok()?);
        let worker_stop = Arc::clone(&stop);
        // The session bus can work even if the system has no logind service.
        let session_proxy = proxy.clone();
        let session_stop = Arc::clone(&stop);
        let session = std::thread::Builder::new().name("rune-session-watch".into())
            .spawn(move || gnome::watch(&session_proxy, &session_stop));
        let spawned = std::thread::Builder::new()
            .name("rune-power-watch".into())
            .spawn(move || watch(emit, proxy, worker_stop));
        (spawned.is_ok() || session.is_ok()).then_some(Self { stop })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ManagerSignal {
    Power(PowerEvent),
    Shutdown,
}

fn manager_signal(message: &Message) -> Option<ManagerSignal> {
    match message.header.member.as_deref()? {
        "PrepareForSleep" => Some(ManagerSignal::Power(map_logind_prepare_for_sleep(message.decode_body().ok()?))),
        "PrepareForShutdown" if message.decode_body::<bool>().ok()? => Some(ManagerSignal::Shutdown),
        _ => None,
    }
}

fn setup_logind() -> Option<(Connection, SubscriptionId, Option<SubscriptionId>, Option<OwnedFd>)> {
    let conn = Connection::system_timeout(RPC_TIMEOUT).ok()?;
    let rule = MatchRule::signal()
        .sender(LOGIN1_DEST)
        .path(LOGIN1_PATH)
        .interface(LOGIN1_MANAGER_IFACE);
    let manager_sub = match conn.subscribe(rule, RPC_TIMEOUT) {
        Ok(sub) => sub,
        Err(_) => {
            conn.close();
            return None;
        }
    };

    // Containers or headless environments may lack a logind session but still receive manager signals.
    let session_path: Option<ObjectPath> = conn
        .call(
            Some(LOGIN1_DEST),
            LOGIN1_PATH,
            Some(LOGIN1_MANAGER_IFACE),
            "GetSessionByPID",
            &(std::process::id(),),
            RPC_TIMEOUT,
        )
        .or_else(|_| {
            conn.call(
                Some(LOGIN1_DEST),
                LOGIN1_PATH,
                Some(LOGIN1_MANAGER_IFACE),
                "GetSession",
                &("auto",),
                RPC_TIMEOUT,
            )
        })
        .ok();
    let session_props = session_path.and_then(|path| {
        let rule = MatchRule::signal()
            .sender(LOGIN1_DEST)
            .path(path.as_str())
            .interface(DBUS_PROPS_IFACE)
            .member("PropertiesChanged");
        conn.subscribe(rule, RPC_TIMEOUT).ok()
    });
    // Take the lock after session discovery and after subscribing. Once held, the worker
    // can deliver a queued shutdown immediately, without waiting on other logind calls.
    let app = crate::app::app_args::app_id().unwrap_or("Rune");
    let inhibitor = conn.call(Some(LOGIN1_DEST), LOGIN1_PATH, Some(LOGIN1_MANAGER_IFACE),
        "Inhibit", &("shutdown", app, "Run quit hooks", "delay"), RPC_TIMEOUT).ok();
    Some((conn, manager_sub, session_props, inhibitor))
}

fn watch(emit: PowerEmit, proxy: EventLoopProxy<WakeEvent>, stop: Arc<StopSignal>) {
    let Some((conn, manager_sub, session_props, mut inhibitor)) = setup_logind() else { return };
    let mut last_locked: Option<bool> = None;

    while !stop.is_stopped() {
        while let Some(message) = conn.try_next_signal(manager_sub) {
            match manager_signal(&message) {
                Some(ManagerSignal::Power(event)) => emit(event),
                Some(ManagerSignal::Shutdown) => {
                    // The UI thread keeps the lock alive through the quit and close hooks.
                    drop(proxy.send_event(WakeEvent::LinuxSessionEnd(SessionEnd::End(inhibitor.take()))));
                }
                None => {}
            }
        }
        if let Some(sub) = session_props {
            while let Some(message) = conn.try_next_signal(sub) {
                let Ok((iface, changed, _invalidated)) =
                    message.decode_body::<(String, VarDict, Vec<String>)>()
                else {
                    continue;
                };
                if iface == LOGIN1_SESSION_IFACE
                    && let Some(locked) = changed.get("LockedHint").and_then(Value::as_bool)
                    && let Some(event) = step_logind_locked_hint(&mut last_locked, locked)
                {
                    emit(event);
                }
            }
        }

        let mut sources = [
            PollSource::read(conn.as_fd()),
            PollSource::read(stop.wakeup.as_fd()),
        ];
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
#[path = "linux/tests.rs"]
mod tests;

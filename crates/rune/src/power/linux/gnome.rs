//! GNOME SessionManager's registered-client logout protocol, on both X11 and Wayland.

use futures_lite::StreamExt;
use winit::event_loop::EventLoopProxy;
use zbus::message::Type;
use zbus::zvariant::OwnedObjectPath;
use zbus::{Connection, MatchRule, Message, MessageStream, Proxy};

use super::RPC_TIMEOUT;
use crate::platform::portal;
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
    match message.header().member()?.as_str() {
        "QueryEndSession" if message.body().deserialize::<u32>().is_ok() => Some(Signal::Query),
        "EndSession" if message.body().deserialize::<u32>().is_ok() => Some(Signal::EndSession),
        "Stop" if message.body().deserialize::<()>().is_ok() => Some(Signal::Stop),
        _ => None,
    }
}

pub(super) async fn watch(proxy: &EventLoopProxy<WakeEvent>) {
    let setup = portal::timeout(RPC_TIMEOUT, async {
        let conn = Connection::session().await.ok()?;
        let bus = zbus::fdo::DBusProxy::new(&conn).await.ok()?;
        // Only register with an already-running session manager; don't activate one.
        let owner = bus.get_name_owner(MANAGER_IFACE.try_into().ok()?).await.ok()?;
        let manager = Proxy::new(&conn, owner.as_str(), MANAGER_PATH, MANAGER_IFACE).await.ok()?;

        // Subscribe before registration so signals immediately following it aren't lost.
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(owner.as_str()).ok()?
            .interface(CLIENT_IFACE).ok()?
            .build();
        let signals = MessageStream::for_match_rule(rule, &conn, None).await.ok()?;
        let app = crate::tooling::app_id().unwrap_or("Rune");
        let startup_id = crate::env::var("DESKTOP_AUTOSTART_ID").unwrap_or_default();
        let path: OwnedObjectPath = manager.call("RegisterClient", &(app, startup_id)).await.ok()?;
        let client = Proxy::new(&conn, owner.as_str().to_owned(), path, CLIENT_IFACE).await.ok()?;
        Some((client, signals))
    })
    .await
    .flatten();
    let Some((client, mut signals)) = setup else { return };

    while let Some(Ok(message)) = signals.next().await {
        if message.header().path() != Some(client.path()) {
            continue;
        }
        match client_signal(&message) {
            Some(Signal::Query) => {
                // This phase can still be cancelled. Acknowledge it without running hooks.
            }
            Some(Signal::EndSession) => {
                let (ack, done) = async_channel::bounded(1);
                if proxy.send_event(WakeEvent::LinuxSessionEnd(SessionEnd::Prepare(ack))).is_err()
                    || done.recv().await.is_err()
                {
                    return;
                }
            }
            Some(Signal::Stop) => {
                if proxy.send_event(WakeEvent::LinuxSessionEnd(SessionEnd::End(None))).is_ok() {
                    // Keep the client registered until the event loop finishes closing windows.
                    std::future::pending::<()>().await;
                }
                return;
            }
            None => continue,
        }
        let result = portal::timeout(RPC_TIMEOUT, client.call::<_, _, ()>("EndSessionResponse", &(true, ""))).await;
        if !matches!(result, Some(Ok(()))) {
            return;
        }
    }
}

#[cfg(test)]
#[path = "gnome_tests.rs"]
mod tests;

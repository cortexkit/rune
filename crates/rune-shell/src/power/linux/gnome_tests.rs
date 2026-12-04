use super::*;

fn signal(member: &str, body: &impl rune_dbus::EncodeBody) -> Message {
    Message::signal(1, None, "/org/gnome/SessionManager/Client1", CLIENT_IFACE, member, body).unwrap()
}

#[test]
fn gnome_client_distinguishes_the_cancellable_query_from_committed_logout() {
    assert_eq!(client_signal(&signal("QueryEndSession", &(0u32,))), Some(Signal::Query));
    assert_eq!(client_signal(&signal("CancelEndSession", &())), None);
    assert_eq!(client_signal(&signal("EndSession", &(0u32,))), Some(Signal::EndSession));
    assert_eq!(client_signal(&signal("Stop", &())), Some(Signal::Stop));
    assert_eq!(client_signal(&signal("EndSession", &(true,))), None);
}

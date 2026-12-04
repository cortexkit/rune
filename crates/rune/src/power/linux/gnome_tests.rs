use super::*;

fn signal(member: &str) -> zbus::message::Builder<'_> {
    Message::signal("/org/gnome/SessionManager/Client1", CLIENT_IFACE, member).unwrap()
}

#[test]
fn gnome_client_distinguishes_the_cancellable_query_from_committed_logout() {
    assert_eq!(client_signal(&signal("QueryEndSession").build(&0u32).unwrap()), Some(Signal::Query));
    assert_eq!(client_signal(&signal("CancelEndSession").build(&()).unwrap()), None);
    assert_eq!(client_signal(&signal("EndSession").build(&0u32).unwrap()), Some(Signal::EndSession));
    assert_eq!(client_signal(&signal("Stop").build(&()).unwrap()), Some(Signal::Stop));
    assert_eq!(client_signal(&signal("EndSession").build(&true).unwrap()), None);
}

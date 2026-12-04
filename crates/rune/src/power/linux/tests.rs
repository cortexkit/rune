use super::*;

fn signal(member: &str) -> zbus::message::Builder<'_> {
    Message::signal(LOGIN1_PATH, LOGIN1_MANAGER_IFACE, member).unwrap()
}

#[test]
fn logind_reports_only_a_true_prepare_for_shutdown() {
    assert_eq!(
        manager_signal(&signal("PrepareForShutdown").build(&true).unwrap()),
        Some(ManagerSignal::Shutdown),
    );
    assert_eq!(manager_signal(&signal("PrepareForShutdown").build(&false).unwrap()), None);
    assert_eq!(manager_signal(&signal("PrepareForShutdown").build(&"true").unwrap()), None);
    assert_eq!(manager_signal(&signal("SessionRemoved").build(&true).unwrap()), None);
}

#[test]
fn logind_prepare_for_sleep_stays_a_power_event() {
    for (body, event) in [(true, PowerEvent::WillSleep), (false, PowerEvent::DidWake { user: true })] {
        assert_eq!(
            manager_signal(&signal("PrepareForSleep").build(&body).unwrap()),
            Some(ManagerSignal::Power(event)),
        );
    }
}

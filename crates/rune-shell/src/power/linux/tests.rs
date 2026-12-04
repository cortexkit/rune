use super::*;

fn signal(member: &str, body: &impl rune_dbus::EncodeBody) -> Message {
    Message::signal(1, None, LOGIN1_PATH, LOGIN1_MANAGER_IFACE, member, body).unwrap()
}

#[test]
fn logind_reports_only_a_true_prepare_for_shutdown() {
    assert_eq!(
        manager_signal(&signal("PrepareForShutdown", &(true,))),
        Some(ManagerSignal::Shutdown),
    );
    assert_eq!(manager_signal(&signal("PrepareForShutdown", &(false,))), None);
    assert_eq!(manager_signal(&signal("PrepareForShutdown", &("true",))), None);
    assert_eq!(manager_signal(&signal("SessionRemoved", &(true,))), None);
}

#[test]
fn logind_prepare_for_sleep_stays_a_power_event() {
    for (body, event) in [(true, PowerEvent::WillSleep), (false, PowerEvent::DidWake { user: true })] {
        assert_eq!(
            manager_signal(&signal("PrepareForSleep", &(body,))),
            Some(ManagerSignal::Power(event)),
        );
    }
}

use std::os::fd::OwnedFd;

/// A session-end notification to deliver on the UI thread, not on the D-Bus worker.
#[doc(hidden)] pub enum SessionEnd {
    /// GNOME waits for the quit hooks before it tells clients to stop.
    Prepare(std::sync::mpsc::SyncSender<()>),
    /// Close all windows and exit. During a logind shutdown, keep the inhibitor alive
    /// through both the quit and window close hooks.
    End(Option<OwnedFd>),
}

impl SessionEnd {
    pub(crate) fn dispatch(self, mut quit: impl FnMut(bool)) {
        match self {
            Self::Prepare(ack) => {
                quit(false);
                ack.try_send(()).ok();
            }
            Self::End(inhibitor) => {
                quit(true);
                drop(inhibitor);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SessionEnd;
    use super::super::{After, Effect, Event, QuitReason, State, step};

    #[test]
    fn linux_shutdown_keeps_the_delay_fd_through_quit_and_close() {
        use std::io::{ErrorKind, Read};
        use std::os::unix::net::UnixStream;

        let (held, mut peer) = UnixStream::pair().unwrap();
        peer.set_nonblocking(true).unwrap();
        SessionEnd::End(Some(held.into())).dispatch(|ending| {
            let (s, effects) = step(State::Running, Event::Start {
                ending, after: After::Exit, reason: QuitReason::SessionEnd,
            });
            assert_eq!(s.reason(), Some(QuitReason::SessionEnd));
            assert_eq!(effects, [Effect::RunHooks, Effect::CloseAndExit]);
            assert_eq!(peer.read(&mut [0]).unwrap_err().kind(), ErrorKind::WouldBlock);
        });
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn linux_gnome_logout_acknowledges_after_hooks_and_stop_does_not_repeat_them() {
        let (ack, done) = std::sync::mpsc::sync_channel(1);
        let mut state = State::Running;
        let start = |ending| Event::Start { ending, after: After::Exit, reason: QuitReason::SessionEnd };
        SessionEnd::Prepare(ack).dispatch(|ending| {
            let (s, effects) = step(state, start(ending));
            assert_eq!(effects, [Effect::RunHooks]);
            assert_eq!(s.reason(), Some(QuitReason::SessionEnd));
            assert_eq!(done.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
            (state, _) = step(s, Event::HooksRan);
        });
        assert_eq!(done.try_recv(), Ok(()));

        SessionEnd::End(None).dispatch(|ending| {
            let (s, effects) = step(state, start(ending));
            assert_eq!(effects, [Effect::CloseAndExit]);
            assert_eq!(s.reason(), Some(QuitReason::SessionEnd));
            (state, _) = step(s, Event::WindowsClosed);
        });
        assert_eq!(step(state, start(true)), (State::Closed { reason: QuitReason::SessionEnd }, vec![]));
    }
}

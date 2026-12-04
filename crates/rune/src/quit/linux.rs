use std::os::fd::OwnedFd;

/// A session-end notification to deliver on the UI thread, not on the D-Bus worker.
pub(crate) enum SessionEnd {
    /// GNOME waits for the quit hooks before it tells clients to stop.
    Prepare(async_channel::Sender<()>),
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

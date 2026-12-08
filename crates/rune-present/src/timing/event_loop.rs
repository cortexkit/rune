//! UI event-loop activity and the thread-local hooks that watch it.

use std::cell::{Cell, RefCell};
use rune_core::time::Instant;

/// `App::on_event_loop`'s hook.
pub type OnEventLoop = Box<dyn FnMut(&EventLoopEvent)>;

/// What the event loop thread started or finished, as
/// `App::on_event_loop` reports it.
///
/// Between [`Wake`](Self::Wake) and [`Sleep`](Self::Sleep) the thread is busy; after `Sleep`
/// it waits for the system until the next `Wake`. Events the loop handles arrive as a
/// [`Begin`](Self::Begin)/[`End`](Self::End) pair, normally between a `Wake` and a `Sleep`.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventLoopActivity {
    /// The loop woke up to handle events (winit's `new_events`), or ran the idle turn Rune asks
    /// for while a Windows pop-up menu's modal loop holds winit's own.
    Wake,
    /// The loop finished its turn (the end of winit's `about_to_wait`) and is about to wait.
    Sleep,
    /// The loop started handling one event of this kind.
    Begin(LoopEventKind),
    /// The loop finished handling the event its matching `Begin` reported.
    End(LoopEventKind),
}

/// The kind of event an [`EventLoopActivity::Begin`]/[`End`](EventLoopActivity::End) pair
/// brackets.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoopEventKind {
    /// A window's size changed.
    Resize,
    /// A window's scale factor changed (for example, it moved to a display with another scale).
    ScaleChange,
    /// A key press or release, a modifier change, or input method text.
    Key,
    /// Pointer input: cursor motion, enter and leave, buttons, the wheel, touch, gestures, and
    /// raw mouse motion.
    Pointer,
    /// A window's redraw (its frame; `App::on_frame_stage`
    /// splits it into stages).
    Redraw,
    /// Any other window event: focus, move, close, theme, occlusion, dropped files, and so on.
    Window,
    /// The set of connected displays or their arrangement changed.
    Displays,
    /// Any other wake Rune sends to its own loop: app and timer wakes, window requests from
    /// other threads, quit, power, and session changes.
    User,
}

/// One [`EventLoopActivity`] with the time it happened, as
/// `App::on_event_loop` reports it.
#[derive(Clone, Copy, Debug)]
pub struct EventLoopEvent {
    at: Instant,
    activity: EventLoopActivity,
}

impl EventLoopEvent {
    /// CPU wall-clock timestamp when the loop reached this point.
    pub fn at(&self) -> Instant { self.at }

    /// What the loop started or finished.
    pub fn activity(&self) -> EventLoopActivity { self.activity }
}
/// One window's `App::on_event_loop` hook, kept while its host lives.
struct LoopHook {
    instance_id: u64,
    hook: OnEventLoop,
}

thread_local! {
    /// Whether any `on_event_loop` hook is registered on this thread (false while hooks run).
    static LOOP_ON: Cell<bool> = const { Cell::new(false) };
    static LOOP_HOOKS: RefCell<Vec<LoopHook>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn register_loop_hook(instance_id: u64, hook: OnEventLoop) {
    LOOP_HOOKS.with_borrow_mut(|hooks| hooks.push(LoopHook { instance_id, hook }));
    LOOP_ON.set(true);
}

pub(super) fn unregister_loop_hook(instance_id: u64) {
    // `try_with`: a host dropped while the thread's locals are torn down has nothing to remove.
    LOOP_HOOKS.try_with(|hooks| {
        let mut hooks = hooks.borrow_mut();
        hooks.retain(|h| h.instance_id != instance_id);
        LOOP_ON.set(!hooks.is_empty());
    }).ok();
}

/// Reports `activity` to every registered `on_event_loop` hook. Costs one thread-local `bool`
/// load when none is registered.
#[doc(hidden)]
#[inline(always)]
pub fn loop_emit(activity: EventLoopActivity) {
    if !LOOP_ON.get() { return; }
    loop_emit_slow(activity);
}

/// Reports `Begin(kind)` now and `End(kind)` when the returned guard drops, or nothing at all
/// when no `on_event_loop` hook is registered.
#[doc(hidden)]
#[inline(always)]
pub fn loop_event(kind: LoopEventKind) -> LoopEventGuard {
    if !LOOP_ON.get() { return LoopEventGuard(None); }
    loop_emit_slow(EventLoopActivity::Begin(kind));
    LoopEventGuard(Some(kind))
}

#[cold]
#[inline(never)]
fn loop_emit_slow(activity: EventLoopActivity) {
    // The hooks leave the thread-local while they run (moving the `Vec` allocates nothing), so a
    // hook that reaches the event loop again finds none, and a panicking one still puts them back.
    let hooks = LOOP_HOOKS.with_borrow_mut(std::mem::take);
    LOOP_ON.set(false);
    let mut restore = RestoreLoopHooks(hooks);
    let event = EventLoopEvent { at: rune_core::time::now(), activity };
    for entry in &mut restore.0 {
        (entry.hook)(&event);
    }
}

struct RestoreLoopHooks(Vec<LoopHook>);

impl Drop for RestoreLoopHooks {
    fn drop(&mut self) {
        let hooks = std::mem::take(&mut self.0);
        LOOP_HOOKS.with_borrow_mut(|cur| {
            // A host registered while the hooks ran keeps its hook after the ones already there.
            let added = std::mem::replace(cur, hooks);
            cur.extend(added);
            LOOP_ON.set(!cur.is_empty());
        });
    }
}

/// Guard from [`loop_event`] that reports `End`, for the event kind it began, when it drops.
#[doc(hidden)]
#[must_use]
pub struct LoopEventGuard(Option<LoopEventKind>);

impl Drop for LoopEventGuard {
    #[inline(always)]
    fn drop(&mut self) {
        if let Some(kind) = self.0.take() { loop_emit_slow(EventLoopActivity::End(kind)); }
    }
}

#[doc(hidden)]
pub fn has_loop_hooks() -> bool { LOOP_ON.get() }

impl LoopEventGuard {
    #[doc(hidden)]
    pub fn is_active(&self) -> bool { self.0.is_some() }
}

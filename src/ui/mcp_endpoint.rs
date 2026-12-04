//! Keep the MCP endpoint file pointing at the server this process actually listens on.
//!
//! The endpoint is shared state on disk: the dev server writes the same file the app does, and a
//! dev server that started before the app leaves its address behind when it exits (ADR-0014). A
//! bridge that follows that dead port becomes a second writer, bypassing the app's command queue
//! and post-write refresh. Republishing on a timer and on activation makes the endpoint self-heal
//! while the app is the authority, without touching the lock that keeps the two servers apart.

use std::time::Duration;

use gpui::{Context, Subscription, Task, Window};

use super::TodoApp;

/// How often a live server rewrites its endpoint. Short enough that a clobbered file is repaired
/// well inside a client's first tool call, long enough to be a handful of writes an hour.
const REPUBLISH: Duration = Duration::from_secs(2);

/// Start the republish timer and the activation hook, returning the handles that keep both alive.
pub(super) fn observe(window: &mut Window, cx: &mut Context<TodoApp>) -> (Task<()>, Subscription) {
    let timer = cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(REPUBLISH).await;
            // No server yet, or the handle is gone: keep the timer so a later settings change can
            // start one. Nothing else to do while the app is the only authority on the graph.
            let _ = this.update(cx, |app, _cx| app.republish_mcp());
        }
    });
    let activation = cx.observe_window_activation(window, |app, _window, _cx| {
        if app.republish_mcp() {
            // A bridge may have followed the stale endpoint while the window was away. Republishing
            // fixes future calls; this notify clears a stale error banner from that window.
            _cx.notify();
        }
    });
    (timer, activation)
}

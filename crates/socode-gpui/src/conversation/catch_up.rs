//! Brings a chat level with its Claude Code session after the conversation
//! went on outside the app (`socode_core::store::ClaudeChat`): when the chat is
//! opened, when the window comes back to the front, and before a turn.
use super::*;
use socode_core::store::{ClaudeChat, Unseen};
use socode_core::transcript::Row;

/// The Claude Code session a chat continues; `None` for a chat that is not
/// kept level with one: a Mono's, and one shared by Remote Control, whose
/// turns from elsewhere arrive through its own process.
pub(crate) fn claude_chat(
    summary: &Session,
    settings: &Settings,
    store: &Database,
) -> Option<ClaudeChat> {
    if summary.provider != Kind::Claude.id()
        || settings.mono.is_some()
        || settings.remote_control.is_some()
        || settings.pending_provider_switch.is_some()
        || settings.worktree_removed
    {
        return None;
    }
    let mut account = settings.account.clone();
    if account.root.is_none() && account.id != socode_core::accounts::DEFAULT {
        account.root = locked(store)
            .ok()
            .and_then(|s| s.data_dir().map(Path::to_path_buf));
    }
    Some(ClaudeChat {
        id: summary.id,
        session: summary.provider_id.clone()?,
        account,
        folder: (settings.worktree_cwd.clone()).unwrap_or_else(|| summary.cwd.clone()),
    })
}

fn unseen(chat: &ClaudeChat, store: &Database) -> Option<Unseen> {
    let place = locked(store).ok()?.claude_place(chat.id).ok()?;
    chat.unseen(place)
}

/// Saves `unseen` after the `shown` rows of the chat's loaded history and
/// returns the rows to show; none when they could not be saved.
fn add(chat: &ClaudeChat, store: &Database, shown: usize, unseen: Unseen) -> Vec<Row> {
    let added = locked(store).and_then(|mut s| s.add_unseen(chat.id, shown, &unseen));
    if added != Ok(true) {
        return Vec::new();
    }
    if unseen.messages {
        // An idle process answers from what it read when it started.
        socode_core::provider::forget_session(
            Kind::Claude,
            &chat.session,
            &chat.account.id,
            Path::new(&chat.folder),
        );
    }
    unseen.rows
}

/// Adds to the chat what was said in its session elsewhere, after the
/// `shown` rows its history loaded with, and returns those rows. It reads
/// files: off the UI thread.
pub(crate) fn catch_up(chat: &ClaudeChat, store: &Database, shown: usize) -> Vec<Row> {
    unseen(chat, store).map_or_else(Vec::new, |unseen| add(chat, store, shown, unseen))
}

impl Conversation {
    fn can_catch_up(&self) -> bool {
        self.history_ready()
            && !self.busy
            && !self.stopping
            && !self.editing_last_turn.pending()
            // Rows the store does not have would be written over.
            && !self.status.contains("Saving failed")
    }

    /// Looks for turns said elsewhere, for a chat on screen. The history
    /// counts as loading only while there are some to add: sending waits for
    /// it then, as it does for the history itself.
    pub(crate) fn catch_up(&mut self, cx: &mut Context<Self>) {
        if self.catching_up.is_some() || !self.can_catch_up() {
            return;
        }
        let Some(chat) = claude_chat(&self.summary, &self.settings, &self.store) else {
            return;
        };
        let store = self.store.clone();
        let look = cx.background_executor().spawn({
            let (chat, store) = (chat.clone(), store.clone());
            async move { unseen(&chat, &store) }
        });
        self.catching_up = Some(cx.spawn(async move |this, cx| {
            let found = look.await;
            let add = this.update(cx, |this, cx| {
                // A turn may have started meanwhile; it looks for itself.
                let unseen = found.filter(|_| {
                    this.can_catch_up()
                        && this.summary.provider_id.as_deref() == Some(&chat.session)
                });
                let Some(unseen) = unseen else {
                    this.catching_up = None;
                    return None;
                };
                this.loading = true;
                let shown = this.transcript.read(cx).source_rows().len();
                let work = cx
                    .background_executor()
                    .spawn(async move { add(&chat, &store, shown, unseen) });
                Some((shown, work))
            });
            let Ok(Some((shown, work))) = add else {
                return;
            };
            let rows = work.await;
            let _ = this.update(cx, |this, cx| {
                this.catching_up = None;
                this.loading = false;
                if !rows.is_empty() {
                    this.transcript
                        .update(cx, |view, cx| view.patch(shown, rows, cx));
                    this.summary.updated_at = socode_core::time::now_ms();
                    this.summary.has_messages = true;
                    cx.emit(SessionChanged);
                    cx.notify();
                }
                this.run_history_actions(cx);
                this.pump_follow_ups(cx);
            });
        }));
    }
}

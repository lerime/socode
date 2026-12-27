//! Browser tabs and terminals in a chat's message: what each chat can
//! mention, and a tab or terminal dropped on a chat's composer.
use super::*;
use crate::open_mentions::OpenMention;
use socode_core::browser::Scope;
use std::rc::Rc;

impl Shell {
    /// Gives a new chat the list its `@` menu shows.
    pub(super) fn offer_open_mentions(
        &self,
        id: i64,
        view: &Entity<Conversation>,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.weak_entity();
        view.update(cx, |view, cx| {
            let source = move |cx: &App| {
                (shell.upgrade())
                    .map(|shell| shell.read(cx).open_mentions(id, cx))
                    .unwrap_or_default()
            };
            view.set_open_source(Rc::new(source), cx)
        });
    }

    fn mention_scope(&self, session: i64) -> Option<Scope> {
        let summary = self.session_summaries.get(&session)?;
        Some(Scope {
            session,
            project: summary.cwd.clone(),
        })
    }

    /// The pages `session`'s agent can use and its project's terminals.
    pub(super) fn open_mentions(&self, session: i64, cx: &App) -> Vec<OpenMention> {
        let Some(scope) = self.mention_scope(session) else {
            return Vec::new();
        };
        let key = socode_core::files::path_key(&scope.project);
        let mut open: Vec<_> = (self.agent_pages(&scope).into_iter())
            .filter_map(|pane| self.page_mention(pane, true, cx))
            .collect();
        let docked = (self.terminals.iter())
            .filter(|(project, _)| socode_core::files::path_key(project) == key)
            .flat_map(|(_, tabs)| tabs);
        let mut panes: Vec<_> = (self.workspace.terminal_panes.iter())
            .filter(|(_, state)| {
                (self.session_summaries.get(&state.owner))
                    .is_some_and(|owner| socode_core::files::path_key(&owner.cwd) == key)
            })
            .filter_map(|(pane, _)| Some((*pane, self.terminal_pane_views.get(pane)?)))
            .collect();
        panes.sort_by_key(|(pane, _)| pane.unsigned_abs());
        open.extend(
            docked
                .chain(panes.into_iter().map(|(_, view)| view))
                .filter_map(|terminal| terminal_mention(terminal, cx)),
        );
        open
    }

    fn page_mention(&self, pane: i64, reachable: bool, cx: &App) -> Option<OpenMention> {
        let tab = self.browse_tab(pane, cx)?;
        Some(OpenMention::page(
            pane,
            tab.title.to_string(),
            tab.url.to_string(),
            reachable,
        ))
    }

    /// What a drag of `source` is in a message to `chat`; `None` for tabs
    /// that cannot be mentioned.
    fn dragged_mention(&self, source: DragSource, chat: i64, cx: &App) -> Option<OpenMention> {
        match source {
            DragSource::DockTerminal(ix) => {
                let tabs = self.terminals.get(&self.workspace.project)?;
                terminal_mention(tabs.get(ix)?, cx)
            }
            DragSource::Pane(pane) if self.workspace.browser_panes.contains_key(&pane) => {
                let reachable = (self.mention_scope(chat))
                    .is_some_and(|scope| self.agent_pages(&scope).contains(&pane));
                self.page_mention(pane, reachable, cx)
            }
            DragSource::Pane(pane) => terminal_mention(self.terminal_pane_views.get(&pane)?, cx),
            DragSource::Session(_) => None,
        }
    }

    /// Whether `position` is on the composer of the chat `leaf` shows, with
    /// something it can mention.
    pub(super) fn over_composer(
        &self,
        leaf: i64,
        position: Point<Pixels>,
        source: DragSource,
        cx: &App,
    ) -> bool {
        (self.sessions.get(&leaf))
            .and_then(|chat| chat.read(cx).composer_bounds(cx))
            .is_some_and(|bounds| bounds.contains(&position))
            && self.dragged_mention(source, leaf, cx).is_some()
    }

    pub(super) fn mention_in_chat(
        &mut self,
        source: DragSource,
        chat: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mention) = self.dragged_mention(source, chat, cx) else {
            return;
        };
        let Some(view) = self.sessions.get(&chat).cloned() else {
            return;
        };
        self.workspace.active = Some(chat);
        view.update(cx, |view, cx| view.mention_open(mention, window, cx));
        cx.notify();
    }

    /// The composer ringed while a drop would name the tab in its message.
    pub(super) fn chat_drop_hint(&self, id: i64, cx: &App) -> Option<AnyElement> {
        let composer = self.sessions.get(&id)?.read(cx).composer_bounds(cx)?;
        let panes = self.pane_bounds.get()?;
        let tab = self.workspace.active_tab()?;
        let leaves = self.workspace.layout(tab).leaves();
        let rect = leaves.into_iter().find(|leaf| leaf.id == id)?.rect;
        let left = panes.left() + panes.size.width * rect.x;
        let top = panes.top() + panes.size.height * rect.y;
        Some(
            div()
                .debug_selector(move || format!("pane-chat-hint-{id}"))
                .absolute()
                .left(composer.left() - left)
                .top(composer.top() - top)
                .w(composer.size.width)
                .h(composer.size.height)
                .rounded(px(12.))
                .border_2()
                .border_color(accent_color())
                .bg(accent_color().opacity(0.12))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(content(0.8))
                .child("Drop to add to the message")
                .into_any_element(),
        )
    }
}

/// A shell or a run; a feature's view in the dock has nothing to read.
fn terminal_mention(terminal: &Entity<Terminal>, cx: &App) -> Option<OpenMention> {
    if terminal.read(cx).hosted_view().is_some() {
        return None;
    }
    let run = crate::run_ui::run_of(terminal.entity_id(), cx);
    Some(OpenMention::terminal(terminal, run, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_mentions::Target;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    #[gpui::test]
    fn a_browser_tab_dropped_on_the_composer_is_named_in_the_message(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (window, _, session) = crate::shell::tests::window(cx);
        let page = window
            .update(cx, |shell, window, cx| {
                shell.open(session, window, cx);
                let url = "https://a.test/docs".to_owned();
                shell.open_agent_browser_page(session, url, false, cx)
            })
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let selector = |name: String| -> &'static str { Box::leak(name.into_boxed_str()) };
        let grab = cx
            .debug_bounds(selector(format!("group-tab-{page}")))
            .unwrap()
            .center();
        let composer = window
            .update(cx, |shell, _, cx| {
                shell.sessions[&session].read(cx).composer_bounds(cx)
            })
            .unwrap()
            .expect("the composer is drawn");
        cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(composer.center(), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds(selector(format!("pane-chat-hint-{session}")))
                .is_some()
        );
        cx.simulate_mouse_up(composer.center(), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        window
            .update(cx, |shell, _, cx| {
                assert_eq!(
                    shell.workspace.group_tabs(session),
                    [session, page],
                    "the tab stays where it was"
                );
                assert_eq!(shell.workspace.visible_of(session), Some(session));
                let open = shell.open_mentions(session, cx);
                let mention = (open.iter())
                    .find(|m| matches!(m.target, Target::Page { pane, .. } if pane == page))
                    .expect("the `@` menu lists it too");
                assert!(matches!(
                    mention.target,
                    Target::Page {
                        reachable: true,
                        ..
                    }
                ));
                let draft = shell.sessions[&session]
                    .read(cx)
                    .input
                    .read(cx)
                    .content
                    .clone();
                assert_eq!(draft.as_str(), format!("{} ", mention.token));
            })
            .unwrap();
    }
}

//! The footer's Git button and the tool window it opens: one tab of the
//! project's dock, beside its terminals. The window is kept while its tab
//! is closed, so it opens again as it was left.
use super::*;
use crate::{
    code_shell::{context::Checkout, dock::DockTab},
    git_tool_window::{GitToolWindow, OpenCommitFile},
};

/// The tool window's name among its dock's tabs.
pub(super) const GIT_TOOL_TAB: &str = "git-tool-window";

impl Shell {
    /// The tool window's tab in the dock of the project in front.
    fn git_tool_tab(&self, cx: &App) -> Option<(usize, Entity<Terminal>)> {
        let tabs = self.terminals.get(&self.workspace.project)?;
        let ix = tabs.iter().position(|tab| {
            (tab.read(cx).hosted_view()).is_some_and(|hosted| hosted.id == GIT_TOOL_TAB)
        })?;
        Some((ix, tabs[ix].clone()))
    }

    /// The tool window is what the open dock shows.
    pub(super) fn git_tool_window_open(&self, cx: &App) -> bool {
        let Some((ix, _)) = self.git_tool_tab(cx) else {
            return false;
        };
        (self.workspace.docks.get(&self.workspace.project))
            .is_some_and(|dock| dock.open && dock.active == ix)
    }

    /// Shows the tool window, or closes it when it is what the dock shows.
    pub(super) fn toggle_git_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.project.is_empty() || self.workspace.in_chats() {
            return;
        }
        let project = self.workspace.project.clone();
        self.wake_project(&project, cx);
        if let Some((_, tab)) = self.git_tool_tab(cx) {
            if self.git_tool_window_open(cx) {
                self.close_dock_tab(&tab, window, cx);
            } else {
                self.reveal_dock_tab(&tab, window, cx);
            }
            return;
        }
        let view = match &self.git_tool_window {
            Some(view) => view.clone(),
            None => {
                let git = self.git.clone();
                let view = cx.new(|cx| GitToolWindow::new(git, window, cx));
                // A file picked in the Log opens its commit's diff at it.
                self.observations.push(cx.subscribe_in(
                    &view,
                    window,
                    |this, _, event: &OpenCommitFile, window, cx| {
                        this.open_review_tab(
                            crate::review::ReviewTab::Commit {
                                cwd: event.cwd.clone(),
                                sha: event.sha.clone(),
                                short_sha: event.short_sha.clone(),
                                subject: event.subject.clone(),
                                path: Some(event.path.clone()),
                            },
                            OpenIn::PREVIEW,
                            window,
                            cx,
                        );
                    },
                ));
                self.git_tool_window = Some(view.clone());
                view
            }
        };
        view.update(cx, |view, cx| view.set_open(true, cx));
        let (placed, closed) = (view.downgrade(), view.downgrade());
        let tab = DockTab {
            id: GIT_TOOL_TAB.into(),
            title: "Git".into(),
            icon: "git-branch",
            focus: Some(view.focus_handle(cx)),
            view: view.into(),
            controls: None,
            checkout: Checkout {
                folder: project.clone(),
                project,
            },
            on_close: Some(Box::new(move |cx| {
                let _ = closed.update(cx, |view, cx| view.set_open(false, cx));
            })),
            on_placement: Some(std::rc::Rc::new(move |placement, cx| {
                let _ = placed.update(cx, |view, cx| view.place(placement, cx));
            })),
            reveal: true,
        };
        if let Err(error) = self.add_dock_view(tab, window, cx) {
            self.code_notice(error, cx);
        }
    }

    /// The footer's Git button, lit while the tool window is showing.
    pub(super) fn git_tool_window_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.workspace.project.is_empty() || self.workspace.in_chats() {
            return None;
        }
        let open = self.git_tool_window_open(cx);
        let classic = self.workspace.boxy_layout();
        Some(
            div()
                .id("footer-git")
                .debug_selector(|| "footer-git".into())
                .role(Role::Button)
                .aria_label("Git")
                .aria_description("Toggle the Git tool window")
                .aria_toggled(if open {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .h(px(20.))
                .px(px(if classic { 6. } else { 8. }))
                .map(|d| {
                    if classic {
                        d.rounded_md()
                    } else {
                        d.rounded_full()
                    }
                })
                .mr(px(terminal_dock::FOOTER_GAP))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.))
                .whitespace_nowrap()
                .text_size(px(11.))
                .cursor_pointer()
                .text_color(content(if open { 1. } else { 0.55 }))
                .when(open, |d| d.bg(content(0.08)))
                .hover(|s| s.bg(content(0.08)).text_color(content(1.)))
                .child(icon("git-branch", 12.).text_color(if open {
                    accent_color()
                } else {
                    content(0.55)
                }))
                .child("Git")
                .on_click(
                    cx.listener(|this, _, window, cx| this.toggle_git_tool_window(window, cx)),
                )
                .into_any_element(),
        )
    }
}

//! The Git tool window: a tab of the project's dock, opened from the
//! footer's Git button, that shows the repository's log.
mod branch_tree;
mod commit_pane;
mod log;
#[cfg(test)]
mod tests;

use crate::{code_shell::dock::DockPlacement, git_status::ProjectGit, theme::*};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Role, Subscription, Window, div, prelude::*, px,
};
use log::Log;

/// A file of a commit was picked in the Log: its diff is to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpenCommitFile {
    pub(crate) cwd: String,
    pub(crate) sha: String,
    pub(crate) short_sha: String,
    pub(crate) subject: String,
    /// Relative to the repository's folder.
    pub(crate) path: String,
}

pub(crate) struct GitToolWindow {
    git: Entity<ProjectGit>,
    /// The window's one view; a strip of tabs would choose among several.
    log: Entity<Log>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}
impl gpui::EventEmitter<OpenCommitFile> for GitToolWindow {}

impl GitToolWindow {
    pub(crate) fn new(
        git: Entity<ProjectGit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let log = cx.new(|cx| Log::new(git.clone(), window, cx));
        let subscriptions = vec![cx.subscribe(&log, |_, _, event: &OpenCommitFile, cx| {
            cx.emit(event.clone())
        })];
        Self {
            git,
            log,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }
    /// The dock moved or changed size.
    pub(crate) fn place(&mut self, placement: DockPlacement, cx: &mut Context<Self>) {
        let narrow = placement.narrow();
        self.log.update(cx, |log, cx| log.set_narrow(narrow, cx));
    }
    /// The window's tab was added to the dock, or is gone from it.
    pub(crate) fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.log.update(cx, |log, cx| log.set_open(open, cx));
    }
}

impl Focusable for GitToolWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for GitToolWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = &self.git.read(cx).root;
        let available = !root.is_empty() && root != "~";
        div()
            .id("git-tool-window")
            .debug_selector(|| "git-tool-window".into())
            .role(Role::Region)
            .aria_label("Git")
            .track_focus(&self.focus)
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .map(|d| match available {
                true => d.child(self.log.clone()),
                false => d.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(content(0.45))
                        .child("No project folder"),
                ),
            })
    }
}

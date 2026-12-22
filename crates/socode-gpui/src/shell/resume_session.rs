//! "Resume Session by ID…" of a tab group's `+`: a new Claude Code chat bound
//! to a session that began outside the app (a terminal, another editor), so
//! its first turn runs `claude --resume <id>`. The transcript starts empty;
//! the earlier turns stay with Claude Code.
use super::*;

/// The dialog asking for the session id.
pub(super) struct ResumeDialog {
    /// The project whose `+` asked, for a chat in its main checkout; `None`
    /// for a tab group's `+`, where New Session of that menu starts one.
    project: Option<String>,
    pub(super) input: Entity<input::Input>,
    pub(super) error: Option<SharedString>,
    _events: Vec<Subscription>,
}

/// A Claude Code session id as `claude --resume` takes it: a UUID, in lower
/// case. `None` for anything else.
fn parse_session_id(text: &str) -> Option<String> {
    let id = text.trim().to_ascii_lowercase();
    let parts: Vec<&str> = id.split('-').collect();
    (parts.iter().map(|part| part.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|part| part.bytes().all(|b| b.is_ascii_hexdigit())))
    .then_some(id)
}

impl Shell {
    pub(super) fn open_resume_dialog(
        &mut self,
        project: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_preview(cx);
        let input = cx.new(|cx| {
            input::Input::field(
                "Claude Code session ID",
                "00000000-0000-0000-0000-000000000000",
                content(0.3),
                cx,
            )
        });
        let events = vec![
            cx.subscribe_in(
                &input,
                window,
                |this, _, _: &input::Submitted, window, cx| this.confirm_resume(window, cx),
            ),
            cx.subscribe(&input, |this, _, _: &input::Changed, cx| {
                if let Some(dialog) = &mut this.resume_dialog
                    && dialog.error.take().is_some()
                {
                    cx.notify();
                }
            }),
        ];
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.resume_dialog = Some(ResumeDialog {
            project,
            input,
            error: None,
            _events: events,
        });
        cx.notify();
    }

    pub(super) fn close_resume_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.resume_dialog.take().is_some() {
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// Starts a Claude Code chat whose first turn resumes the provider's
    /// session `id`: in `project`'s main checkout, as the project row's New
    /// Session, or with `None` where the current project's New Session
    /// starts one. A session of the app that
    /// already continues the id is opened instead: two chats on one Claude
    /// Code session would write the same transcript and share its warm
    /// process and plugin hook link. Apart from the dialog, so that any list
    /// of sessions can call it.
    pub(super) fn resume_claude_session(
        &mut self,
        id: String,
        project: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let existing = (self.session_summaries.keys().copied()).find(|session| {
            self.session_metadata(*session, cx)
                .summary
                .provider_id
                .as_ref()
                == Some(&id)
        });
        if let Some(existing) = existing {
            if self.deleting.contains(&existing) {
                return Err("The session that continues this ID is being deleted.");
            }
            self.open(existing, window, cx);
            return Ok(());
        }
        // Asked for twice before the first chat exists: that one opens.
        if self.resuming.contains(&id) {
            return Ok(());
        }
        if let Some(path) = project {
            if self.workspace.project != path {
                self.select_project(path.to_owned(), window, cx);
            }
            if self.workspace.project != path {
                return Err("The project could not be opened.");
            }
            // The project row always targets the main checkout.
            self.worktree_focus.remove(path);
        }
        self.resuming.insert(id.clone());
        // Always Claude Code: the id means nothing to another provider.
        let here = project.is_none() && self.empty_workspace_showing(cx);
        self.create_session_resuming(
            self.explicit_choice(Kind::Claude),
            false,
            None,
            here,
            Some(id),
            cx,
        );
        Ok(())
    }

    /// Starts the chat, or says why the id cannot be used and starts nothing.
    pub(super) fn confirm_resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.resume_dialog else {
            return;
        };
        let project = dialog.project.clone();
        let result = parse_session_id(&dialog.input.read(cx).content)
            .ok_or("Enter a session ID such as 123e4567-e89b-42d3-a456-426614174000.")
            .and_then(|id| self.resume_claude_session(id, project.as_deref(), window, cx));
        match result {
            Ok(()) => self.close_resume_dialog(window, cx),
            Err(error) => {
                if let Some(dialog) = &mut self.resume_dialog {
                    dialog.error = Some(error.into());
                }
                cx.notify();
            }
        }
    }

    /// The dialog, centred over the window.
    pub(super) fn resume_modal(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.resume_dialog.as_ref()?;
        let width = 420f32.min(window.viewport_size().width.as_f32() - 24.);
        let weak = cx.weak_entity();
        Some(
            div()
                .absolute()
                .size_full()
                .child(crate::modal::scrim("resume-session-scrim"))
                .child(
                    popover("resume-session-modal", Anchor::Center)
                        .modal_surface(self.workspace.boxy_layout())
                        .width(width)
                        .gap(0.)
                        .priority(60)
                        .on_dismiss(move |window, cx| {
                            let _ =
                                weak.update(cx, |this, cx| this.close_resume_dialog(window, cx));
                        })
                        .child(
                            div()
                                .id("resume-session-dialog")
                                .debug_selector(|| "resume-session-dialog".into())
                                .role(Role::Dialog)
                                .aria_label("Resume Session by ID")
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_4()
                                .text_size(px(12.))
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(content(1.))
                                        .child("Resume Session by ID"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1p5()
                                        .child(crate::modal::field(
                                            "Claude Code session ID",
                                            "resume-session-field",
                                            &dialog.input,
                                            false,
                                        ))
                                        .child(match &dialog.error {
                                            Some(error) => div()
                                                .id("resume-session-error")
                                                .debug_selector(|| "resume-session-error".into())
                                                .role(Role::Alert)
                                                .text_size(px(11.))
                                                .text_color(rgb(0xf87171))
                                                .child(error.clone()),
                                            None => div()
                                                .id("resume-session-help")
                                                .text_size(px(11.))
                                                .text_color(content(0.45))
                                                .child(
                                                    "The next message continues that session with Claude \
                                                     Code. It must come from this folder and the same \
                                                     Claude account. Its earlier messages are not \
                                                     shown here.",
                                                ),
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .gap_2()
                                        .child(
                                            crate::modal::ghost_button("resume-cancel", "Cancel")
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.close_resume_dialog(window, cx)
                                                })),
                                        )
                                        .child(
                                            crate::modal::primary_button(
                                                "resume-confirm",
                                                "Resume",
                                            )
                                            .debug_selector(|| "resume-confirm".into())
                                            .cursor_pointer()
                                            .on_click(
                                                cx.listener(|this, _, window, cx| {
                                                    this.confirm_resume(window, cx)
                                                }),
                                            ),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, WindowHandle};

    const ID: &str = "123e4567-e89b-42d3-a456-426614174000";

    fn setup(cx: &mut TestAppContext) -> WindowHandle<Shell> {
        cx.update(|cx| {
            crate::shell::bind_keys(cx);
            crate::input::bind(cx);
            crate::popover::bind(cx);
        });
        crate::shell::tests::window(cx).0
    }

    /// Opens the dialog from the `+` menu and confirms it with `text`.
    fn resume(window: WindowHandle<Shell>, text: &str, cx: &mut TestAppContext) {
        window
            .update(cx, |shell, w, cx| {
                let visible = shell.workspace.active.unwrap();
                shell.run_menu(MenuTarget::GroupAdd(visible), "resume-session", None, w, cx);
                let dialog = shell.resume_dialog.as_ref().expect("the dialog opened");
                (dialog.input).update(cx, |input, cx| input.set_text(text.into(), cx));
            })
            .unwrap();
        // Typing is over, and with it the change that clears an old message.
        cx.run_until_parked();
        window
            .update(cx, |shell, w, cx| shell.confirm_resume(w, cx))
            .unwrap();
        cx.run_until_parked();
    }

    #[test]
    fn only_a_uuid_is_a_session_id() {
        assert_eq!(parse_session_id(&format!("  {ID}\n")).as_deref(), Some(ID));
        assert_eq!(
            parse_session_id(&ID.to_uppercase()).as_deref(),
            Some(ID),
            "any letter case is the same id"
        );
        for malformed in [
            "",
            "   ",
            "123e4567",
            "123e4567-e89b-42d3-a456-42661417400",
            "123e4567-e89b-42d3-a456-42661417400g",
            "123e4567e89b42d3a456426614174000",
            "--resume 123e4567-e89b-42d3-a456-426614174000",
        ] {
            assert_eq!(parse_session_id(malformed), None, "{malformed:?}");
        }
    }

    #[gpui::test]
    fn the_new_tab_menu_offers_resume_next_to_new_session(cx: &mut TestAppContext) {
        let window = setup(cx);
        window
            .update(cx, |shell, _, cx| {
                let (_, items, _, _) = shell.group_add_menu(cx);
                assert!(matches!(
                    &items[0],
                    MenuItem::Action(a) if a.id.as_ref() == "session" && a.label.as_ref() == "New Session"
                ));
                assert!(matches!(
                    &items[1],
                    MenuItem::Action(a) if a.id.as_ref() == "resume-session"
                        && a.label.as_ref() == "Resume Session by ID\u{2026}"
                ));
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_pasted_id_starts_a_claude_chat_whose_first_turn_resumes_it(cx: &mut TestAppContext) {
        let window = setup(cx);
        let before = window
            .update(cx, |shell, _, _| shell.session_summaries.len())
            .unwrap();
        resume(window, &format!(" {ID} "), cx);
        let new = window
            .update(cx, |shell, _, cx| {
                assert!(shell.resume_dialog.is_none());
                assert_eq!(shell.session_summaries.len(), before + 1);
                let new = shell.workspace.active.unwrap();
                // What the turn reads its `--resume` id from.
                let summary = &shell.sessions[&new].read(cx).summary;
                assert_eq!(summary.provider_id.as_deref(), Some(ID));
                assert_eq!(summary.provider, "claude");
                assert_eq!(summary.title, "Resumed 123e4567");
                assert_eq!(summary.cwd, shell.workspace.project);
                let saved = locked(&shell.store).unwrap().sessions().unwrap();
                let saved = saved.iter().find(|s| s.id == new).unwrap();
                assert_eq!(saved.provider_id.as_deref(), Some(ID));
                assert_eq!(saved.title, "Resumed 123e4567");
                new
            })
            .unwrap();

        // The same id again opens that chat instead of starting a second.
        window
            .update(cx, |shell, w, cx| {
                let other = *(shell.session_summaries.keys())
                    .find(|id| shell.session_summaries[id].provider == "claude" && **id != new)
                    .unwrap();
                shell.open(other, w, cx);
                assert_eq!(shell.workspace.active, Some(other));
            })
            .unwrap();
        resume(window, ID, cx);
        window
            .update(cx, |shell, _, _| {
                assert!(shell.resume_dialog.is_none());
                assert_eq!(shell.session_summaries.len(), before + 1);
                assert_eq!(shell.workspace.active, Some(new));
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_second_request_before_the_first_chat_exists_starts_one_chat(cx: &mut TestAppContext) {
        let window = setup(cx);
        let before = window
            .update(cx, |shell, w, cx| {
                shell.resume_claude_session(ID.into(), None, w, cx).unwrap();
                shell.resume_claude_session(ID.into(), None, w, cx).unwrap();
                shell.session_summaries.len()
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| {
                assert_eq!(shell.session_summaries.len(), before + 1);
                assert!(shell.resuming.is_empty());
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_resumed_chat_without_messages_is_not_a_blank_one(cx: &mut TestAppContext) {
        let window = setup(cx);
        resume(window, ID, cx);
        let (resumed, blank, started) = window
            .update(cx, |shell, w, cx| {
                let resumed = shell.workspace.active.unwrap();
                // Never the chat a project opens on, unlike a new session.
                assert!(!shell.blank_chat(resumed, cx));
                let project = shell.workspace.project.clone();
                let store = locked(&shell.store).unwrap();
                let blank = store.create("claude", &project).unwrap();
                let mut started = store.create("claude", &project).unwrap();
                drop(store);
                started.has_messages = true;
                let ids = (blank.id, started.id);
                shell.add(blank, cx);
                shell.add(started, cx);
                assert!(shell.blank_chat(ids.0, cx));
                shell.open(resumed, w, cx);
                (resumed, ids.0, ids.1)
            })
            .unwrap();
        cx.run_until_parked();
        // Opening a conversation takes over a blank pane, not the resumed one.
        window
            .update(cx, |shell, w, cx| {
                shell.open(started, w, cx);
                assert!(shell.workspace.tab_of(resumed).is_some());
                shell.open(blank, w, cx);
            })
            .unwrap();
        cx.run_until_parked();
        let other = window
            .update(cx, |shell, w, cx| {
                let project = shell.workspace.project.clone();
                let mut other = locked(&shell.store)
                    .unwrap()
                    .create("claude", &project)
                    .unwrap();
                other.has_messages = true;
                let other_id = other.id;
                shell.add(other, cx);
                assert!(shell.workspace.tab_of(blank).is_some());
                shell.open(other_id, w, cx);
                other_id
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| {
                assert!(
                    shell.workspace.tab_of(blank).is_none(),
                    "the blank pane gave way"
                );
                assert!(shell.workspace.tab_of(other).is_some());
                assert!(shell.workspace.tab_of(resumed).is_some());
            })
            .unwrap();
    }

    #[gpui::test]
    fn the_project_rows_resume_starts_the_chat_in_that_project(cx: &mut TestAppContext) {
        let window = setup(cx);
        let other = "/work/another-project".to_owned();
        window
            .update(cx, |shell, w, cx| {
                assert_ne!(shell.workspace.project, other);
                let target = MenuTarget::ProjectNew {
                    path: other.clone(),
                };
                shell.run_menu(target, "resume-session", None, w, cx);
                let dialog = shell.resume_dialog.as_ref().expect("the dialog opened");
                (dialog.input).update(cx, |input, cx| input.set_text(ID.into(), cx));
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, w, cx| shell.confirm_resume(w, cx))
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, _, cx| {
                assert_eq!(shell.workspace.project, other);
                let new = shell.workspace.active.unwrap();
                let summary = &shell.sessions[&new].read(cx).summary;
                assert_eq!(summary.provider_id.as_deref(), Some(ID));
                assert_eq!(summary.cwd, other);
            })
            .unwrap();
    }

    #[gpui::test]
    fn empty_and_malformed_ids_create_nothing(cx: &mut TestAppContext) {
        let window = setup(cx);
        let before = window
            .update(cx, |shell, _, _| shell.session_summaries.len())
            .unwrap();
        for text in ["", "   ", "not-a-session", "123e4567-e89b-42d3-a456"] {
            resume(window, text, cx);
            window
                .update(cx, |shell, w, cx| {
                    let dialog = shell.resume_dialog.as_ref().expect("the dialog stays");
                    assert!(dialog.error.is_some(), "{text:?} is refused");
                    assert_eq!(shell.session_summaries.len(), before, "{text:?}");
                    assert!(
                        (locked(&shell.store).unwrap().sessions().unwrap().iter())
                            .all(|s| s.provider_id.is_none())
                    );
                    shell.close_resume_dialog(w, cx);
                })
                .unwrap();
        }
    }
}

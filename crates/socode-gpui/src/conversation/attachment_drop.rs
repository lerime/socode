use super::*;
use crate::explorer::DraggedFile;
use crate::open_mentions::OpenMention;
use crate::shell::{DraggedBrowsePage, DraggedBrowseTab};
use crate::sprint_board::DraggedCard;
use crate::transcript::find;
use gpui::ExternalPaths;

impl Conversation {
    /// Like the session drop region, accepts files and folders over the transcript as well
    /// as the input. Both sources go through the same attachment validation.
    pub(super) fn attachment_drop_target(
        &mut self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if !cx.has_active_drag() {
            self.file_drag = false;
        }
        div()
            .id(id)
            .key_context("Session")
            // Find in the conversation, from the composer or the transcript.
            // The Edit menu's Find is the editor's action.
            .on_action(cx.listener(|this, _: &find::Find, window, cx| {
                this.transcript
                    .update(cx, |transcript, cx| transcript.open_find(window, cx));
            }))
            .on_action(
                cx.listener(|this, _: &crate::file_editor::Find, window, cx| {
                    this.transcript
                        .update(cx, |transcript, cx| transcript.open_find(window, cx));
                }),
            )
            .on_action(cx.listener(|this, _: &find::FindNext, window, cx| {
                this.transcript
                    .update(cx, |transcript, cx| transcript.step_find(false, window, cx));
            }))
            .on_action(cx.listener(|this, _: &find::FindPrevious, window, cx| {
                this.transcript
                    .update(cx, |transcript, cx| transcript.step_find(true, window, cx));
            }))
            .relative()
            .child(self.completion.read(cx).container_probe())
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, event: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                    this.set_file_drag(event.bounds.contains(&event.event.position), cx);
                },
            ))
            .on_drag_move::<DraggedFile>(cx.listener(
                |this, event: &gpui::DragMoveEvent<DraggedFile>, _, cx| {
                    this.set_file_drag(event.bounds.contains(&event.event.position), cx);
                },
            ))
            .on_drag_move::<DraggedBrowseTab>(cx.listener(
                |this, event: &gpui::DragMoveEvent<DraggedBrowseTab>, _, cx| {
                    this.set_file_drag(event.bounds.contains(&event.event.position), cx);
                },
            ))
            .on_drag_move::<DraggedBrowsePage>(cx.listener(
                |this, event: &gpui::DragMoveEvent<DraggedBrowsePage>, _, cx| {
                    this.set_file_drag(event.bounds.contains(&event.event.position), cx);
                },
            ))
            .on_drag_move::<DraggedCard>(cx.listener(
                |this, event: &gpui::DragMoveEvent<DraggedCard>, _, cx| {
                    this.set_file_drag(event.bounds.contains(&event.event.position), cx);
                },
            ))
            .on_file_drop_exit(cx.listener(|this, _, _, cx| this.set_file_drag(false, cx)))
            .on_mouse_exit(cx.listener(|this, _, _, cx| this.set_file_drag(false, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.set_file_drag(false, cx)),
            )
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.file_drag {
                    cx.stop_active_drag(window);
                    this.set_file_drag(false, cx);
                    cx.stop_propagation();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.set_file_drag(false, cx);
                if paths.paths().is_empty() {
                    this.attachment_error = Some(
                        "This drag did not provide a file. Save the image, then drag the saved file here."
                            .into(),
                    );
                    cx.notify();
                } else {
                    this.add_attachments(paths.paths().to_vec(), cx);
                }
                window.focus(&this.input.focus_handle(cx), cx);
            }))
            .on_drop(cx.listener(|this, file: &DraggedFile, window, cx| {
                this.set_file_drag(false, cx);
                this.add_attachments(vec![file.path.clone()], cx);
                window.focus(&this.input.focus_handle(cx), cx);
            }))
            .on_drop(cx.listener(|this, tab: &DraggedBrowseTab, window, cx| {
                this.drop_page(tab.pane, window, cx)
            }))
            .on_drop(cx.listener(|this, page: &DraggedBrowsePage, window, cx| {
                this.drop_page(page.pane, window, cx)
            }))
            .on_drop(cx.listener(|this, card: &DraggedCard, window, cx| {
                this.set_file_drag(false, cx);
                this.mention_open(OpenMention::card(&card.id, &card.title), window, cx);
            }))
    }

    fn drop_page(&mut self, pane: i64, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.set_file_drag(false, cx);
        self.completion.update(cx, |completion, cx| {
            completion.mention_page(pane, window, cx)
        });
    }

    /// Names an open tab, a terminal or a card in the draft.
    pub(crate) fn mention_open(
        &mut self,
        mention: OpenMention,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.completion
            .update(cx, |completion, cx| completion.mention(mention, window, cx));
    }

    pub(crate) fn set_open_source(
        &mut self,
        source: crate::open_mentions::Source,
        cx: &mut Context<Self>,
    ) {
        self.completion
            .update(cx, |completion, _| completion.set_open_source(source));
    }

    pub(crate) fn composer_bounds(&self, cx: &gpui::App) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.completion.read(cx).composer_bounds()
    }

    fn set_file_drag(&mut self, over: bool, cx: &mut Context<Self>) {
        if self.file_drag != over {
            self.file_drag = over;
            cx.notify();
        }
    }

    pub(super) fn attachment_drop_overlay(&self, radius: f32) -> Option<AnyElement> {
        self.file_drag.then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(accent_color().opacity(0.08))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(content(0.7))
                .child("Drop to add to the message")
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use socode_core::{store::Store, transcript::Row};
    use std::sync::Mutex;

    #[gpui::test]
    fn a_dropped_folder_joins_the_draft(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(Path::new(":memory:")).unwrap();
        let summary = store.create("codex", "/missing/folder").unwrap();
        let window = cx.update(|cx| {
            cx.set_reduce_motion(true);
            input::bind(cx);
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    let mut view = Conversation::new(summary, Arc::new(Mutex::new(store)), cx);
                    view.loaded = true;
                    view
                })
            })
            .unwrap()
        });
        window
            .update(cx, |view, _, cx| {
                view.add_attachments(vec![folder.path().into()], cx)
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |view, _, _| {
                assert_eq!(view.attachments, [folder.path().to_path_buf()]);
                assert!(view.attachment_error.is_none());
            })
            .unwrap();
    }

    #[gpui::test]
    fn find_opens_from_the_composer_and_escape_returns_to_it(cx: &mut TestAppContext) {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let summary = store.create("codex", "/missing/find").unwrap();
        let window = cx.update(|cx| {
            cx.set_reduce_motion(true);
            input::bind(cx);
            crate::popover::bind(cx);
            crate::file_editor::bind(cx);
            find::bind(cx);
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    let mut view = Conversation::new(summary, Arc::new(Mutex::new(store)), cx);
                    view.loaded = true;
                    view.summary.has_messages = true;
                    view
                })
            })
            .unwrap()
        });
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        window
            .update(visual, |view, window, cx| {
                let row = |role: &str, text: &str| Row {
                    role: role.into(),
                    text: text.into(),
                    first: true,
                    sent_at: None,
                };
                view.transcript.update(cx, |transcript, cx| {
                    transcript.patch(
                        0,
                        vec![
                            row("user", "Where is the needle?"),
                            row("assistant", "The needle is in the haystack."),
                        ],
                        cx,
                    )
                });
                window.focus(&view.input.focus_handle(cx), cx);
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("transcript-find").is_none());
        let m = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        visual.simulate_keystrokes(&format!("{m}-f"));
        visual.run_until_parked();
        assert!(
            visual.debug_bounds("transcript-find").is_some(),
            "the composer's find opens the transcript's bar"
        );
        visual.simulate_input("needle");
        visual.run_until_parked();
        window
            .update(visual, |view, _, cx| {
                assert!(
                    view.input.read(cx).content.is_empty(),
                    "typing goes to the bar, not the composer"
                );
                assert!(view.transcript.read(cx).find_open());
            })
            .unwrap();
        // The next match, from the bar and, once it is closed, not at all.
        visual.simulate_keystrokes(&format!("{m}-g"));
        visual.simulate_keystrokes("escape");
        visual.run_until_parked();
        assert!(visual.debug_bounds("transcript-find").is_none());
        window
            .update(visual, |view, window, cx| {
                assert!(view.input.focus_handle(cx).is_focused(window));
            })
            .unwrap();
    }
}

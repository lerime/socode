//! The footer's Git button, the action behind it and the dock tab they open.
use super::{git_tool_window::GIT_TOOL_TAB, tests::window, *};
use gpui::{TestAppContext, VisualTestContext, WindowHandle};

const PROJECT: &str = "/work/monocode";

fn shell(cx: &mut TestAppContext) -> (WindowHandle<Shell>, VisualTestContext) {
    let (window, _, _) = window(cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    let visual = VisualTestContext::from_window(window.into(), cx);
    visual.run_until_parked();
    (window, visual)
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"));
    visual.simulate_click(bounds.center(), Default::default());
    visual.run_until_parked();
}

/// The titles of the tabs in the project's dock, and whether the Git tool
/// window is what the open dock shows.
fn dock(window: WindowHandle<Shell>, visual: &mut VisualTestContext) -> (Vec<String>, bool) {
    window
        .update(visual, |shell, _, cx| {
            let titles = (shell.terminals.get(PROJECT))
                .map(|tabs| tabs.iter().map(|tab| tab.read(cx).title.clone()).collect())
                .unwrap_or_default();
            (titles, shell.git_tool_window_open(cx))
        })
        .unwrap()
}

#[gpui::test]
fn the_footer_button_toggles_the_tool_window_and_shows_it_open(cx: &mut TestAppContext) {
    let (window, mut visual) = shell(cx);
    let visual = &mut visual;
    // The button sits immediately before Keep awake.
    let git = visual.debug_bounds("footer-git").unwrap();
    let keep_awake = visual.debug_bounds("footer-keep-awake").unwrap();
    assert!(git.right() <= keep_awake.left());
    assert!(keep_awake.left() - git.right() < px(8.));
    assert_eq!(git.size.height, keep_awake.size.height);
    assert_eq!(dock(window, visual), (vec![], false));
    assert!(visual.debug_bounds("git-tool-window").is_none());

    click(visual, "footer-git");
    assert_eq!(dock(window, visual), (vec!["Git".to_owned()], true));
    assert!(visual.debug_bounds("git-tool-window").is_some());
    assert!(visual.debug_bounds("terminal-dock").is_some());
    window
        .update(visual, |shell, _, _| {
            let dock = &shell.workspace.docks[PROJECT];
            // A view's tab is never saved: a restart does not reopen it.
            assert!(dock.open && dock.is_transient(0));
        })
        .unwrap();

    // Pressed again, it closes; the dock had nothing else, so it goes too.
    click(visual, "footer-git");
    assert_eq!(dock(window, visual), (vec![], false));
    assert!(visual.debug_bounds("git-tool-window").is_none());
    assert!(visual.debug_bounds("terminal-dock").is_none());
    let kept = window
        .update(visual, |shell, _, _| shell.git_tool_window.clone())
        .unwrap();
    assert!(kept.is_some());

    // Reopened, it is the same window, so what it showed is still there.
    click(visual, "footer-git");
    window
        .update(visual, |shell, _, cx| {
            assert_eq!(shell.git_tool_window, kept);
            let tab = &shell.terminals[PROJECT][0];
            let hosted = tab.read(cx).hosted_view().unwrap();
            assert_eq!(hosted.id, GIT_TOOL_TAB);
            assert_eq!(Some(hosted.view.entity_id()), kept.map(|k| k.entity_id()));
        })
        .unwrap();
}

#[gpui::test]
fn the_button_is_lit_only_while_the_dock_shows_the_tool_window(cx: &mut TestAppContext) {
    let (window, mut visual) = shell(cx);
    let visual = &mut visual;
    window
        .update(visual, |shell, _, cx| {
            shell.workspace.preferences.terminal_placement = "dock".into();
            cx.notify();
        })
        .unwrap();
    visual.run_until_parked();
    click(visual, "footer-git");
    assert!(dock(window, visual).1);
    // A terminal takes the dock: the window is still a tab, but not shown.
    window
        .update(visual, |shell, window, cx| shell.new_terminal(window, cx))
        .unwrap();
    visual.run_until_parked();
    let (titles, open) = dock(window, visual);
    assert_eq!(titles.len(), 2);
    assert!(!open);
    assert!(visual.debug_bounds("git-tool-window").is_none());
    // The button brings it back in front instead of closing it.
    click(visual, "footer-git");
    let (titles, open) = dock(window, visual);
    assert_eq!(titles.len(), 2);
    assert!(open);
    assert!(visual.debug_bounds("git-tool-window").is_some());
    // A closed dock does not count as showing it, and the button opens it.
    window
        .update(visual, |shell, window, cx| {
            shell.toggle_terminal(window, cx)
        })
        .unwrap();
    visual.run_until_parked();
    assert!(!dock(window, visual).1);
    click(visual, "footer-git");
    assert!(dock(window, visual).1);
    // Closing it leaves the terminal its dock.
    click(visual, "footer-git");
    let (titles, open) = dock(window, visual);
    assert_eq!(titles.len(), 1);
    assert!(!open && titles[0] != "Git");
    assert!(visual.debug_bounds("terminal-dock").is_some());
}

#[gpui::test]
fn the_action_is_in_the_palette_and_the_menu_without_a_key(cx: &mut TestAppContext) {
    let (window, mut visual) = shell(cx);
    let visual = &mut visual;
    let item = window
        .update(visual, |shell, window, cx| {
            let catalog = shell.action_catalog(window, cx);
            catalog
                .into_iter()
                .find(|item| item.id.as_ref() == "Git: Toggle Tool Window")
        })
        .unwrap()
        .expect("the palette lists the action");
    assert_eq!(item.group.as_ref(), "Git");
    assert!(item.keys.is_none(), "no default key");
    visual.update(|_, cx| {
        let bound = cx
            .key_bindings()
            .borrow()
            .bindings()
            .any(|binding| binding.action().partial_eq(&ToggleGitToolWindow));
        assert!(!bound);
    });

    // Running the palette's entry opens the window, and again closes it.
    // Actions reach the shell from what has focus in the drawn tree.
    window
        .update(visual, |shell, window, cx| {
            shell.focus_workspace(window, cx)
        })
        .unwrap();
    visual.run_until_parked();
    visual.refresh().unwrap();
    visual.update(|window, cx| (item.run)(window, cx));
    visual.run_until_parked();
    assert!(dock(window, visual).1);
    visual.dispatch_action(ToggleGitToolWindow);
    visual.run_until_parked();
    assert!(!dock(window, visual).1);

    // The menu bar offers it under Git.
    visual.update(|_, cx| {
        cx.set_global(crate::settings::Preferences::default());
        crate::app_menu::ready(cx);
        let menus = cx.get_menus().unwrap_or_default();
        let git = menus
            .iter()
            .find(|menu| menu.name.as_ref() == "Git")
            .unwrap();
        let listed = git.items.iter().any(|item| match item {
            gpui::OwnedMenuItem::Action { name, action, .. } => {
                name == "Toggle Git Tool Window" && action.partial_eq(&ToggleGitToolWindow)
            }
            _ => false,
        });
        assert!(listed);
    });
}

#[gpui::test]
fn without_a_project_there_is_no_git_button(cx: &mut TestAppContext) {
    let (window, mut visual) = shell(cx);
    let visual = &mut visual;
    window
        .update(visual, |shell, window, cx| {
            shell.workspace.project.clear();
            assert!(shell.git_tool_window_button(cx).is_none());
            shell.toggle_git_tool_window(window, cx);
            assert!(shell.git_tool_window.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn a_file_picked_in_the_log_opens_its_commits_diff_at_that_file(cx: &mut TestAppContext) {
    let (window, mut visual) = shell(cx);
    let visual = &mut visual;
    click(visual, "footer-git");
    let commit_tabs = |visual: &mut VisualTestContext| {
        window
            .update(visual, |shell, _, cx| {
                (shell.reviews.values())
                    .flat_map(|review| review.read(cx).state.tabs.clone())
                    .filter(|tab| matches!(tab, crate::review::ReviewTab::Commit { .. }))
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    assert_eq!(commit_tabs(visual), []);

    let pick = |visual: &mut VisualTestContext, path: &str| {
        let picked = crate::git_tool_window::OpenCommitFile {
            cwd: PROJECT.into(),
            sha: "abcdef1234".into(),
            short_sha: "abcdef1".into(),
            subject: "Fix".into(),
            path: path.into(),
        };
        window
            .update(visual, |shell, _, cx| {
                let view = shell.git_tool_window.clone().unwrap();
                view.update(cx, |_, cx| cx.emit(picked));
            })
            .unwrap();
        visual.run_until_parked();
    };
    let tab = |path: &str| crate::review::ReviewTab::Commit {
        cwd: PROJECT.into(),
        sha: "abcdef1234".into(),
        short_sha: "abcdef1".into(),
        subject: "Fix".into(),
        path: Some(path.into()),
    };
    pick(visual, "src/a.rs");
    assert_eq!(commit_tabs(visual), [tab("src/a.rs")]);

    // Another file of the same commit: the same tab, moved to that file.
    pick(visual, "src/b.rs");
    assert_eq!(commit_tabs(visual), [tab("src/b.rs")]);
}

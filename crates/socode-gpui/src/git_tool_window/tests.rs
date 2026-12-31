//! The Log against real repositories: the branch tree, the filters, the
//! pages read on scroll, and the selected commit's files and details.
use super::{
    OpenCommitFile,
    branch_tree::BranchRow,
    log::{DateRange, Log},
};
use crate::{git_graph, git_status::ProjectGit, history::LOG_PAGE, input};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, WindowHandle, px, size};
use std::{cell::RefCell, io::Write, path::Path, process::Stdio, rc::Rc, time::Duration};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Ada")
        .env("GIT_AUTHOR_EMAIL", "ada@example.com")
        .env("GIT_COMMITTER_NAME", "Ada")
        .env("GIT_COMMITTER_EMAIL", "ada@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn write(dir: &Path, relative: &str, text: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `main` with "first" and "Add sources" (three files, a body), the branch
/// `feature/x` with Bob's "Feature work" on top of "first", and the tag `v1`
/// on "first". `origin/main` is where `main` is.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "--quiet", "-b", "main"]);
    write(root, "README.md", "one\n");
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "first"]);
    git(root, &["tag", "v1"]);
    git(root, &["checkout", "--quiet", "-b", "feature/x"]);
    write(root, "docs/guide.md", "guide\n");
    git(root, &["add", "."]);
    git(
        root,
        &[
            "commit",
            "--quiet",
            "--author=Bob <bob@example.com>",
            "-m",
            "Feature work",
        ],
    );
    git(root, &["checkout", "--quiet", "main"]);
    write(root, "README.md", "two\n");
    write(root, "src/a.rs", "a\n");
    write(root, "src/b.rs", "b\n");
    git(root, &["add", "."]);
    git(
        root,
        &["commit", "--quiet", "-m", "Add sources\n\nThe body line."],
    );
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    dir
}

/// `count` commits on `main`, every tenth a merge of a one-commit side
/// branch, written in one go.
fn long_repo(count: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "--quiet", "-b", "main"]);
    let mut stream = String::new();
    let mut commit = |mark: usize, branch: &str, parents: &[usize]| {
        let message = format!("commit {mark}");
        stream.push_str(&format!(
            "commit refs/heads/{branch}\nmark :{mark}\ncommitter Ada <ada@example.com> {} +0000\ndata {}\n{message}\n",
            1_700_000_000 + mark * 60,
            message.len(),
        ));
        for (ix, parent) in parents.iter().enumerate() {
            let line = if ix == 0 { "from" } else { "merge" };
            stream.push_str(&format!("{line} :{parent}\n"));
        }
        stream.push('\n');
    };
    let mut tip = 0;
    let mut mark = 0;
    while mark < count {
        mark += 1;
        if mark % 10 == 0 && mark + 1 < count {
            // A side commit, then the merge that takes it in.
            commit(mark, "side", &[tip]);
            mark += 1;
            commit(mark, "main", &[tip, mark - 1]);
        } else if tip == 0 {
            commit(mark, "main", &[]);
        } else {
            commit(mark, "main", &[tip]);
        }
        tip = mark;
    }
    let mut import = std::process::Command::new("git")
        .args(["fast-import", "--quiet"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    (import.stdin.take().unwrap())
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(import.wait().unwrap().success());
    dir
}

fn open(cx: &mut TestAppContext, dir: &Path) -> (WindowHandle<Log>, VisualTestContext) {
    let (window, visual, _) = open_with_git(cx, dir);
    (window, visual)
}

fn open_with_git(
    cx: &mut TestAppContext,
    dir: &Path,
) -> (WindowHandle<Log>, VisualTestContext, Entity<ProjectGit>) {
    let cwd = dir.to_string_lossy().into_owned();
    cx.update(input::bind);
    cx.update(crate::popover::bind);
    cx.update(|cx| cx.set_reduce_motion(true));
    let git = cx.new(|cx| ProjectGit::new(cwd, cx));
    let window = cx.update(|cx| {
        let git = git.clone();
        cx.open_window(Default::default(), |window, cx| {
            cx.new(|cx| Log::new(git, window, cx))
        })
        .unwrap()
    });
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_resize(size(px(1400.), px(600.)));
    settle(&mut visual);
    (window, visual, git)
}

/// Lets the reads finish and the typing pause pass, then draws.
fn settle(visual: &mut VisualTestContext) {
    for _ in 0..4 {
        visual.executor().advance_clock(Duration::from_millis(400));
        visual.run_until_parked();
    }
    visual.refresh().unwrap();
    visual.run_until_parked();
}

fn click(visual: &mut VisualTestContext, selector: &str) {
    let bounds = visual
        .debug_bounds(Box::leak(selector.to_owned().into_boxed_str()))
        .unwrap_or_else(|| panic!("{selector} is not drawn"));
    visual.simulate_click(bounds.center(), Default::default());
    settle(visual);
}

fn subjects(window: WindowHandle<Log>, visual: &mut VisualTestContext) -> Vec<String> {
    window
        .update(visual, |log, _, cx| log.history().read(cx).subjects())
        .unwrap()
}

fn revision(window: WindowHandle<Log>, visual: &mut VisualTestContext) -> Option<String> {
    window
        .update(visual, |log, _, cx| {
            log.history().read(cx).query().unwrap().revision.clone()
        })
        .unwrap()
}

#[gpui::test]
fn the_tree_lists_head_then_local_and_remote_and_its_field_narrows_it(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    let names = |visual: &mut VisualTestContext| {
        window
            .update(visual, |log, _, _| {
                log.branch_rows()
                    .iter()
                    .map(|row| match row {
                        BranchRow::Head => "HEAD (Current Branch)".to_owned(),
                        BranchRow::Group { group, open, .. } => {
                            format!("{}{}", group.label(), if *open { "" } else { " (folded)" })
                        }
                        BranchRow::Ref { name, current, .. } => {
                            format!("{name}{}", if *current { " *" } else { "" })
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    assert_eq!(
        names(visual),
        [
            "HEAD (Current Branch)",
            "Local",
            "feature/x",
            "main *",
            "Remote",
            "origin/main",
            "Tags (folded)"
        ]
    );
    assert!(visual.debug_bounds("log-branch:HEAD").is_some());
    assert!(visual.debug_bounds("log-branch:feature/x").is_some());

    window
        .update(visual, |log, _, cx| log.type_filter("branch", "FEAT", cx))
        .unwrap();
    settle(visual);
    assert_eq!(
        names(visual),
        ["HEAD (Current Branch)", "Local", "feature/x"]
    );
    assert!(visual.debug_bounds("log-branch:main").is_none());

    // A tag is found by the same field, its group opened for it.
    window
        .update(visual, |log, _, cx| log.type_filter("branch", "v1", cx))
        .unwrap();
    settle(visual);
    assert_eq!(names(visual), ["HEAD (Current Branch)", "Tags", "v1"]);
}

#[gpui::test]
fn picking_a_branch_reads_its_log_and_head_reads_the_checkout_again(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    assert_eq!(revision(window, visual), None);
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);

    click(visual, "log-branch:feature/x");
    assert_eq!(
        revision(window, visual).as_deref(),
        Some("refs/heads/feature/x")
    );
    assert_eq!(subjects(window, visual), ["Feature work", "first"]);

    // The chip's button goes back to HEAD, as the tree's first row does.
    click(visual, "log-branch-clear");
    assert_eq!(revision(window, visual), None);
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);
    assert!(visual.debug_bounds("log-branch-clear").is_none());

    click(visual, "log-group:Tags");
    click(visual, "log-branch:v1");
    assert_eq!(revision(window, visual).as_deref(), Some("refs/tags/v1"));
    assert_eq!(subjects(window, visual), ["first"]);
    click(visual, "log-branch:HEAD");
    assert_eq!(revision(window, visual), None);
}

#[gpui::test]
fn each_filter_changes_what_the_log_reads(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    let type_in = |visual: &mut VisualTestContext, which: &str, text: &str| {
        window
            .update(visual, |log, _, cx| log.type_filter(which, text, cx))
            .unwrap();
        settle(visual);
    };

    // Text, in any case until Match case is on.
    type_in(visual, "text", "add SOURCES");
    assert_eq!(subjects(window, visual), ["Add sources"]);
    click(visual, "log-match-case");
    assert_eq!(subjects(window, visual), Vec::<String>::new());
    click(visual, "log-match-case");

    // The same text is a pattern once Regex is on.
    type_in(visual, "text", "^(first|second)$");
    assert_eq!(subjects(window, visual), Vec::<String>::new());
    click(visual, "log-regex");
    assert_eq!(subjects(window, visual), ["first"]);
    click(visual, "log-regex");

    // A hash finds its commit.
    let first = git(dir.path(), &["rev-parse", "HEAD~1"]);
    type_in(visual, "text", &first[..10]);
    assert_eq!(subjects(window, visual), ["first"]);
    type_in(visual, "text", "");
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);

    // User, on the branch that has two.
    click(visual, "log-branch:feature/x");
    type_in(visual, "user", "bob");
    assert_eq!(subjects(window, visual), ["Feature work"]);
    type_in(visual, "user", "");
    click(visual, "log-branch:HEAD");

    // Paths, several with commas between.
    type_in(visual, "paths", "src");
    assert_eq!(subjects(window, visual), ["Add sources"]);
    type_in(visual, "paths", "docs, README.md");
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);
    type_in(visual, "paths", "");

    // Date: the repository was made just now, so a day keeps all of it.
    window
        .update(visual, |log, _, cx| log.choose_date(DateRange::Day, cx))
        .unwrap();
    settle(visual);
    let since = window
        .update(visual, |log, _, cx| {
            log.history().read(cx).query().unwrap().since.clone()
        })
        .unwrap();
    assert_eq!(since.as_deref(), Some("24 hours ago"));
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);
}

#[gpui::test]
fn the_date_menu_lists_its_ranges_and_picking_one_filters(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    click(visual, "log-date");
    window
        .update(visual, |log, _, cx| {
            assert!(log.date_menu_open());
            log.pick_date_in_menu("week", cx);
        })
        .unwrap();
    settle(visual);
    window
        .update(visual, |log, _, cx| {
            assert!(!log.date_menu_open());
            let query = log.history().read(cx).query().unwrap().clone();
            assert_eq!(query.since.as_deref(), Some("7 days ago"));
        })
        .unwrap();
}

#[gpui::test]
fn with_no_commit_selected_both_halves_say_so_and_a_commit_fills_them(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    assert!(visual.debug_bounds("commit-files-empty").is_some());
    assert!(visual.debug_bounds("commit-details-empty").is_some());

    let head = git(dir.path(), &["rev-parse", "HEAD"]);
    click(visual, &format!("log-row:{head}"));
    assert!(visual.debug_bounds("commit-files-empty").is_none());
    assert!(visual.debug_bounds("commit-details-empty").is_none());
    window
        .update(visual, |log, _, cx| {
            let pane = log.commit_pane().read(cx);
            // Folders first, each with how many files it holds; the
            // repository's folder above them counts them all.
            assert_eq!(pane.total().as_deref(), Some("3 files"));
            assert_eq!(
                pane.listed(),
                ["src/ 2 files", "src/a.rs", "src/b.rs", "README.md"]
            );
            let details = pane.details_read().unwrap();
            assert_eq!(details.sha, head);
            assert_eq!(details.subject, "Add sources");
            assert_eq!(details.body, "The body line.");
            assert_eq!(details.author, "Ada");
            assert_eq!(details.author_email, "ada@example.com");
            assert_eq!(
                details.branches,
                Some(vec![
                    "HEAD".to_owned(),
                    "main".to_owned(),
                    "origin/main".to_owned()
                ])
            );
        })
        .unwrap();
    assert!(visual.debug_bounds("commit-files-root").is_some());
    assert!(visual.debug_bounds("commit-file:src/a.rs").is_some());

    // A folder folds, keeping its count.
    click(visual, "commit-folder:src");
    window
        .update(visual, |log, _, cx| {
            assert_eq!(
                log.commit_pane().read(cx).listed(),
                ["src/ 2 files", "README.md"]
            );
        })
        .unwrap();

    // Another branch's log has that commit no more: the halves empty again.
    click(visual, "log-branch:feature/x");
    assert!(visual.debug_bounds("commit-files-empty").is_some());
    assert!(visual.debug_bounds("commit-details-empty").is_some());
}

#[gpui::test]
fn clicking_a_file_asks_for_the_commits_diff_at_that_file(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    let asked = Rc::new(RefCell::new(Vec::new()));
    let _events = window
        .update(visual, |_, _, cx| {
            let asked = asked.clone();
            let log = cx.entity();
            cx.subscribe(&log, move |_, _, event: &OpenCommitFile, _| {
                asked.borrow_mut().push(event.clone())
            })
        })
        .unwrap();
    let head = git(dir.path(), &["rev-parse", "HEAD"]);
    click(visual, &format!("log-row:{head}"));
    assert!(asked.borrow().is_empty());

    click(visual, "commit-file:src/b.rs");
    assert_eq!(
        *asked.borrow(),
        [OpenCommitFile {
            cwd: dir.path().to_string_lossy().into_owned(),
            short_sha: git(dir.path(), &["rev-parse", "--short", "HEAD"]),
            sha: head,
            subject: "Add sources".into(),
            path: "src/b.rs".into(),
        }]
    );
}

#[gpui::test]
fn scrolling_near_the_end_reads_the_next_page_and_joins_its_graph(cx: &mut TestAppContext) {
    let total = LOG_PAGE * 2 + 50;
    let dir = long_repo(total);
    let (window, mut visual) = open(cx, dir.path());
    let visual = &mut visual;
    let read = |visual: &mut VisualTestContext| {
        window
            .update(visual, |log, _, cx| {
                let history = log.history().read(cx);
                (history.subjects().len(), history.more())
            })
            .unwrap()
    };
    // The first page only, however long the history is.
    assert_eq!(read(visual), (LOG_PAGE, true));

    let scroll_to = |visual: &mut VisualTestContext, ix: usize| {
        window
            .update(visual, |log, _, cx| {
                log.history().read(cx).scroll_to(ix);
                cx.notify();
            })
            .unwrap();
        settle(visual);
        settle(visual);
    };
    scroll_to(visual, LOG_PAGE - 1);
    assert_eq!(read(visual), (LOG_PAGE * 2, true));
    scroll_to(visual, LOG_PAGE * 2 - 1);
    assert_eq!(read(visual), (total, false));
    // Nothing is left to read.
    scroll_to(visual, total - 1);
    assert_eq!(read(visual), (total, false));

    window
        .update(visual, |log, _, cx| {
            let history = log.history().read(cx);
            let subjects = history.subjects();
            assert_eq!(subjects[0], format!("commit {total}"));
            assert_eq!(subjects[total - 1], "commit 1");
            // Three pages draw the graph one read of it all would.
            assert_eq!(history.lanes(), git_graph::layout(&history.graph_commits()));
        })
        .unwrap();
}

#[gpui::test]
fn a_closed_log_reads_nothing_and_catches_up_when_opened(cx: &mut TestAppContext) {
    let dir = repo();
    let (window, mut visual, git_state) = open_with_git(cx, dir.path());
    let visual = &mut visual;
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);

    window
        .update(visual, |log, _, cx| log.set_open(false, cx))
        .unwrap();
    write(dir.path(), "README.md", "three\n");
    git(dir.path(), &["commit", "--quiet", "-am", "Third"]);
    git(dir.path(), &["branch", "later"]);
    git_state.update(visual, |git, cx| git.changed(cx));
    settle(visual);
    assert_eq!(subjects(window, visual), ["Add sources", "first"]);
    assert!(visual.debug_bounds("log-branch:later").is_none());

    window
        .update(visual, |log, _, cx| log.set_open(true, cx))
        .unwrap();
    settle(visual);
    assert_eq!(subjects(window, visual), ["Third", "Add sources", "first"]);
    assert!(visual.debug_bounds("log-branch:later").is_some());
}

#[gpui::test]
fn a_change_in_the_repository_shows_without_losing_the_rows_read(cx: &mut TestAppContext) {
    let total = LOG_PAGE + 30;
    let dir = long_repo(total);
    let (window, mut visual, git_state) = open_with_git(cx, dir.path());
    let visual = &mut visual;
    window
        .update(visual, |log, _, cx| {
            log.history().read(cx).scroll_to(LOG_PAGE - 1);
            cx.notify();
        })
        .unwrap();
    settle(visual);
    settle(visual);
    assert_eq!(subjects(window, visual).len(), total);

    // Nothing new: the rows of both pages stay.
    git_state.update(visual, |git, cx| git.changed(cx));
    settle(visual);
    assert_eq!(subjects(window, visual).len(), total);

    // A new commit comes in on top of them.
    git(
        dir.path(),
        &["commit", "--quiet", "--allow-empty", "-m", "newest"],
    );
    git_state.update(visual, |git, cx| git.changed(cx));
    settle(visual);
    // As many rows as were read are read again, which leaves the oldest
    // for the next page; the list is at its end, so it reads that one too.
    settle(visual);
    let read = subjects(window, visual);
    assert_eq!(read.len(), total + 1);
    assert_eq!(read[0], "newest");
    assert_eq!(read[1], format!("commit {total}"));
    assert_eq!(read[total], "commit 1");
}

//! The Log's right column: the files a commit changed as a folder tree
//! with file counts, and below it the commit's message, hash, author, date
//! and the branches that contain it.
use super::OpenCommitFile;
use crate::{
    change_tree::{Node, TreeRow, basename},
    diff_view::diff_counts,
    file_icons::file_type_icon,
    git_status::status_color,
    right_panel::RED_400,
    theme::*,
};
use gpui::{
    AnyElement, Context, FontWeight, Role, SharedString, UniformListScrollHandle, Window, div,
    prelude::*, px, rgb, uniform_list,
};
use socode_core::scm::{self, ChangedFile, CommitDetails, HistoryCommit};
use std::{collections::HashSet, path::PathBuf};

const ROW: f32 = 22.;

/// What the column knows of a commit's files.
enum Files {
    Loading,
    Listed,
    Failed(String),
}

/// The selected commit and what has been read of it.
struct Shown {
    commit: HistoryCommit,
    files: Vec<ChangedFile>,
    state: Files,
    /// `None` until Git answers; the list's row fills in until then.
    details: Option<Result<CommitDetails, String>>,
}

pub(crate) struct CommitPane {
    cwd: String,
    shown: Option<Shown>,
    request: u64,
    rows: Vec<TreeRow>,
    collapsed: HashSet<String>,
    /// The file whose diff was opened last.
    opened: Option<String>,
    scroll: UniformListScrollHandle,
}
impl gpui::EventEmitter<OpenCommitFile> for CommitPane {}

impl CommitPane {
    pub(crate) fn new() -> Self {
        Self {
            cwd: String::new(),
            shown: None,
            request: 0,
            rows: Vec::new(),
            collapsed: HashSet::new(),
            opened: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Shows `commit` of the repository at `cwd`, or the empty column.
    pub(crate) fn show(
        &mut self,
        cwd: &str,
        commit: Option<HistoryCommit>,
        cx: &mut Context<Self>,
    ) {
        let same = self.cwd == cwd
            && self.shown.as_ref().map(|shown| &shown.commit.sha)
                == commit.as_ref().map(|commit| &commit.sha);
        if same {
            return;
        }
        self.request += 1;
        self.cwd = cwd.to_owned();
        self.rows.clear();
        self.collapsed.clear();
        self.opened = None;
        self.shown = commit.map(|commit| Shown {
            commit,
            files: Vec::new(),
            state: Files::Loading,
            details: None,
        });
        cx.notify();
        let Some(sha) = self.shown.as_ref().map(|shown| shown.commit.sha.clone()) else {
            return;
        };
        let request = self.request;
        let path = PathBuf::from(cwd);
        let files = cx.background_executor().spawn({
            let (path, sha) = (path.clone(), sha.clone());
            async move { scm::commit_files(&path, &sha) }
        });
        cx.spawn(async move |this, cx| {
            let files = files.await;
            let _ = this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                let Some(shown) = &mut this.shown else {
                    return;
                };
                match files {
                    Ok(files) => {
                        shown.files = files;
                        shown.state = Files::Listed;
                    }
                    Err(error) => shown.state = Files::Failed(error),
                }
                this.build_rows();
                cx.notify();
            });
        })
        .detach();
        let details = cx
            .background_executor()
            .spawn(async move { scm::commit_details(&path, &sha) });
        cx.spawn(async move |this, cx| {
            let details = details.await;
            let _ = this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                if let Some(shown) = &mut this.shown {
                    shown.details = Some(details);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn build_rows(&mut self) {
        self.rows.clear();
        let Some(shown) = &self.shown else {
            return;
        };
        let mut root = Node::default();
        for (ix, file) in shown.files.iter().enumerate() {
            let parts: Vec<&str> = file.relative.split('/').collect();
            root.insert(&parts, ix);
        }
        root.flatten(
            &shown.files,
            "commit",
            "",
            0,
            &self.collapsed,
            &mut self.rows,
        );
    }

    fn toggle_fold(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        self.build_rows();
        cx.notify();
    }

    fn open_file(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let Some(file) = shown.files.get(ix) else {
            return;
        };
        self.opened = Some(file.relative.clone());
        cx.emit(OpenCommitFile {
            cwd: self.cwd.clone(),
            sha: shown.commit.sha.clone(),
            short_sha: shown.commit.short_sha.clone(),
            subject: shown.commit.subject.clone(),
            path: file.relative.clone(),
        });
        cx.notify();
    }

    fn row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let base = div()
            .id(("commit-file-row", ix))
            .role(Role::Button)
            .h(px(ROW))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .pr_2()
            .text_size(px(12.));
        let (Some(row), Some(shown)) = (self.rows.get(ix), &self.shown) else {
            return base.into_any_element();
        };
        match row.clone() {
            TreeRow::Dir {
                key,
                name,
                depth,
                files,
                open,
            } => {
                let selector = name.clone();
                base.pl(px(8. + depth as f32 * 14.))
                    .debug_selector(move || format!("commit-folder:{selector}"))
                    .aria_label(SharedString::from(name.clone()))
                    .aria_expanded(open)
                    .text_color(content(0.8))
                    .hover(|s| s.bg(content(0.05)))
                    .child(
                        icon(
                            if open {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            11.,
                        )
                        .text_color(content(0.45)),
                    )
                    .child(file_type_icon(&name, true, open, 14.))
                    .child(div().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .text_color(content(0.4))
                            .child(file_count(files.len())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(key.clone(), cx)))
                    .into_any_element()
            }
            TreeRow::File { ix: file, depth } => {
                let Some(changed) = shown.files.get(file) else {
                    return base.into_any_element();
                };
                let name = basename(&changed.relative).to_owned();
                let opened = self.opened.as_ref() == Some(&changed.relative);
                let selector = changed.relative.clone();
                base.pl(px(8. + 17. + depth as f32 * 14.))
                    .debug_selector(move || format!("commit-file:{selector}"))
                    .aria_label(SharedString::from(changed.relative.clone()))
                    .aria_selected(opened)
                    .text_color(content(if opened { 1. } else { 0.8 }))
                    .when(opened, |d| d.bg(content(0.1)))
                    .when(!opened, |d| d.hover(|s| s.bg(content(0.06))))
                    .child(file_type_icon(&name, false, false, 14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when_some(status_color(&changed.status), |d, tint| d.text_color(tint))
                            .child(name),
                    )
                    .child(diff_counts(
                        changed.additions.max(0) as u32,
                        changed.deletions.max(0) as u32,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_file(file, cx)))
                    .into_any_element()
            }
        }
    }

    /// The upper half: the commit's files under the repository's folder.
    fn files(&self, cx: &mut Context<Self>) -> AnyElement {
        let column = div()
            .id("commit-files")
            .debug_selector(|| "commit-files".into())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col();
        let Some(shown) = &self.shown else {
            return column
                .child(placeholder(
                    "commit-files-empty",
                    "Select commit to view changes",
                ))
                .into_any_element();
        };
        let folder = basename(self.cwd.trim_end_matches('/')).to_owned();
        let count = match shown.state {
            Files::Listed => Some(file_count(shown.files.len())),
            _ => None,
        };
        let entity = cx.entity();
        let rows = self.rows.len();
        column
            .child(
                div()
                    .id("commit-files-root")
                    .debug_selector(|| "commit-files-root".into())
                    .flex_shrink_0()
                    .h(px(ROW + 2.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(content(0.8))
                    .child(file_type_icon(&folder, true, true, 14.))
                    .child(div().min_w_0().truncate().child(folder))
                    .children(count.map(|count| {
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .text_color(content(0.4))
                            .child(count)
                    })),
            )
            .map(|column| match &shown.state {
                Files::Loading => column.child(note("Loading changes…")),
                Files::Failed(error) => column.child(
                    div()
                        .id("commit-files-error")
                        .role(Role::Alert)
                        .px_3()
                        .py_1()
                        .text_size(px(11.))
                        .text_color(rgb(RED_400))
                        .child(error.clone()),
                ),
                Files::Listed if rows == 0 => column.child(note("No changed files")),
                Files::Listed => column.child(
                    uniform_list("commit-file-rows", rows, move |range, _, cx| {
                        entity.update(cx, |this, cx| {
                            range.map(|ix| this.row(ix, cx)).collect::<Vec<_>>()
                        })
                    })
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0(),
                ),
            })
            .into_any_element()
    }

    /// The lower half: the commit in full.
    fn details(&self) -> AnyElement {
        let column = div()
            .id("commit-details")
            .debug_selector(|| "commit-details".into())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .border_t_1()
            .border_color(content(0.08))
            .flex()
            .flex_col();
        let Some(shown) = &self.shown else {
            return column
                .child(placeholder("commit-details-empty", "Commit details"))
                .into_any_element();
        };
        let commit = &shown.commit;
        let details = shown.details.as_ref().and_then(|d| d.as_ref().ok());
        let failed = shown.details.as_ref().and_then(|d| d.as_ref().err());
        let subject = if commit.subject.is_empty() {
            commit.short_sha.clone()
        } else {
            commit.subject.clone()
        };
        let body = details.map(|d| d.body.clone()).unwrap_or_default();
        let author = match commit.author_email.is_empty() {
            true => commit.author.clone(),
            false => format!("{} <{}>", commit.author, commit.author_email),
        };
        let branches: Option<String> = details.map(|d| match &d.branches {
            None => "Branches could not be read in time".to_owned(),
            Some(names) if names.is_empty() => "In no branch".to_owned(),
            Some(names) => format!(
                "In {}: {}",
                match names.len() {
                    1 => "1 branch".to_owned(),
                    n => format!("{n} branches"),
                },
                names.join(", ")
            ),
        });
        column
            .child(
                div()
                    .id("commit-details-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(content(0.85))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(content(1.))
                            .child(subject),
                    )
                    .when(!body.is_empty(), |d| {
                        d.child(div().flex().flex_col().children(body.lines().map(|line| {
                            // An empty line keeps its height.
                            div().min_h(px(16.)).child(line.to_owned())
                        })))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(px(6.))
                            .text_size(px(11.))
                            .text_color(content(0.55))
                            .child(
                                div()
                                    .font_family(crate::fonts::mono())
                                    .text_color(content(0.7))
                                    .child(commit.short_sha.clone()),
                            )
                            .child(author)
                            .children(full_date(commit.timestamp)),
                    )
                    .children(branches.map(|text| {
                        div()
                            .text_size(px(11.))
                            .text_color(content(0.55))
                            .child(text)
                    }))
                    .children(failed.map(|error| {
                        div()
                            .id("commit-details-error")
                            .role(Role::Alert)
                            .text_size(px(11.))
                            .text_color(rgb(RED_400))
                            .child(error.clone())
                    })),
            )
            .into_any_element()
    }
}

fn file_count(count: usize) -> String {
    match count {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

/// The centred line of a half with no commit to show.
fn placeholder(id: &'static str, text: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .px_3()
        .text_size(px(12.))
        .text_color(content(0.4))
        .child(text)
}

fn note(text: &'static str) -> impl IntoElement {
    div()
        .px_3()
        .py_1()
        .text_size(px(11.))
        .text_color(content(0.45))
        .child(text)
}

/// "Dec 29, 2026 at 14:02", in the local time zone.
fn full_date(timestamp: i64) -> Option<String> {
    use chrono::{Local, TimeZone};
    let date = Local.timestamp_opt(timestamp, 0).single()?;
    Some(date.format("%b %-d, %Y at %H:%M").to_string())
}

impl Render for CommitPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.files(cx))
            .child(self.details())
    }
}

#[cfg(test)]
impl CommitPane {
    pub(crate) fn listed(&self) -> Vec<String> {
        let Some(shown) = &self.shown else {
            return Vec::new();
        };
        self.rows
            .iter()
            .map(|row| match row {
                TreeRow::Dir { name, files, .. } => format!("{name}/ {}", file_count(files.len())),
                TreeRow::File { ix, .. } => shown.files[*ix].relative.clone(),
            })
            .collect()
    }
    pub(crate) fn details_read(&self) -> Option<&CommitDetails> {
        self.shown.as_ref()?.details.as_ref()?.as_ref().ok()
    }
    /// The count beside the repository's folder, once the files are listed.
    pub(crate) fn total(&self) -> Option<String> {
        let shown = self.shown.as_ref()?;
        matches!(shown.state, Files::Listed).then(|| file_count(shown.files.len()))
    }
}

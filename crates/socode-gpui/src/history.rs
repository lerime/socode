//! GitHistoryGraph.tsx's standalone History tab: its toolbar, search and
//! 44px rows with the swimlane graph painted per row. The Git tool window's
//! Log is the same list with one-line rows, read a page at a time.
use crate::{
    git_graph::{self, GraphCommit, NodeKind, Row, RowGraph, SWIMLANE_WIDTH},
    git_status::{GitChanged, ProjectGit},
    input::{self, Input},
    right_panel::*,
    theme::*,
};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyBinding, Role,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, actions, canvas,
    div, fill, point, prelude::*, px, rgb, size, uniform_list,
};
use socode_core::scm::{self, HistoryCommit, LogQuery};
use std::{collections::HashMap, path::PathBuf};

const ROW: f32 = 44.;
/// The Log's one-line rows.
const LOG_ROW: f32 = 24.;
/// How many commits the Log reads at a time.
pub(crate) const LOG_PAGE: usize = 200;
/// The Log reads its next page once this many rows are left below the ones
/// on screen.
const LOG_AHEAD: usize = 40;
/// How many branch and tag labels a Log row shows.
const LOG_LABELS: usize = 3;
actions!(history, [CloseSearch]);

pub(crate) fn bind(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseSearch,
        Some("HistorySearch"),
    )]);
}

pub(crate) enum HistoryEvent {
    OpenCommit {
        cwd: String,
        sha: String,
        short_sha: String,
        subject: String,
    },
}
impl gpui::EventEmitter<HistoryEvent> for History {}

struct Item {
    commit: HistoryCommit,
    row: Row,
    graph: RowGraph,
}

/// The Log's state: what it reads and how far it has read.
#[derive(Default)]
struct Paged {
    query: LogQuery,
    /// Where the next page starts.
    next: usize,
    more: bool,
    /// A page after the first is being read.
    fetching: bool,
    /// The lanes left open by the rows read so far.
    layout: git_graph::Layout,
    /// The author and date columns are left out.
    narrow: bool,
}

pub(crate) struct History {
    git: Entity<ProjectGit>,
    cwd: String,
    enabled: bool,
    /// Set for the Git tool window's Log, unset for the History tab.
    paged: Option<Paged>,
    items: Vec<Item>,
    /// historyByCwd: a revisit opens on the last read.
    cache: HashMap<String, Vec<HistoryCommit>>,
    request: u64,
    loading: bool,
    error: Option<String>,
    search_open: bool,
    search: Entity<Input>,
    query: String,
    visible: Vec<usize>,
    selected: Option<String>,
    hovered: Option<usize>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl History {
    pub(crate) fn new(git: Entity<ProjectGit>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = Input::field("Search commits", "Search history…", content(0.35), cx);
            input.set_font_size(12.);
            input
        });
        let subscriptions = vec![
            cx.subscribe(&search, |this, search, _: &input::Changed, cx| {
                this.query = search.read(cx).content.to_string();
                this.filter();
                cx.notify();
            }),
            cx.subscribe(&git, |this, _, _: &GitChanged, cx| this.git_changed(cx)),
        ];
        Self {
            git,
            cwd: String::new(),
            enabled: false,
            paged: None,
            items: Vec::new(),
            cache: HashMap::new(),
            request: 0,
            loading: false,
            error: None,
            search_open: false,
            search,
            query: String::new(),
            visible: Vec::new(),
            selected: None,
            hovered: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }
    /// The Git tool window's Log: one-line rows with no toolbar, read a
    /// page at a time as the list is scrolled.
    pub(crate) fn log(
        git: Entity<ProjectGit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(git, window, cx);
        this.paged = Some(Paged::default());
        this
    }
    /// What the Log reads; a new query starts again from its first page.
    pub(crate) fn set_query(&mut self, query: LogQuery, cx: &mut Context<Self>) {
        self.sync_project(cx);
        let Some(paged) = &mut self.paged else {
            return;
        };
        if paged.query == query {
            return;
        }
        *paged = Paged {
            query,
            narrow: paged.narrow,
            ..Paged::default()
        };
        self.items.clear();
        self.selected = None;
        self.filter();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load(cx);
        cx.notify();
    }
    pub(crate) fn query(&self) -> Option<&LogQuery> {
        self.paged.as_ref().map(|paged| &paged.query)
    }
    /// A tall, narrow Log keeps only the graph and the subjects.
    pub(crate) fn set_narrow(&mut self, narrow: bool, cx: &mut Context<Self>) {
        if let Some(paged) = &mut self.paged
            && paged.narrow != narrow
        {
            paged.narrow = narrow;
            cx.notify();
        }
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }
    pub(crate) fn loading(&self) -> bool {
        self.loading
    }
    /// The commit the Log has selected, if it is among the rows read.
    pub(crate) fn selected_commit(&self) -> Option<&HistoryCommit> {
        let sha = self.selected.as_deref()?;
        self.items
            .iter()
            .map(|item| &item.commit)
            .find(|commit| commit.sha == sha)
    }
    fn row_height(&self) -> f32 {
        if self.paged.is_some() { LOG_ROW } else { ROW }
    }
    pub(crate) fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let was = self.enabled;
        self.enabled = enabled;
        if enabled && !was {
            self.sync_project(cx);
            self.load(cx);
        }
    }
    /// The window came back into focus.
    pub(crate) fn resume(&mut self, cx: &mut Context<Self>) {
        if self.enabled {
            self.load(cx);
        }
    }
    fn git_changed(&mut self, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        self.sync_project(cx);
        self.load(cx);
    }
    /// A new checkout clears the search and opens on its cached history.
    fn sync_project(&mut self, cx: &mut Context<Self>) -> bool {
        let root = self.git.read(cx).root.clone();
        if root == self.cwd {
            return false;
        }
        self.cwd = root;
        self.request += 1;
        self.loading = false;
        self.error = None;
        self.search_open = false;
        self.query.clear();
        self.search
            .update(cx, |s, cx| s.set_text(String::new(), cx));
        // Another checkout's branches and files mean nothing here.
        if let Some(paged) = &mut self.paged {
            *paged = Paged {
                narrow: paged.narrow,
                ..Paged::default()
            };
            self.selected = None;
        }
        let cached = self.cache.get(&self.cwd).cloned().unwrap_or_default();
        self.set_commits(cached);
        cx.notify();
        true
    }
    fn available(&self) -> bool {
        !self.cwd.is_empty() && self.cwd != "~"
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if !self.enabled || !self.available() {
            return;
        }
        self.request += 1;
        let request = self.request;
        self.loading = true;
        self.error = None;
        let cwd = self.cwd.clone();
        let path = PathBuf::from(&cwd);
        // The Log reads again as far as it had read, so a refresh does not
        // take away the rows on screen.
        let paged = self.paged.as_ref().map(|paged| {
            (
                paged.query.clone(),
                self.items.len().clamp(LOG_PAGE, scm::LOG_PAGE_MAX),
            )
        });
        let work = cx.background_executor().spawn(async move {
            match paged {
                Some((query, limit)) => scm::log_page(&path, &query, 0, limit)
                    .map(|page| (page.commits, page.next, page.more, Some(limit))),
                None => scm::history(&path, Some(200)).map(|h| (h.commits, 0, false, None)),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                this.loading = false;
                // This read started after any next page was asked for, so
                // that page's answer is dropped: it may be asked for again.
                if let Some(paged) = &mut this.paged {
                    paged.fetching = false;
                }
                match result {
                    Ok((commits, next, more, limit)) => {
                        let starts_alike =
                            this.items.iter().zip(&commits).all(|(a, b)| &a.commit == b);
                        // The Log's rows read past the most one page may
                        // hold stay while the rows before them are as they
                        // were.
                        let same = starts_alike
                            && (this.items.len() == commits.len()
                                || limit.is_some_and(|limit| {
                                    this.items.len() > commits.len() && commits.len() == limit
                                }));
                        if !same {
                            if this.paged.is_none() {
                                this.cache.insert(cwd, commits.clone());
                            }
                            this.set_commits(commits);
                            if let Some(paged) = &mut this.paged {
                                paged.next = next;
                                paged.more = more;
                            }
                        }
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    /// Reads the Log's next page and adds its rows below the ones read.
    fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some(paged) = &mut self.paged else {
            return;
        };
        if !paged.more || paged.fetching || self.loading {
            return;
        }
        paged.fetching = true;
        let (query, skip) = (paged.query.clone(), paged.next);
        let request = self.request;
        let path = PathBuf::from(&self.cwd);
        let work = cx
            .background_executor()
            .spawn(async move { scm::log_page(&path, &query, skip, LOG_PAGE) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                // A newer read started the Log again from its first page.
                if this.request != request {
                    return;
                }
                let Some(paged) = &mut this.paged else {
                    return;
                };
                paged.fetching = false;
                match result {
                    Ok(page) => {
                        paged.next = page.next;
                        paged.more = page.more;
                        let rows = items(&mut paged.layout, page.commits, LOG_ROW);
                        this.items.extend(rows);
                        this.filter();
                    }
                    Err(error) => {
                        paged.more = false;
                        this.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn set_commits(&mut self, commits: Vec<HistoryCommit>) {
        let mut layout = git_graph::Layout::default();
        self.items = items(&mut layout, commits, self.row_height());
        if let Some(paged) = &mut self.paged {
            paged.layout = layout;
            paged.fetching = false;
        }
        self.filter();
    }
    fn filter(&mut self) {
        let needle = self.query.trim().to_lowercase();
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                needle.is_empty() || {
                    let c = &item.commit;
                    [&c.subject, &c.author, &c.sha]
                        .into_iter()
                        .chain(c.refs.iter().map(|r| &r.name))
                        .any(|v| v.to_lowercase().contains(&needle))
                }
            })
            .map(|(ix, _)| ix)
            .collect();
        self.hovered = None;
    }
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        let focus = self.search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.query.clear();
        self.search
            .update(cx, |s, cx| s.set_text(String::new(), cx));
        self.filter();
        window.focus(&self.focus, cx);
        cx.notify();
    }
    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        let commit = &self.items[ix].commit;
        self.selected = Some(commit.sha.clone());
        cx.emit(HistoryEvent::OpenCommit {
            cwd: self.cwd.clone(),
            sha: commit.sha.clone(),
            short_sha: commit.short_sha.clone(),
            subject: commit.subject.clone(),
        });
        cx.notify();
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let head = self.items.iter().find(|i| i.commit.head);
        let branch = head.and_then(|h| {
            h.commit
                .refs
                .iter()
                .find(|r| r.kind == "local")
                .map(|r| r.name.clone())
        });
        let label: SharedString = branch
            .clone()
            .or_else(|| head.map(|h| h.commit.short_sha.clone()))
            .unwrap_or_else(|| "History".into())
            .into();
        let can_refresh = self.available() && !self.loading;
        div()
            .flex_shrink_0()
            .child(pane_header("history-toolbar", "History").map(|d| {
                if self.search_open {
                    d.key_context("HistorySearch")
                        .on_action(cx.listener(|this, _: &CloseSearch, window, cx| {
                            this.close_search(window, cx)
                        }))
                        .child(icon("search", 14.).text_color(content(0.45)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(content(1.))
                                .child(self.search.clone()),
                        )
                        .child(
                            header_action(
                                "history-close-search",
                                "Close history search",
                                "x",
                                12.,
                                true,
                                false,
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.close_search(window, cx)),
                            ),
                        )
                } else {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(icon("git-branch-hi", 14.).text_color(content(0.45)))
                            .child(div().min_w_0().truncate().child(label)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(
                                header_action(
                                    "history-search",
                                    "Search history",
                                    "search",
                                    14.,
                                    true,
                                    false,
                                )
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.open_search(window, cx)),
                                ),
                            )
                            .child(
                                header_action(
                                    "history-refresh",
                                    "Refresh history",
                                    "refresh-cw",
                                    14.,
                                    can_refresh,
                                    self.loading,
                                )
                                .when(can_refresh, |d| {
                                    d.on_click(cx.listener(|this, _, _, cx| this.load(cx)))
                                }),
                            ),
                    )
                }
            }))
            .when_some(self.error.clone(), |d, error| {
                d.child(
                    div()
                        .id("history-error")
                        .role(Role::Alert)
                        .border_b_1()
                        .border_color(stroke())
                        .px_3()
                        .py_2()
                        .text_size(px(11.))
                        .text_color(rgb(RED_400))
                        .child(error),
                )
            })
    }

    /// What went wrong reading the Log, which has no toolbar to show it.
    fn log_error(&self) -> Option<impl IntoElement + use<>> {
        let error = self.error.clone()?;
        Some(
            div()
                .id("history-error")
                .role(Role::Alert)
                .flex_shrink_0()
                .border_b_1()
                .border_color(stroke())
                .px_3()
                .py_2()
                .text_size(px(11.))
                .text_color(rgb(RED_400))
                .child(error),
        )
    }

    /// A Log row: the graph, the subject with its branch and tag labels,
    /// the author and the date on one line.
    fn log_row(&self, ix: usize, paged: &Paged, cx: &mut Context<Self>) -> gpui::AnyElement {
        let item = &self.items[ix];
        let commit = &item.commit;
        let active = self.selected.as_deref() == Some(commit.sha.as_str());
        let hovered = self.hovered == Some(ix);
        // Commits a filter left out break the lines between the rest.
        let filtered = paged.query.filtered();
        let head = item.row.kind == NodeKind::Head;
        let graph = item.graph.clone();
        let width = if filtered {
            SWIMLANE_WIDTH * 2.
        } else {
            graph.width
        };
        let labels = &item.row.refs;
        let more = labels.len().saturating_sub(LOG_LABELS);
        let title: SharedString = format!("{} {}", commit.short_sha, commit.subject).into();
        let selector = commit.sha.clone();
        div()
            .id(("history-row", ix))
            .debug_selector(move || format!("log-row:{selector}"))
            .role(Role::Button)
            .aria_label(title)
            .aria_selected(active)
            .h(px(LOG_ROW))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .pl_1()
            .pr_3()
            .gap_2()
            .text_size(px(12.))
            .text_color(content(if active { 1. } else { 0.85 }))
            .when(active, |d| d.bg(selection()))
            .when(!active, |d| d.hover(|s| s.bg(content(0.05))))
            .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                let next = if *hovering {
                    Some(ix)
                } else if this.hovered == Some(ix) {
                    None
                } else {
                    this.hovered
                };
                if next != this.hovered {
                    this.hovered = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.select(ix, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        paint_graph(&graph, bounds, filtered, head, active, hovered, window)
                    },
                )
                .w(px(width))
                .h(px(LOG_ROW))
                .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(head, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(if commit.subject.is_empty() {
                                commit.short_sha.clone()
                            } else {
                                commit.subject.clone()
                            }),
                    )
                    .children(labels.iter().take(LOG_LABELS).map(ref_pill))
                    .when(more > 0, |d| {
                        d.child(
                            div()
                                .ml_1()
                                .flex_shrink_0()
                                .text_size(px(10.))
                                .text_color(content(0.45))
                                .child(format!("+{more}")),
                        )
                    }),
            )
            .when(!paged.narrow, |d| {
                d.child(
                    div()
                        .w(px(132.))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(content(0.55))
                        .child(commit.author.clone()),
                )
                .child(
                    div()
                        .w(px(108.))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(content(0.45))
                        .children(log_date(commit.timestamp)),
                )
            })
            .into_any_element()
    }

    fn row(&self, ix: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some(paged) = &self.paged {
            return self.log_row(ix, paged, cx);
        }
        let item = &self.items[ix];
        let commit = &item.commit;
        let active = self.selected.as_deref() == Some(commit.sha.as_str());
        let hovered = self.hovered == Some(ix);
        let filtered = !self.query.trim().is_empty();
        let head = item.row.kind == NodeKind::Head;
        let badge = item
            .row
            .refs
            .iter()
            .find(|r| r.color.is_some())
            .or(item.row.refs.first())
            .cloned();
        let date = short_date(commit.timestamp);
        let graph = item.graph.clone();
        let width = if filtered {
            SWIMLANE_WIDTH * 2.
        } else {
            graph.width
        };
        let title: SharedString = {
            let mut t = format!("{} {}", commit.short_sha, commit.subject);
            if !commit.author.is_empty() {
                t.push_str(&format!(" — {}", commit.author));
            }
            t.into()
        };
        div()
            .id(("history-row", ix))
            .role(Role::Button)
            .aria_label(title)
            .aria_selected(active)
            .h(px(ROW))
            .w_full()
            .min_w_0()
            .flex()
            .items_stretch()
            .pl_1()
            .pr_3()
            .text_color(content(1.))
            .when(active, |d| d.bg(selection()))
            .when(!active, |d| d.hover(|s| s.bg(content(0.05))))
            .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                let next = if *hovering {
                    Some(ix)
                } else if this.hovered == Some(ix) {
                    None
                } else {
                    this.hovered
                };
                if next != this.hovered {
                    this.hovered = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.select(ix, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        paint_graph(&graph, bounds, filtered, head, active, hovered, window)
                    },
                )
                .w(px(width))
                .h(px(ROW))
                .flex_shrink_0(),
            )
            .child(
                div()
                    .ml_1()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.))
                    .overflow_hidden()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .when(head, |d| d.font_weight(FontWeight::MEDIUM))
                                    .child(if commit.subject.is_empty() {
                                        commit.short_sha.clone()
                                    } else {
                                        commit.subject.clone()
                                    }),
                            )
                            .when_some(badge, |d, badge| d.child(ref_pill(&badge))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(10.))
                            .line_height(px(14.))
                            .text_color(content(0.4))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(commit.author.clone()),
                            )
                            .when_some(date, |d, date| d.child(div().flex_shrink_0().child(date)))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(crate::fonts::mono())
                                    .text_color(content(0.3))
                                    .child(commit.short_sha.clone()),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// The rows of `commits`, their lanes carried on from the rows `layout` has
/// already laid out.
fn items(layout: &mut git_graph::Layout, commits: Vec<HistoryCommit>, height: f32) -> Vec<Item> {
    let graph: Vec<GraphCommit> = commits
        .iter()
        .map(|c| GraphCommit {
            sha: c.sha.clone(),
            parents: c.parents.clone(),
            head: c.head,
            refs: c
                .refs
                .iter()
                .map(|r| (r.name.clone(), r.kind.clone()))
                .collect(),
        })
        .collect();
    let rows = layout.extend(&graph);
    commits
        .into_iter()
        .zip(rows)
        .map(|(commit, row)| {
            let graph = git_graph::row_graph(&row, height);
            Item { commit, row, graph }
        })
        .collect()
}

/// HistoryToolbar's 24px actions: 50% ink, 5% hover.
fn header_action(
    id: &'static str,
    label: &'static str,
    path: &'static str,
    side: f32,
    enabled: bool,
    spinning: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .group(id)
        .size(px(24.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled, |d| d.hover(|s| s.bg(content(0.05))))
        .child(if spinning {
            spinner(id, path, side)
        } else {
            icon(path, side)
                .text_color(content(0.5))
                .when(enabled, |i| {
                    i.group_hover(id, |s| s.text_color(content(1.)))
                })
                .into_any_element()
        })
}

fn ref_pill(r: &git_graph::GraphRef) -> impl IntoElement {
    let local = r.kind == "local";
    div()
        .ml_1()
        .h(px(14.))
        .min_w_0()
        .max_w(px(104.))
        .flex_shrink_0()
        .self_center()
        .flex()
        .items_center()
        .gap(px(2.))
        .px(px(6.))
        .rounded_full()
        .text_size(px(10.))
        .line_height(px(10.))
        .map(|d| match r.color {
            Some(color) => d.bg(rgb(color)).text_color(rgb(BACKGROUND_BASE)),
            None => d.bg(content(0.1)).text_color(content(0.55)),
        })
        .when(local, |d| {
            d.child(icon("git-branch-2", 10.).text_color(match r.color {
                Some(_) => rgb(BACKGROUND_BASE).into(),
                None => content(0.55),
            }))
        })
        .child(div().min_w_0().truncate().child(r.name.clone()))
}

/// `Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" })` in
/// an English locale.
fn short_date(timestamp: i64) -> Option<String> {
    use chrono::{Datelike, Local, TimeZone};
    let date = Local.timestamp_opt(timestamp, 0).single()?;
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    Some(format!("{} {}", MONTHS[date.month0() as usize], date.day()))
}

/// The Log's date column: the time for today's commits, the day and time
/// within this year, the day and year before it.
fn log_date(timestamp: i64) -> Option<String> {
    use chrono::{Datelike, Local, TimeZone};
    let date = Local.timestamp_opt(timestamp, 0).single()?;
    let now = Local::now();
    let format = if date.date_naive() == now.date_naive() {
        "Today %H:%M"
    } else if date.year() == now.year() {
        "%b %-d, %H:%M"
    } else {
        "%b %-d, %Y"
    };
    Some(date.format(format).to_string())
}

/// `color-mix(in oklab, color 70%, content)`: the detailed rows' softened ink.
fn soft(color: u32) -> Hsla {
    fn to_linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn to_srgb(c: f32) -> f32 {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    }
    fn oklab(hex: u32) -> [f32; 3] {
        let [r, g, b] = [16, 8, 0].map(|s| to_linear(((hex >> s) & 0xff) as f32 / 255.));
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        [
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ]
    }
    let (a, b) = (oklab(color), oklab(TEXT));
    let [l, x, y] = [0, 1, 2].map(|i| a[i] * 0.7 + b[i] * 0.3);
    let l_ = (l + 0.396_337_78 * x + 0.215_803_76 * y).powi(3);
    let m_ = (l - 0.105_561_346 * x - 0.063_854_17 * y).powi(3);
    let s_ = (l - 0.089_484_18 * x - 1.291_485_5 * y).powi(3);
    let rgb_ = [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
    .map(|c| (to_srgb(c).clamp(0., 1.) * 255.).round() as u32);
    rgb((rgb_[0] << 16) | (rgb_[1] << 8) | rgb_[2]).into()
}
/// `color-mix(in srgb, content N%, background-base)`.
fn over_base(alpha: f32) -> Hsla {
    let mix = |s: u32| {
        let c = ((TEXT >> s) & 0xff) as f32;
        let b = ((BACKGROUND_BASE >> s) & 0xff) as f32;
        (c * alpha + b * (1. - alpha)).round() as u32
    };
    rgb((mix(16) << 16) | (mix(8) << 8) | mix(0)).into()
}

/// The row SVG and index.css's `.git-history-item` cutouts: strokes in the
/// background colour, cleared or tinted on hover and selection.
fn paint_graph(
    graph: &RowGraph,
    bounds: Bounds<gpui::Pixels>,
    filtered: bool,
    head: bool,
    active: bool,
    hovered: bool,
    window: &mut Window,
) {
    let origin = bounds.origin;
    if !filtered {
        for path in &graph.paths {
            let color = soft(path.color).opacity(0.8);
            git_graph::stroke_path(&path.d, origin, path.stroke_width, color, window);
        }
    }
    let count = graph.circles.len();
    for (ix, circle) in graph.circles.iter().enumerate() {
        let cx = if filtered { SWIMLANE_WIDTH } else { circle.cx };
        let centre = origin + point(px(cx), px(circle.cy));
        let base: Hsla = rgb(BACKGROUND_BASE).into();
        let tint = if active {
            over_base(0.1)
        } else if hovered {
            over_base(0.05)
        } else {
            base
        };
        let stroke = match ix {
            0 if hovered => None,
            1 if active || hovered => Some(tint),
            _ => Some(base),
        };
        let fill_color = if head && ix + 1 == count {
            Some(tint)
        } else {
            circle.fill.map(soft)
        };
        let disc = |r: f32, color: Hsla, window: &mut Window| {
            window.paint_quad(
                fill(
                    Bounds::new(centre - point(px(r), px(r)), size(px(r * 2.), px(r * 2.))),
                    color,
                )
                .corner_radii(px(r)),
            );
        };
        if let Some(color) = fill_color {
            disc(circle.r, color, window);
        }
        if let Some(stroke) = stroke {
            let outer = circle.r + circle.stroke_width / 2.;
            window.paint_quad(gpui::quad(
                Bounds::new(
                    centre - point(px(outer), px(outer)),
                    size(px(outer * 2.), px(outer * 2.)),
                ),
                px(outer),
                gpui::transparent_black(),
                px(circle.stroke_width),
                stroke,
                gpui::BorderStyle::Solid,
            ));
        }
    }
}

impl Focusable for History {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for History {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty: Option<(&'static str, bool)> = if !self.available() {
            Some(("No project folder", false))
        } else if self.error.is_some() && self.items.is_empty() {
            None
        } else if self.items.is_empty() {
            let narrowed = self
                .paged
                .as_ref()
                .is_some_and(|paged| paged.query != LogQuery::default());
            Some((
                if self.loading {
                    "Loading history…"
                } else if narrowed {
                    "No matching commits"
                } else {
                    "No commits yet"
                },
                false,
            ))
        } else if self.visible.is_empty() {
            Some(("No matching commits", true))
        } else {
            None
        };
        let list_len = self.visible.len();
        let entity = cx.entity();
        div()
            .id("history")
            .role(Role::TabPanel)
            .aria_label("History")
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .map(|d| match self.paged {
                None => d.child(self.toolbar(cx)),
                Some(_) => d.children(self.log_error()),
            })
            .map(|d| match empty {
                Some((text, centred)) => d.child(
                    div()
                        .px_3()
                        .when(centred, |d| d.py_4().text_center())
                        .when(!centred, |d| d.py_2())
                        .text_size(px(12.))
                        .text_color(content(0.45))
                        .child(text),
                ),
                None if self.items.is_empty() => d,
                None => d.child(
                    uniform_list("history-rows", list_len, move |range, _, cx| {
                        entity.update(cx, |this, cx| {
                            // The Log reads on as its last rows come near.
                            if this.paged.as_ref().is_some_and(|paged| paged.more)
                                && range.end + LOG_AHEAD >= this.visible.len()
                            {
                                let log = cx.entity();
                                cx.defer(move |cx| log.update(cx, |this, cx| this.load_more(cx)));
                            }
                            range
                                .filter_map(|i| this.visible.get(i).copied())
                                .map(|ix| this.row(ix, cx))
                                .collect::<Vec<_>>()
                        })
                    })
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0(),
                ),
            })
    }
}

impl History {
    #[allow(dead_code)]
    fn reveal(&self, ix: usize) {
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
    }
}

#[cfg(test)]
impl History {
    /// The subjects of the rows read, top to bottom.
    pub(crate) fn subjects(&self) -> Vec<String> {
        (self.items.iter())
            .map(|item| item.commit.subject.clone())
            .collect()
    }
    /// There are commits after the rows read.
    pub(crate) fn more(&self) -> bool {
        self.paged.as_ref().is_some_and(|paged| paged.more)
    }
    pub(crate) fn scroll_to(&self, ix: usize) {
        self.scroll.scroll_to_item(ix, ScrollStrategy::Top);
    }
    /// The lanes of the rows read: their graph, as far as layout goes.
    pub(crate) fn lanes(&self) -> Vec<git_graph::Row> {
        self.items.iter().map(|item| item.row.clone()).collect()
    }
    /// The commits read, as the graph is given them.
    pub(crate) fn graph_commits(&self) -> Vec<GraphCommit> {
        (self.items.iter())
            .map(|item| GraphCommit {
                sha: item.commit.sha.clone(),
                parents: item.commit.parents.clone(),
                head: item.commit.head,
                refs: (item.commit.refs.iter())
                    .map(|r| (r.name.clone(), r.kind.clone()))
                    .collect(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn softened_lane_ink_mixes_toward_content() {
        let mixed = soft(0xFFB000);
        let pure: Hsla = rgb(0xFFB000).into();
        assert!(mixed.s < pure.s);
        assert!((over_base(0.).l - Hsla::from(rgb(BACKGROUND_BASE)).l).abs() < 0.01);
    }
}

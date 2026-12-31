//! The Git tool window's Log: the branches on the left, the commits of the
//! picked one under the filter bar in the middle, and the selected commit's
//! files and details on the right.
use super::{
    OpenCommitFile,
    branch_tree::{self, BranchRow, Group, Picked},
    commit_pane::CommitPane,
};
use crate::{
    git_status::{GitChanged, ProjectGit},
    history::{History, HistoryEvent},
    input::{self, Input},
    popover::{Anchor, AnchorSlot, Menu, MenuAction, MenuEvent, MenuItem, menu_popover},
    right_panel::{RED_400, icon_action, spinner},
    theme::*,
};
use gpui::{
    AnyElement, App, Context, CursorStyle, Entity, FocusHandle, Focusable, FontWeight, MouseButton,
    MouseMoveEvent, Role, SharedString, Subscription, Task, Toggled, UniformListScrollHandle,
    Window, div, prelude::*, px, relative, rgb, uniform_list,
};
use socode_core::scm::{self, LogQuery, Refs};
use std::{collections::HashSet, path::PathBuf, time::Duration};

/// A column is never dragged narrower than this share of the Log.
const MIN_SHARE: f32 = 0.12;
const BRANCH_ROW: f32 = 22.;
/// How long typing in a filter rests before the Log reads again.
const TYPING_PAUSE: Duration = Duration::from_millis(300);

/// The Date filter's choices, as the time since which commits are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DateRange {
    #[default]
    Any,
    Day,
    Week,
    Month,
    Year,
}
impl DateRange {
    const ALL: [DateRange; 5] = [
        DateRange::Any,
        DateRange::Day,
        DateRange::Week,
        DateRange::Month,
        DateRange::Year,
    ];
    fn id(self) -> &'static str {
        match self {
            DateRange::Any => "any",
            DateRange::Day => "day",
            DateRange::Week => "week",
            DateRange::Month => "month",
            DateRange::Year => "year",
        }
    }
    fn label(self) -> &'static str {
        match self {
            DateRange::Any => "Any time",
            DateRange::Day => "Last 24 hours",
            DateRange::Week => "Last 7 days",
            DateRange::Month => "Last 30 days",
            DateRange::Year => "Last year",
        }
    }
    /// What Git reads as the oldest date to keep.
    fn since(self) -> Option<String> {
        Some(
            match self {
                DateRange::Any => return None,
                DateRange::Day => "24 hours ago",
                DateRange::Week => "7 days ago",
                DateRange::Month => "30 days ago",
                DateRange::Year => "1 year ago",
            }
            .to_owned(),
        )
    }
}

struct DateMenu {
    menu: Entity<Menu>,
    _events: Subscription,
}

pub(crate) struct Log {
    git: Entity<ProjectGit>,
    root: String,
    history: Entity<History>,
    commit_pane: Entity<CommitPane>,
    /// The tool window's tab is in the dock; a closed Log reads nothing.
    open: bool,
    /// The dock is tall and narrow: the columns are stacked.
    narrow: bool,
    /// Where the two dividers are, as shares of the Log's width (or of its
    /// height when stacked).
    split: (f32, f32),
    drag: Option<usize>,
    bounds: AnchorSlot,

    refs: Refs,
    refs_request: u64,
    refs_error: Option<String>,
    branch_filter: Entity<Input>,
    folded: HashSet<Group>,
    /// The branch or tag the Log reads from; `None` is HEAD.
    picked: Option<Picked>,
    branch_rows: Vec<BranchRow>,
    branch_scroll: UniformListScrollHandle,

    text: Entity<Input>,
    regex: bool,
    match_case: bool,
    author: Entity<Input>,
    paths: Entity<Input>,
    date: DateRange,
    date_menu: Option<DateMenu>,
    date_anchor: AnchorSlot,
    /// The read that waits for typing to rest.
    typing: Option<Task<()>>,

    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}
impl gpui::EventEmitter<OpenCommitFile> for Log {}

impl Log {
    pub(crate) fn new(
        git: Entity<ProjectGit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = |label: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = Input::field(label, hint, content(0.35), cx);
                input.set_font_size(12.);
                input
            })
        };
        let branch_filter = field("Branch or tag", "Branch or tag", cx);
        let text = field("Text or hash", "Text or hash", cx);
        let author = field("User", "User", cx);
        let paths = field("Paths", "Paths", cx);
        let history = cx.new(|cx| History::log(git.clone(), window, cx));
        let commit_pane = cx.new(|_| CommitPane::new());
        let mut subscriptions = vec![
            cx.subscribe(&git, |this, _, _: &GitChanged, cx| this.git_changed(cx)),
            cx.subscribe(&branch_filter, |this, _, _: &input::Changed, cx| {
                this.build_branch_rows(cx);
                cx.notify();
            }),
            cx.subscribe(&history, |this, history, event: &HistoryEvent, cx| {
                let HistoryEvent::OpenCommit { .. } = event;
                let commit = history.read(cx).selected_commit().cloned();
                let root = this.root.clone();
                this.commit_pane
                    .update(cx, |pane, cx| pane.show(&root, commit, cx));
            }),
            cx.subscribe(&commit_pane, |_, _, event: &OpenCommitFile, cx| {
                cx.emit(event.clone())
            }),
        ];
        for filter in [&text, &author, &paths] {
            subscriptions
                .push(cx.subscribe(filter, |this, _, _: &input::Changed, cx| this.typed(cx)));
            subscriptions
                .push(cx.subscribe(filter, |this, _, _: &input::Submitted, cx| this.apply(cx)));
        }
        let mut this = Self {
            root: git.read(cx).root.clone(),
            git,
            history,
            commit_pane,
            open: true,
            narrow: false,
            split: (0.18, 0.7),
            drag: None,
            bounds: AnchorSlot::default(),
            refs: Refs::default(),
            refs_request: 0,
            refs_error: None,
            branch_filter,
            folded: branch_tree::folded_at_first(),
            picked: None,
            branch_rows: Vec::new(),
            branch_scroll: UniformListScrollHandle::new(),
            text,
            regex: false,
            match_case: false,
            author,
            paths,
            date: DateRange::Any,
            date_menu: None,
            date_anchor: AnchorSlot::default(),
            typing: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.build_branch_rows(cx);
        this.history
            .update(cx, |history, cx| history.set_enabled(true, cx));
        this.load_refs(cx);
        this
    }

    /// The dock is tall and narrow, or no longer is.
    pub(crate) fn set_narrow(&mut self, narrow: bool, cx: &mut Context<Self>) {
        if self.narrow == narrow {
            return;
        }
        self.narrow = narrow;
        self.history
            .update(cx, |history, cx| history.set_narrow(narrow, cx));
        cx.notify();
    }

    /// The tool window's tab opened or closed. A closed Log reads nothing
    /// when the repository changes; opened again, it reads what it missed.
    pub(crate) fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        self.history
            .update(cx, |history, cx| history.set_enabled(open, cx));
        if open {
            self.git_changed(cx);
        }
    }

    fn available(&self) -> bool {
        !self.root.is_empty() && self.root != "~"
    }

    /// The repository changed, or the window shows another checkout: that
    /// one's Log starts with no branch picked and no filter.
    fn git_changed(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let root = self.git.read(cx).root.clone();
        if root != self.root {
            self.root = root.clone();
            self.commit_pane
                .update(cx, |pane, cx| pane.show(&root, None, cx));
            self.refs = Refs::default();
            self.refs_error = None;
            self.picked = None;
            self.folded = branch_tree::folded_at_first();
            self.regex = false;
            self.match_case = false;
            self.date = DateRange::Any;
            self.date_menu = None;
            for field in [&self.branch_filter, &self.text, &self.author, &self.paths] {
                field.update(cx, |field, cx| field.set_text(String::new(), cx));
            }
            self.build_branch_rows(cx);
            self.apply(cx);
        }
        self.load_refs(cx);
    }

    fn load_refs(&mut self, cx: &mut Context<Self>) {
        self.refs_request += 1;
        if !self.available() {
            return;
        }
        let request = self.refs_request;
        let path = PathBuf::from(&self.root);
        let work = cx
            .background_executor()
            .spawn(async move { scm::refs(&path) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.refs_request != request {
                    return;
                }
                match result {
                    Ok(refs) => {
                        this.refs_error = None;
                        if this.refs != refs {
                            this.refs = refs;
                            this.build_branch_rows(cx);
                        }
                    }
                    Err(error) => this.refs_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn build_branch_rows(&mut self, cx: &App) {
        let needle = self.branch_filter.read(cx).content.to_string();
        self.branch_rows = branch_tree::rows(&self.refs, &needle, &self.folded);
    }

    /// What the branch and the filters ask the Log for.
    fn query(&self, cx: &App) -> LogQuery {
        let typed = |field: &Entity<Input>| field.read(cx).content.trim().to_owned();
        LogQuery {
            revision: self
                .picked
                .as_ref()
                .map(|picked| picked.group.revision(&picked.name)),
            text: typed(&self.text),
            regex: self.regex,
            match_case: self.match_case,
            author: typed(&self.author),
            since: self.date.since(),
            until: None,
            paths: typed(&self.paths)
                .split(',')
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    /// Reads the Log again if the branch or a filter changed, with no
    /// commit selected.
    fn apply(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        let query = self.query(cx);
        if self.history.read(cx).query() == Some(&query) {
            return;
        }
        self.history
            .update(cx, |history, cx| history.set_query(query, cx));
        let root = self.root.clone();
        self.commit_pane
            .update(cx, |pane, cx| pane.show(&root, None, cx));
        cx.notify();
    }

    /// A filter's text changed: the Log reads once the typing rests.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.typing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let _ = this.update(cx, |this, cx| this.apply(cx));
        }));
    }

    fn pick(&mut self, picked: Option<Picked>, cx: &mut Context<Self>) {
        if self.picked != picked {
            self.picked = picked;
            self.apply(cx);
            cx.notify();
        }
    }

    fn toggle_group(&mut self, group: Group, cx: &mut Context<Self>) {
        if !self.folded.remove(&group) {
            self.folded.insert(group);
        }
        self.build_branch_rows(cx);
        cx.notify();
    }

    fn set_date(&mut self, date: DateRange, cx: &mut Context<Self>) {
        if self.date != date {
            self.date = date;
            self.apply(cx);
            cx.notify();
        }
    }

    fn open_date_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<MenuItem> = DateRange::ALL
            .into_iter()
            .map(|range| {
                MenuAction::new(range.id(), range.label())
                    .checked(range == self.date)
                    .into()
            })
            .collect();
        let menu = cx.new(|cx| Menu::new("Date", items, window, cx).width(180.));
        let events = cx.subscribe(&menu, |this, _, event: &MenuEvent, cx| {
            this.date_menu = None;
            if let MenuEvent::Picked(id, _) = event
                && let Some(range) = DateRange::ALL.into_iter().find(|r| r.id() == id.as_ref())
            {
                this.set_date(range, cx);
            }
            cx.notify();
        });
        self.date_menu = Some(DateMenu {
            menu,
            _events: events,
        });
        cx.notify();
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (Some(divider), Some(bounds)) = (self.drag, self.bounds.get()) else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let share = if self.narrow {
            (event.position.y - bounds.top()) / bounds.size.height
        } else {
            (event.position.x - bounds.left()) / bounds.size.width
        };
        // A Log that has no size yet divides by nothing; the dividers keep
        // where they were rather than turning into NaN.
        if !share.is_finite() {
            return;
        }
        let (first, second) = self.split;
        self.split = if divider == 0 {
            (share.clamp(MIN_SHARE, second - MIN_SHARE), second)
        } else {
            (first, share.clamp(first + MIN_SHARE, 1. - MIN_SHARE))
        };
        cx.notify();
    }

    fn pane(&self, index: usize, column: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let (first, second) = self.split;
        let share = [first, second - first, 1. - second][index];
        let narrow = self.narrow;
        div()
            .relative()
            .min_w_0()
            .min_h_0()
            .flex_shrink_0()
            .overflow_hidden()
            .map(|pane| match narrow {
                true => pane.w_full().h(relative(share)),
                false => pane.h_full().w(relative(share)),
            })
            .when(index > 0, |pane| match narrow {
                true => pane.border_t_1().border_color(content(0.08)),
                false => pane.border_l_1().border_color(content(0.08)),
            })
            .child(column)
            .when(index < 2, |pane| {
                pane.child(
                    div()
                        .id(("log-divider", index))
                        .role(Role::Splitter)
                        .aria_label("Resize the columns")
                        .absolute()
                        .map(|handle| match narrow {
                            true => handle
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(5.))
                                .cursor(CursorStyle::ResizeUpDown),
                            false => handle
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .w(px(5.))
                                .cursor(CursorStyle::ResizeLeftRight),
                        })
                        .hover(|style| style.bg(content(0.1)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.drag = Some(index);
                                cx.stop_propagation();
                            }),
                        ),
                )
            })
            .into_any_element()
    }

    fn branch_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let base = div()
            .id(("log-branch-row", ix))
            .role(Role::Button)
            .h(px(BRANCH_ROW))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .pr_2()
            .text_size(px(12.));
        let Some(row) = self.branch_rows.get(ix) else {
            return base.into_any_element();
        };
        let chosen = |d: gpui::Stateful<gpui::Div>, on: bool| {
            d.aria_selected(on)
                .text_color(content(if on { 1. } else { 0.8 }))
                .when(on, |d| d.bg(content(0.1)))
                .when(!on, |d| d.hover(|s| s.bg(content(0.06))))
        };
        match row.clone() {
            BranchRow::Head => chosen(base, self.picked.is_none())
                .debug_selector(|| "log-branch:HEAD".into())
                .aria_label("HEAD (Current Branch)")
                .pl_2()
                .child(icon("git-branch", 13.).text_color(accent_color()))
                .child(div().min_w_0().truncate().child("HEAD (Current Branch)"))
                .on_click(cx.listener(|this, _, _, cx| this.pick(None, cx)))
                .into_any_element(),
            BranchRow::Group { group, count, open } => base
                .debug_selector(move || format!("log-group:{}", group.label()))
                .aria_label(group.label())
                .aria_expanded(open)
                .pl_2()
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
                .child(div().min_w_0().truncate().child(group.label()))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(content(0.4))
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(group, cx)))
                .into_any_element(),
            BranchRow::Ref {
                group,
                name,
                current,
            } => {
                let picked = Picked {
                    group,
                    name: name.clone(),
                };
                let on = self.picked.as_ref() == Some(&picked);
                let selector = name.clone();
                chosen(base, on)
                    .debug_selector(move || format!("log-branch:{selector}"))
                    .aria_label(SharedString::from(name.clone()))
                    .pl(px(8. + 17.))
                    .child(
                        icon(
                            match group {
                                Group::Tags => "git-commit",
                                _ => "git-branch",
                            },
                            13.,
                        )
                        .when(current, |icon| icon.text_color(accent_color())),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(current, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(name),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.pick(Some(picked.clone()), cx)),
                    )
                    .into_any_element()
            }
        }
    }

    /// The left column: the "Branch or tag" field over the branch tree.
    fn branches(&self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let rows = self.branch_rows.len();
        div()
            .id("log-branches")
            .debug_selector(|| "log-branches".into())
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .h(px(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .border_b_1()
                    .border_color(content(0.08))
                    .child(icon("search", 13.).text_color(content(0.45)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(content(1.))
                            .child(self.branch_filter.clone()),
                    ),
            )
            .children(self.refs_error.clone().map(|error| {
                div()
                    .id("log-branches-error")
                    .role(Role::Alert)
                    .px_3()
                    .py_1()
                    .text_size(px(11.))
                    .text_color(rgb(RED_400))
                    .child(error)
            }))
            .child(
                uniform_list("log-branch-rows", rows, move |range, _, cx| {
                    entity.update(cx, |this, cx| {
                        range.map(|ix| this.branch_row(ix, cx)).collect::<Vec<_>>()
                    })
                })
                .track_scroll(&self.branch_scroll)
                .flex_1()
                .min_h_0(),
            )
            .into_any_element()
    }

    /// A filter's field in its outlined box.
    fn field(&self, id: &'static str, input: &Entity<Input>) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .h(px(22.))
            .min_w_0()
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded_md()
            .border_1()
            .border_color(content(0.1))
            .text_color(content(1.))
            .child(div().flex_1().min_w_0().child(input.clone()))
    }

    /// The row above the commits: text or hash with its two switches, the
    /// branch, the user, the date and the paths.
    fn filter_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let switch = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(label)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .tooltip(tip(label))
                .h(px(18.))
                .min_w(px(20.))
                .px(px(3.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .text_size(px(11.))
                .font_family(crate::fonts::mono())
                .text_color(content(if on { 1. } else { 0.5 }))
                .when(on, |d| d.bg(accent_color().opacity(0.3)))
                .when(!on, |d| d.hover(|s| s.bg(content(0.08))))
        };
        let chip = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .h(px(22.))
                .flex_shrink_0()
                .max_w(px(240.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded_md()
                .border_1()
                .border_color(content(0.1))
                .text_size(px(12.))
        };
        let branch: SharedString = match &self.picked {
            Some(picked) => picked.name.clone().into(),
            None => "HEAD".into(),
        };
        let loading = self.history.read(cx).loading();
        div()
            .id("log-filters")
            .flex_shrink_0()
            .min_h(px(30.))
            .px_2()
            .py(px(3.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(content(0.08))
            .child(
                self.field("log-filter-text", &self.text)
                    .flex_1()
                    .min_w(px(160.))
                    .child(
                        switch("log-regex", "Regex", self.regex)
                            .child(".*")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.regex = !this.regex;
                                this.apply(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        switch("log-match-case", "Match case", self.match_case)
                            .child("Aa")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.match_case = !this.match_case;
                                this.apply(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                chip("log-branch")
                    .text_color(content(0.6))
                    .child("Branch:")
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(content(if self.picked.is_some() { 1. } else { 0.6 }))
                            .child(branch),
                    )
                    .when(self.picked.is_some(), |chip| {
                        chip.child(
                            icon_action("log-branch-clear", "Show HEAD's log", "x", true)
                                .debug_selector(|| "log-branch-clear".into())
                                .tooltip(tip("Show HEAD's log"))
                                .on_click(cx.listener(|this, _, _, cx| this.pick(None, cx))),
                        )
                    }),
            )
            .child(self.field("log-filter-user", &self.author).w(px(120.)))
            .child(
                chip("log-date")
                    .relative()
                    .role(Role::Button)
                    .aria_label("Date")
                    .text_color(content(if self.date == DateRange::Any { 0.6 } else { 1. }))
                    .hover(|s| s.bg(content(0.06)))
                    .child(self.date_anchor.probe())
                    .child(match self.date {
                        DateRange::Any => "Date",
                        range => range.label(),
                    })
                    .child(icon("chevron-down", 11.).text_color(content(0.45)))
                    .on_click(cx.listener(|this, _, window, cx| this.open_date_menu(window, cx))),
            )
            .child(self.field("log-filter-paths", &self.paths).w(px(140.)))
            .child(if loading {
                div()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(spinner("log-refreshing", "refresh-cw", 14.))
                    .into_any_element()
            } else {
                icon_action("log-refresh", "Refresh the log", "refresh-cw", true)
                    .tooltip(tip("Refresh the log"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.history.update(cx, |history, cx| history.refresh(cx));
                        this.load_refs(cx);
                    }))
                    .into_any_element()
            })
            .into_any_element()
    }
}

impl Focusable for Log {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Log {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let branches = self.branches(cx);
        let commits = div()
            .id("log-commits")
            .debug_selector(|| "log-commits".into())
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.filter_bar(cx))
            .child(div().flex_1().min_h_0().child(self.history.clone()))
            .into_any_element();
        let commit = self.commit_pane.clone().into_any_element();
        div()
            .id("git-log")
            .debug_selector(|| "git-log".into())
            .role(Role::TabPanel)
            .aria_label("Log")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(self.narrow, |columns| columns.flex_col())
            .text_color(content(0.9))
            .child(self.bounds.probe())
            .on_mouse_move(
                cx.listener(|this, event: &MouseMoveEvent, _, cx| this.drag_to(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .child(self.pane(0, branches, cx))
            .child(self.pane(1, commits, cx))
            .child(self.pane(2, commit, cx))
            .children(
                self.date_menu.as_ref().map(|open| {
                    menu_popover(&open.menu, Anchor::Slot(self.date_anchor.clone()), cx)
                }),
            )
    }
}

#[cfg(test)]
impl Log {
    pub(crate) fn history(&self) -> &Entity<History> {
        &self.history
    }
    pub(crate) fn commit_pane(&self) -> &Entity<CommitPane> {
        &self.commit_pane
    }
    pub(crate) fn branch_rows(&self) -> &[BranchRow] {
        &self.branch_rows
    }
    pub(crate) fn type_filter(&mut self, which: &str, text: &str, cx: &mut Context<Self>) {
        let field = match which {
            "branch" => &self.branch_filter,
            "text" => &self.text,
            "user" => &self.author,
            "paths" => &self.paths,
            other => panic!("no filter named {other}"),
        };
        field.update(cx, |field, cx| field.set_text(text.to_owned(), cx));
    }
    pub(crate) fn choose_date(&mut self, date: DateRange, cx: &mut Context<Self>) {
        self.set_date(date, cx);
    }
    pub(crate) fn date_menu_open(&self) -> bool {
        self.date_menu.is_some()
    }
    /// Picks a row of the open Date menu, as a click on it does.
    pub(crate) fn pick_date_in_menu(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let menu = self.date_menu.as_ref().unwrap().menu.clone();
        menu.update(cx, |_, cx| cx.emit(MenuEvent::Picked(id.into(), None)));
    }
}

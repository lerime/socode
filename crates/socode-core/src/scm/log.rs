//! The Git tool window's Log: the repository's branches and tags, its
//! history a page at a time with the Log's filters, and one commit in full
//! with the branches that contain it.
use super::review::peel_commit;
use super::*;
use std::path::PathBuf;

/// A branch or a tag, by the name Git prints for it (`main`, `origin/main`,
/// `v1.2`), and the commit it is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefEntry {
    pub name: String,
    pub sha: String,
}

/// Every branch and tag of a repository, each list sorted by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refs {
    /// The checked-out branch; `None` on a detached HEAD or before the
    /// first commit's branch exists.
    pub current: Option<String>,
    pub detached: bool,
    /// The commit HEAD is at; `None` before the first commit.
    pub head: Option<String>,
    pub local: Vec<RefEntry>,
    pub remote: Vec<RefEntry>,
    pub tags: Vec<RefEntry>,
}

/// What the Log shows: where it reads from and what it keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogQuery {
    /// A branch, tag or commit to read from; `None` is HEAD.
    pub revision: Option<String>,
    /// Text the commit message holds, or a commit's hash.
    pub text: String,
    /// `text` is an extended regular expression.
    pub regex: bool,
    pub match_case: bool,
    /// Part of the author's name or email, in any case.
    pub author: String,
    /// Dates as Git reads them (`2026-12-01`, `7 days ago`).
    pub since: Option<String>,
    pub until: Option<String>,
    /// Files or folders, relative to the repository's folder.
    pub paths: Vec<String>,
}
impl LogQuery {
    /// Commits are left out, so the ones listed no longer join up into a
    /// graph.
    pub fn filtered(&self) -> bool {
        !self.text.trim().is_empty()
            || !self.author.trim().is_empty()
            || self.since.is_some()
            || self.until.is_some()
            || self.paths.iter().any(|path| !path.trim().is_empty())
    }
}

/// One page of the Log, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogPage {
    pub commits: Vec<HistoryCommit>,
    /// What to pass as `skip` for the page after this one.
    pub next: usize,
    /// There are commits after this page.
    pub more: bool,
}

/// One commit in full.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitDetails {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    /// The message after its subject, trimmed.
    pub body: String,
    pub author: String,
    pub author_email: String,
    /// Seconds since the epoch.
    pub timestamp: i64,
    pub parents: Vec<String>,
    /// HEAD and the branches that contain the commit, local ones first;
    /// `None` when Git did not answer in time.
    pub branches: Option<Vec<String>>,
}

/// The most commits one page may ask for.
pub const LOG_PAGE_MAX: usize = 1000;

fn work_tree(cwd: &Path) -> Result<PathBuf, String> {
    let root = expand_home(cwd);
    if !git_is_work_tree(&root) {
        return Err("Not a git repository".into());
    }
    Ok(root)
}

/// Git's output, or what it said when it failed.
fn run(root: &Path, literal_paths: bool, args: &[&str]) -> Result<String, String> {
    let mut command = git_cmd();
    if literal_paths {
        command.arg("--literal-pathspecs");
    }
    let output = crate::process::output(
        command
            .arg("--no-pager")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0"),
    )
    .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim().trim_start_matches("fatal: ");
    Err(if said.is_empty() {
        "Git could not read the log".into()
    } else {
        said.to_owned()
    })
}

/// The repository's branches and tags.
pub fn refs(cwd: &Path) -> Result<Refs, String> {
    let root = work_tree(cwd)?;
    let listed = run(
        &root,
        false,
        &[
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname)%00%(objectname)%00%(*objectname)",
            "refs/heads/",
            "refs/remotes/",
            "refs/tags/",
        ],
    )?;
    let mut refs = parse_refs(&listed);
    refs.head = git_stdout(&root, &["rev-parse", "--verify", "--quiet", "HEAD"]);
    refs.current = git_head_branch(&root);
    refs.detached = refs.current.is_none() && refs.head.is_some();
    Ok(refs)
}

fn parse_refs(listed: &str) -> Refs {
    let mut refs = Refs::default();
    for line in listed.lines() {
        let mut fields = line.split('\0');
        let (Some(name), Some(sha)) = (fields.next(), fields.next()) else {
            continue;
        };
        // An annotated tag names the commit it points at, not the tag object.
        let peeled = fields.next().unwrap_or_default();
        let sha = if peeled.is_empty() { sha } else { peeled };
        let entry = |name: &str| RefEntry {
            name: name.to_owned(),
            sha: sha.to_owned(),
        };
        if let Some(name) = name.strip_prefix("refs/heads/") {
            refs.local.push(entry(name));
        } else if let Some(name) = name.strip_prefix("refs/remotes/") {
            // `origin/HEAD` only says which branch the remote opens on.
            if !name.ends_with("/HEAD") && name.contains('/') {
                refs.remote.push(entry(name));
            }
        } else if let Some(name) = name.strip_prefix("refs/tags/") {
            refs.tags.push(entry(name));
        }
    }
    refs
}

/// The commit a revision the user picked or typed names. A name is never
/// read as an option, whatever it starts with.
fn resolve_revision(root: &Path, revision: &str) -> Result<String, String> {
    let revision = revision.trim();
    if revision.is_empty() || revision.starts_with('-') || revision.contains(['\0', '\n']) {
        return Err("Invalid revision".into());
    }
    git_stdout(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
    )
    .ok_or_else(|| format!("Unknown revision {revision}"))
}

/// `text` as an extended regular expression that matches only itself.
fn literal_pattern(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len());
    for c in text.chars() {
        if r"\.[]{}()*+?^$|".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

/// `text` as an extended regular expression that matches it in any case,
/// whether or not the search as a whole ignores case.
fn any_case_pattern(text: &str) -> String {
    let mut pattern = String::new();
    for c in text.chars() {
        let (lower, upper): (String, String) =
            (c.to_lowercase().collect(), c.to_uppercase().collect());
        if lower != upper && lower.chars().count() == 1 && upper.chars().count() == 1 {
            pattern.push('[');
            pattern.push_str(&lower);
            pattern.push_str(&upper);
            pattern.push(']');
        } else {
            pattern.push_str(&literal_pattern(&c.to_string()));
        }
    }
    pattern
}

const LOG_FORMAT: &str = "--format=%H%x00%h%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s%x1e";

/// Commits `skip..skip + limit` of what `query` selects, newest first, with
/// parents and ref names for the graph. A `text` that is a commit's hash
/// puts that commit first on the first page, whatever branch it is on.
pub fn log_page(
    cwd: &Path,
    query: &LogQuery,
    skip: usize,
    limit: usize,
) -> Result<LogPage, String> {
    let root = work_tree(cwd)?;
    let limit = limit.clamp(1, LOG_PAGE_MAX);
    let from = match query.revision.as_deref() {
        Some(revision) => resolve_revision(&root, revision)?,
        // No commit yet: an empty log, not an error.
        None => match git_stdout(&root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
            Some(head) => head,
            None => return Ok(LogPage::default()),
        },
    };
    let head = git_stdout(&root, &["rev-parse", "--verify", "--quiet", "HEAD"]);
    let remotes = git_remote_names(&root);
    let text = query.text.trim();
    let author = query.author.trim();
    let paths: Vec<&str> = (query.paths.iter())
        .map(|path| path.trim())
        .filter(|path| !path.is_empty())
        .collect();
    let mut args = vec![
        "log".to_owned(),
        "--topo-order".to_owned(),
        "--decorate=short".to_owned(),
        format!("--skip={skip}"),
        format!("--max-count={}", limit + 1),
        LOG_FORMAT.to_owned(),
        "--extended-regexp".to_owned(),
    ];
    if !query.match_case {
        args.push("--regexp-ignore-case".to_owned());
    }
    if !text.is_empty() {
        let pattern = if query.regex {
            text.to_owned()
        } else {
            literal_pattern(text)
        };
        args.push(format!("--grep={pattern}"));
    }
    if !author.is_empty() {
        args.push(format!("--author={}", any_case_pattern(author)));
    }
    if let Some(since) = query
        .since
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        args.push(format!("--since={since}"));
    }
    if let Some(until) = query
        .until
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        args.push(format!("--until={until}"));
    }
    args.push(from);
    args.push("--".to_owned());
    args.extend(paths.iter().map(|path| (*path).to_owned()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let listed = run(&root, !paths.is_empty(), &args)?;
    let mut commits = parse_history_log(&listed, head.as_deref(), &remotes);
    let more = commits.len() > limit;
    commits.truncate(limit);
    let next = skip + commits.len();
    if skip == 0 && !query.regex {
        if let Ok(sha) = peel_commit(&root, text) {
            commits.retain(|commit| commit.sha != sha);
            let one = run(
                &root,
                false,
                &[
                    "log",
                    "--decorate=short",
                    "--max-count=1",
                    LOG_FORMAT,
                    &sha,
                    "--",
                ],
            )?;
            let mut named = parse_history_log(&one, head.as_deref(), &remotes);
            named.append(&mut commits);
            commits = named;
        }
    }
    Ok(LogPage {
        commits,
        next,
        more,
    })
}

/// A commit's whole message, its author, and the branches that contain it.
pub fn commit_details(cwd: &Path, sha: &str) -> Result<CommitDetails, String> {
    let root = work_tree(cwd)?;
    let sha = peel_commit(&root, sha)?;
    let shown = run(
        &root,
        false,
        &[
            "show",
            "-s",
            "--format=%H%x1f%h%x1f%an%x1f%ae%x1f%at%x1f%P%x1f%s%x1f%b",
            &sha,
            "--",
        ],
    )?;
    let mut fields = shown.splitn(8, '\x1f');
    let mut next = || fields.next().unwrap_or_default().trim().to_owned();
    let (sha, short_sha, author, author_email, time, parents, subject, body) = (
        next(),
        next(),
        next(),
        next(),
        next(),
        next(),
        next(),
        next(),
    );
    if sha.is_empty() {
        return Err("Unknown commit".into());
    }
    let branches = containing_branches(&root, &sha);
    Ok(CommitDetails {
        short_sha,
        subject,
        body,
        author,
        author_email,
        timestamp: time.parse().unwrap_or(0),
        parents: parents.split_whitespace().map(str::to_owned).collect(),
        branches,
        sha,
    })
}

/// HEAD when it has the commit, then the local and the remote branches that
/// do. Walking a large history can take long, so the wait is bounded.
fn containing_branches(root: &Path, sha: &str) -> Option<Vec<String>> {
    let (status, stdout) = metadata_stdout(
        git_cmd().arg("-C").arg(root).args([
            "branch",
            "--all",
            "--contains",
            sha,
            "--format=%(HEAD)%(refname)",
        ]),
        HISTORY_WALK_TIMEOUT,
    )?;
    if !status.success() {
        return None;
    }
    Some(parse_containing(&String::from_utf8_lossy(&stdout)))
}

fn parse_containing(listed: &str) -> Vec<String> {
    let (mut head, mut local, mut remote) = (false, Vec::new(), Vec::new());
    for line in listed.lines() {
        // `%(HEAD)` is `*` on the checked-out branch (or the detached
        // HEAD's own line) and a space elsewhere.
        let (mark, name) = line.split_at(line.len().min(1));
        head |= mark == "*";
        if let Some(name) = name.strip_prefix("refs/heads/") {
            local.push(name.to_owned());
        } else if let Some(name) = name.strip_prefix("refs/remotes/") {
            if !name.ends_with("/HEAD") {
                remote.push(name.to_owned());
            }
        }
    }
    let mut branches = Vec::with_capacity(local.len() + remote.len() + 1);
    if head {
        branches.push("HEAD".to_owned());
    }
    branches.append(&mut local);
    branches.append(&mut remote);
    branches
}

#[cfg(test)]
mod log_tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let done = Command::new("git")
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "SOCode")
            .env("GIT_AUTHOR_EMAIL", "socode@test")
            .env("GIT_COMMITTER_NAME", "SOCode")
            .env("GIT_COMMITTER_EMAIL", "socode@test")
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }
    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "--initial-branch=main"]);
        dir
    }
    fn commit(dir: &Path, file: &str, message: &str) {
        std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        std::fs::write(dir.join(file), message).unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-m", message]);
    }
    fn commit_as(dir: &Path, file: &str, message: &str, author: &str, date: &str) {
        std::fs::write(dir.join(file), message).unwrap();
        git(dir, &["add", "."]);
        let done = Command::new("git")
            .args(["-c", "commit.gpgsign=false", "commit", "-m", message])
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", author)
            .env(
                "GIT_AUTHOR_EMAIL",
                format!("{}@test", author.to_lowercase()),
            )
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_NAME", "SOCode")
            .env("GIT_COMMITTER_EMAIL", "socode@test")
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .unwrap();
        assert!(done.status.success());
    }
    fn subjects(page: &LogPage) -> Vec<&str> {
        page.commits.iter().map(|c| c.subject.as_str()).collect()
    }
    fn query() -> LogQuery {
        LogQuery::default()
    }
    fn names(entries: &[RefEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn refs_list_branches_remotes_and_tags_with_their_commits() {
        let dir = repo();
        let dir = dir.path();
        commit(dir, "a.txt", "one");
        git(dir, &["branch", "MOK/TASK/topic"]);
        git(dir, &["tag", "v1"]);
        commit(dir, "a.txt", "two");
        git(dir, &["tag", "-a", "v2", "-m", "second"]);
        git(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(
            dir,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        let refs = refs(dir).unwrap();
        assert_eq!(refs.current.as_deref(), Some("main"));
        assert!(!refs.detached);
        assert_eq!(names(&refs.local), ["MOK/TASK/topic", "main"]);
        assert_eq!(names(&refs.remote), ["origin/main"]);
        assert_eq!(names(&refs.tags), ["v1", "v2"]);
        let head = refs.head.clone().unwrap();
        assert_eq!(refs.local[1].sha, head);
        // The annotated tag is at the commit, not at its own tag object.
        assert_eq!(refs.tags[1].sha, head);
        assert_ne!(refs.tags[0].sha, head);
        assert_eq!(refs.tags[0].sha, refs.local[0].sha);
    }

    #[test]
    fn refs_say_when_head_is_detached_or_unborn() {
        let dir = repo();
        let dir = dir.path();
        let unborn = refs(dir).unwrap();
        assert_eq!(unborn.current.as_deref(), Some("main"));
        assert!(unborn.head.is_none() && !unborn.detached && unborn.local.is_empty());
        commit(dir, "a.txt", "one");
        commit(dir, "a.txt", "two");
        git(dir, &["checkout", "--detach", "HEAD~1"]);
        let detached = refs(dir).unwrap();
        assert!(detached.detached && detached.current.is_none());
        assert_eq!(names(&detached.local), ["main"]);
        assert_ne!(
            detached.head.as_deref(),
            Some(detached.local[0].sha.as_str())
        );
        assert!(refs(tempfile::tempdir().unwrap().path()).is_err());
    }

    #[test]
    fn log_pages_through_history_and_says_when_there_is_more() {
        let dir = repo();
        let dir = dir.path();
        for n in 1..=5 {
            commit(dir, "a.txt", &format!("commit {n}"));
        }
        let first = log_page(dir, &query(), 0, 2).unwrap();
        assert_eq!(subjects(&first), ["commit 5", "commit 4"]);
        assert!(first.more && first.next == 2);
        assert!(first.commits[0].head);
        assert_eq!(first.commits[0].parents, [first.commits[1].sha.clone()]);
        assert_eq!(first.commits[0].author_email, "socode@test");
        let second = log_page(dir, &query(), first.next, 2).unwrap();
        assert_eq!(subjects(&second), ["commit 3", "commit 2"]);
        assert!(second.more);
        let last = log_page(dir, &query(), second.next, 2).unwrap();
        assert_eq!(subjects(&last), ["commit 1"]);
        assert!(!last.more && last.next == 5);
        // Exactly a page's worth left is not "more".
        assert!(!log_page(dir, &query(), 3, 2).unwrap().more);
    }

    #[test]
    fn log_of_an_empty_repository_is_empty() {
        let dir = repo();
        assert_eq!(
            log_page(dir.path(), &query(), 0, 10).unwrap(),
            LogPage::default()
        );
        assert!(log_page(tempfile::tempdir().unwrap().path(), &query(), 0, 10).is_err());
    }

    #[test]
    fn log_reads_the_chosen_branch_or_tag() {
        let dir = repo();
        let dir = dir.path();
        commit(dir, "a.txt", "base");
        git(dir, &["tag", "v1"]);
        git(dir, &["checkout", "-b", "feature/x"]);
        commit(dir, "b.txt", "on feature");
        git(dir, &["checkout", "main"]);
        commit(dir, "c.txt", "on main");
        let on = |revision: &str| {
            let page = log_page(
                dir,
                &LogQuery {
                    revision: Some(revision.into()),
                    ..query()
                },
                0,
                10,
            )
            .unwrap();
            page.commits
                .into_iter()
                .map(|c| c.subject)
                .collect::<Vec<_>>()
        };
        assert_eq!(on("feature/x"), ["on feature", "base"]);
        assert_eq!(on("main"), ["on main", "base"]);
        assert_eq!(on("v1"), ["base"]);
        assert_eq!(
            subjects(&log_page(dir, &query(), 0, 10).unwrap()),
            ["on main", "base"]
        );
        // Another branch's log still marks where HEAD is not.
        let feature = log_page(
            dir,
            &LogQuery {
                revision: Some("feature/x".into()),
                ..query()
            },
            0,
            10,
        )
        .unwrap();
        assert!(feature.commits.iter().all(|c| !c.head));
        assert!(feature.commits[0]
            .refs
            .iter()
            .any(|r| r.name == "feature/x" && r.kind == "local"));
    }

    #[test]
    fn a_revision_is_never_read_as_an_option() {
        let dir = repo();
        let dir = dir.path();
        commit(dir, "a.txt", "one");
        let marker = dir.join("leaked");
        for revision in [
            format!("--output={}", marker.display()),
            "-n1".to_owned(),
            "--all".to_owned(),
            "main\n--all".to_owned(),
            "no-such-branch".to_owned(),
            String::new(),
        ] {
            let asked = LogQuery {
                revision: Some(revision.clone()),
                ..query()
            };
            assert!(log_page(dir, &asked, 0, 10).is_err(), "{revision:?}");
        }
        assert!(!marker.exists());
        // Text and author that look like options are only searched for.
        let asked = LogQuery {
            text: "--all".into(),
            author: "--output=x".into(),
            ..query()
        };
        assert!(log_page(dir, &asked, 0, 10).unwrap().commits.is_empty());
    }

    #[test]
    fn text_filters_by_message_with_case_and_regex() {
        let dir = repo();
        let dir = dir.path();
        commit(dir, "a.txt", "Fix login (again)");
        commit(dir, "a.txt", "add logout");
        commit(dir, "a.txt", "fix typo");
        let find = |text: &str, regex: bool, match_case: bool| {
            let page = log_page(
                dir,
                &LogQuery {
                    text: text.into(),
                    regex,
                    match_case,
                    ..query()
                },
                0,
                10,
            )
            .unwrap();
            page.commits
                .into_iter()
                .map(|c| c.subject)
                .collect::<Vec<_>>()
        };
        assert_eq!(find("fix", false, false), ["fix typo", "Fix login (again)"]);
        assert_eq!(find("fix", false, true), ["fix typo"]);
        // Without the regex toggle, punctuation is only itself.
        assert_eq!(find("(again)", false, false), ["Fix login (again)"]);
        assert!(find("log.n", false, false).is_empty());
        assert_eq!(find("log.n", true, false), ["Fix login (again)"]);
        assert_eq!(find("^(add|fix) ", true, true), ["fix typo", "add logout"]);
        // A broken expression is an error Git explains, not an empty list.
        let broken = LogQuery {
            text: "(".into(),
            regex: true,
            ..query()
        };
        assert!(log_page(dir, &broken, 0, 10).is_err());
    }

    #[test]
    fn a_hash_finds_its_commit_on_any_branch() {
        let dir = repo();
        let dir = dir.path();
        commit(dir, "a.txt", "base");
        git(dir, &["checkout", "-b", "other"]);
        commit(dir, "b.txt", "elsewhere");
        git(dir, &["checkout", "main"]);
        let other = log_page(
            dir,
            &LogQuery {
                revision: Some("other".into()),
                ..query()
            },
            0,
            10,
        )
        .unwrap();
        let wanted = other.commits[0].clone();
        for hash in [wanted.sha.clone(), wanted.short_sha.clone()] {
            let page = log_page(
                dir,
                &LogQuery {
                    text: hash,
                    ..query()
                },
                0,
                10,
            )
            .unwrap();
            assert_eq!(subjects(&page), ["elsewhere"]);
            assert_eq!(page.commits[0].sha, wanted.sha);
            assert!(!page.more && page.next == 0);
        }
        // Hex that is no commit is only text.
        let none = LogQuery {
            text: "deadbeef".into(),
            ..query()
        };
        assert!(log_page(dir, &none, 0, 10).unwrap().commits.is_empty());
    }

    #[test]
    fn author_date_and_path_filters_narrow_the_log() {
        let dir = repo();
        let dir = dir.path();
        commit_as(dir, "a.txt", "by ann", "Ann", "2026-01-10T12:00:00Z");
        std::fs::create_dir_all(dir.join("src/deep")).unwrap();
        commit_as(
            dir,
            "src/deep/b.txt",
            "by bob",
            "Bob",
            "2026-02-10T12:00:00Z",
        );
        commit_as(dir, "c.txt", "by ann again", "Ann", "2026-03-10T12:00:00Z");
        let find = |asked: LogQuery| {
            assert!(asked.filtered());
            let page = log_page(dir, &asked, 0, 10).unwrap();
            page.commits
                .into_iter()
                .map(|c| c.subject)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            find(LogQuery {
                author: "ANN".into(),
                match_case: true,
                ..query()
            }),
            ["by ann again", "by ann"]
        );
        assert_eq!(
            find(LogQuery {
                author: "bob@test".into(),
                ..query()
            }),
            ["by bob"]
        );
        assert_eq!(
            find(LogQuery {
                since: Some("2026-02-01".into()),
                ..query()
            }),
            ["by ann again", "by bob"]
        );
        assert_eq!(
            find(LogQuery {
                since: Some("2026-02-01".into()),
                until: Some("2026-02-28".into()),
                ..query()
            }),
            ["by bob"]
        );
        assert_eq!(
            find(LogQuery {
                paths: vec!["src".into(), " ".into()],
                ..query()
            }),
            ["by bob"]
        );
        assert_eq!(
            find(LogQuery {
                paths: vec!["a.txt".into(), "c.txt".into()],
                ..query()
            }),
            ["by ann again", "by ann"]
        );
        // A path is a path, never a pattern.
        assert!(find(LogQuery {
            paths: vec!["*.txt".into()],
            ..query()
        })
        .is_empty());
        assert!(!query().filtered());
        assert!(!LogQuery {
            revision: Some("main".into()),
            paths: vec![" ".into()],
            ..query()
        }
        .filtered());
    }

    #[test]
    fn details_give_the_message_the_author_and_the_containing_branches() {
        let dir = repo();
        let dir = dir.path();
        commit(dir, "a.txt", "base");
        std::fs::write(dir.join("a.txt"), "more").unwrap();
        git(dir, &["add", "."]);
        git(
            dir,
            &[
                "commit",
                "-m",
                "Subject line",
                "-m",
                "Body one.\n\nBody two.",
            ],
        );
        let page = log_page(dir, &query(), 0, 10).unwrap();
        let (tip, base) = (page.commits[0].sha.clone(), page.commits[1].sha.clone());
        git(dir, &["branch", "topic", &base]);
        git(dir, &["update-ref", "refs/remotes/origin/main", &tip]);
        git(
            dir,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        let details = commit_details(dir, &tip).unwrap();
        assert_eq!(details.sha, tip);
        assert_eq!(details.short_sha, page.commits[0].short_sha);
        assert_eq!(details.subject, "Subject line");
        assert_eq!(details.body, "Body one.\n\nBody two.");
        assert_eq!(details.author, "SOCode");
        assert_eq!(details.author_email, "socode@test");
        assert_eq!(details.timestamp, page.commits[0].timestamp);
        assert_eq!(details.parents.as_slice(), std::slice::from_ref(&base));
        assert_eq!(
            details.branches.as_deref(),
            Some(
                &[
                    "HEAD".to_owned(),
                    "main".to_owned(),
                    "origin/main".to_owned()
                ][..]
            )
        );
        let older = commit_details(dir, &base).unwrap();
        assert!(older.body.is_empty() && older.parents.is_empty());
        assert_eq!(
            older.branches.as_deref(),
            Some(
                &[
                    "HEAD".to_owned(),
                    "main".to_owned(),
                    "topic".to_owned(),
                    "origin/main".to_owned()
                ][..]
            )
        );
        // A commit HEAD does not have is not said to be in HEAD.
        git(dir, &["checkout", "topic"]);
        let ahead = commit_details(dir, &tip).unwrap();
        assert_eq!(
            ahead.branches.as_deref(),
            Some(&["main".to_owned(), "origin/main".to_owned()][..])
        );
        assert!(commit_details(dir, "--all").is_err());
        assert!(commit_details(dir, "0000000000000000000000000000000000000000").is_err());
    }

    #[test]
    fn a_detached_head_counts_as_head_for_the_commits_behind_it() {
        let listed = "*(HEAD detached at abc1234)\n refs/heads/main\n refs/remotes/origin/HEAD\n refs/remotes/origin/main\n";
        assert_eq!(parse_containing(listed), ["HEAD", "main", "origin/main"]);
        assert_eq!(parse_containing(" refs/heads/a\n"), ["a"]);
        assert!(parse_containing("").is_empty());
    }

    #[test]
    fn patterns_escape_what_a_regex_would_read() {
        assert_eq!(literal_pattern("a.b(c)|d"), r"a\.b\(c\)\|d");
        assert_eq!(any_case_pattern("Ab.1"), r"[aA][bB]\.1");
    }
}

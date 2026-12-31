//! The Log's left column as rows: "HEAD (Current Branch)" first, then the
//! local branches, the remote ones and the tags, each under a group that
//! folds, with names as Git writes them.
use socode_core::scm::Refs;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    Local,
    Remote,
    Tags,
}
impl Group {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Group::Local => "Local",
            Group::Remote => "Remote",
            Group::Tags => "Tags",
        }
    }
    /// The full name of a ref of this group, which no other ref answers to.
    pub(crate) fn revision(self, name: &str) -> String {
        match self {
            Group::Local => format!("refs/heads/{name}"),
            Group::Remote => format!("refs/remotes/{name}"),
            Group::Tags => format!("refs/tags/{name}"),
        }
    }
}

/// A branch or a tag the Log reads from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picked {
    pub(crate) group: Group,
    pub(crate) name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BranchRow {
    Head,
    Group {
        group: Group,
        count: usize,
        open: bool,
    },
    Ref {
        group: Group,
        name: String,
        /// The checked-out branch.
        current: bool,
    },
}

/// The groups that start folded: a repository's tags can be many.
pub(crate) fn folded_at_first() -> HashSet<Group> {
    HashSet::from([Group::Tags])
}

/// The rows for `refs`. With a `needle`, only the names that hold it in any
/// case stay, under groups that are open whatever `folded` says.
pub(crate) fn rows(refs: &Refs, needle: &str, folded: &HashSet<Group>) -> Vec<BranchRow> {
    let needle = needle.trim().to_lowercase();
    let mut rows = vec![BranchRow::Head];
    for (group, entries) in [
        (Group::Local, &refs.local),
        (Group::Remote, &refs.remote),
        (Group::Tags, &refs.tags),
    ] {
        let names: Vec<&str> = entries
            .iter()
            .map(|entry| entry.name.as_str())
            .filter(|name| needle.is_empty() || name.to_lowercase().contains(&needle))
            .collect();
        if names.is_empty() {
            continue;
        }
        let open = !needle.is_empty() || !folded.contains(&group);
        rows.push(BranchRow::Group {
            group,
            count: names.len(),
            open,
        });
        if open {
            rows.extend(names.into_iter().map(|name| BranchRow::Ref {
                group,
                name: name.to_owned(),
                current: group == Group::Local && refs.current.as_deref() == Some(name),
            }));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use socode_core::scm::RefEntry;

    fn entry(name: &str) -> RefEntry {
        RefEntry {
            name: name.into(),
            sha: "0".repeat(40),
        }
    }
    fn refs() -> Refs {
        Refs {
            current: Some("main".into()),
            detached: false,
            head: Some("0".repeat(40)),
            local: vec![entry("MOK/FEATURE/log"), entry("main")],
            remote: vec![entry("origin/main")],
            tags: vec![entry("v1.0"), entry("v1.1")],
        }
    }
    fn names(rows: &[BranchRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                BranchRow::Head => "HEAD".into(),
                BranchRow::Group { group, count, open } => {
                    format!(
                        "{} {count} {}",
                        group.label(),
                        if *open { "v" } else { ">" }
                    )
                }
                BranchRow::Ref { name, current, .. } => {
                    format!("{name}{}", if *current { " *" } else { "" })
                }
            })
            .collect()
    }

    #[test]
    fn head_comes_first_then_local_and_remote_with_names_as_written() {
        assert_eq!(
            names(&rows(&refs(), "", &folded_at_first())),
            [
                "HEAD",
                "Local 2 v",
                "MOK/FEATURE/log",
                "main *",
                "Remote 1 v",
                "origin/main",
                "Tags 2 >",
            ]
        );
    }

    #[test]
    fn a_folded_group_keeps_its_count_and_hides_its_names() {
        let folded = HashSet::from([Group::Local, Group::Tags]);
        assert_eq!(
            names(&rows(&refs(), "", &folded)),
            ["HEAD", "Local 2 >", "Remote 1 v", "origin/main", "Tags 2 >"]
        );
    }

    #[test]
    fn the_filter_keeps_matching_branches_and_tags_and_opens_their_groups() {
        assert_eq!(
            names(&rows(&refs(), "MAIN", &folded_at_first())),
            ["HEAD", "Local 1 v", "main *", "Remote 1 v", "origin/main"]
        );
        assert_eq!(
            names(&rows(&refs(), "v1.1", &folded_at_first())),
            ["HEAD", "Tags 1 v", "v1.1"]
        );
    }

    #[test]
    fn a_detached_head_marks_no_branch_as_current() {
        let detached = Refs {
            current: None,
            detached: true,
            ..refs()
        };
        assert!(
            names(&rows(&detached, "", &folded_at_first()))
                .iter()
                .all(|name| !name.ends_with('*'))
        );
    }

    #[test]
    fn a_ref_is_read_by_its_full_name() {
        assert_eq!(Group::Local.revision("main"), "refs/heads/main");
        assert_eq!(
            Group::Remote.revision("origin/main"),
            "refs/remotes/origin/main"
        );
        assert_eq!(Group::Tags.revision("v1.0"), "refs/tags/v1.0");
    }
}

//! On-demand commits unique to one side of a local branch's tracking relationship.
use super::git_graph;
use crate::{
    error::{AppError, AppResult},
    state::AppState,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicBool;
use tauri::{State, Window};

const PAGE_SIZE: usize = 50;

#[derive(Serialize)]
struct Commit {
    sha: String,
    author: String,
    time: i64,
    subject: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    upstream: String,
    snapshot: String,
    #[serde(flatten)]
    entries: CommitPage,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitPage {
    commits: Vec<Commit>,
    has_more: bool,
}

fn page(
    root: &str,
    branch: &str,
    direction: &str,
    offset: usize,
    expected_snapshot: &str,
    cancel: &AtomicBool,
) -> AppResult<Page> {
    if !matches!(direction, "ahead" | "behind") {
        return Err(AppError::c("git.invalidQuery"));
    }
    if branch.is_empty()
        || branch.len() > 1024
        || branch.starts_with('-')
        || branch.chars().any(char::is_control)
    {
        return Err(AppError::c("git.invalidBranch"));
    }
    let read = |args: &[&str], cap| git_graph::local_bounded(root, args, cap, cancel);
    let local = format!("refs/heads/{branch}");
    read(&["check-ref-format", &local], 1024)?;
    let read_ref = |name: &str| {
        let bytes = read(
            &[
                "for-each-ref",
                "--count=1",
                "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:short)",
                name,
            ],
            8192,
        )?;
        let line = std::str::from_utf8(&bytes).map_err(|_| AppError::c("git.invalidBranch"))?;
        let fields: Vec<_> = line.trim_end().split('\0').collect();
        // for-each-ref also matches subdirectories of a missing ref.
        if fields.len() != 4 || fields[0] != name {
            return Err(AppError::c("git.graphChanged"));
        }
        git_graph::valid_sha(fields[1])?;
        Ok((
            fields[1].to_owned(),
            fields[2].to_owned(),
            fields[3].to_owned(),
        ))
    };
    let (tip, tracking_ref, upstream) = read_ref(&local)?;
    if !tracking_ref.starts_with("refs/") {
        return Err(AppError::c("git.noUpstream"));
    }
    let (tracked, _, _) = read_ref(&tracking_ref)?;
    let snapshot = format!(
        "{:x}",
        Sha256::digest(format!(
            "{local}\n{tip}\n{tracking_ref}\n{tracked}\n{direction}"
        ))
    );
    if (offset > 0 || !expected_snapshot.is_empty()) && expected_snapshot != snapshot {
        return Err(AppError::c("git.graphChanged"));
    }
    let (source, other) = if direction == "ahead" {
        (tip, tracked)
    } else {
        (tracked, tip)
    };
    Ok(Page {
        upstream,
        snapshot,
        entries: unique_commits(root, &source, &other, offset, cancel)?,
    })
}

pub(super) fn unique_commits(
    root: &str,
    source: &str,
    other: &str,
    offset: usize,
    cancel: &AtomicBool,
) -> AppResult<CommitPage> {
    if offset > 10_000_000 {
        return Err(AppError::c("git.invalidQuery"));
    }
    git_graph::valid_sha(source)?;
    git_graph::valid_sha(other)?;
    let bytes = git_graph::local_bounded(
        root,
        &[
            "log",
            "--date-order",
            "--no-show-signature",
            "--no-decorate",
            "--no-notes",
            "--no-patch",
            "-z",
            "--format=%H%x00%an%x00%ct%x00%s",
            &format!("--skip={offset}"),
            &format!("--max-count={}", PAGE_SIZE + 1),
            &format!("{other}..{source}"),
            "--",
        ],
        git_graph::profile(true).output_bytes,
        cancel,
    )?;
    let text = String::from_utf8_lossy(&bytes);
    let mut fields = text.split_terminator('\0');
    let mut commits = Vec::new();
    while let Some(sha) = fields.next() {
        git_graph::valid_sha(sha)?;
        let mut next = || fields.next().ok_or_else(|| AppError::c("git.readFailed"));
        commits.push(Commit {
            sha: sha.into(),
            author: next()?.chars().take(256).collect(),
            time: next()?.parse().map_err(|_| AppError::c("git.readFailed"))?,
            subject: next()?.chars().take(4096).collect(),
        });
    }
    let has_more = commits.len() > PAGE_SIZE;
    commits.truncate(PAGE_SIZE);
    Ok(CommitPage { commits, has_more })
}

#[tauri::command(async)]
pub fn git_tracking_commits(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    branch: String,
    direction: String,
    offset: usize,
    expected_snapshot: String,
) -> AppResult<Page> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    let guard = git_graph::read_job(&state, &window, &root, &request_id)?;
    page(
        &root,
        &branch,
        &direction,
        offset,
        &expected_snapshot,
        &guard.job.cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::git_test_repo::TestRepo;

    #[test]
    fn preview_follows_the_selected_branch_and_its_exact_tracking_ref_in_both_directions() {
        let repo = TestRepo::new();
        repo.write("a", "base");
        let base = repo.commit("shared");
        repo.write("a", "out");
        let local = repo.commit("outgoing 名称");
        repo.git(&["checkout", "-qb", "other", &base]);
        repo.write("a", "in");
        let remote = repo.commit("incoming");
        repo.git(&["remote", "add", "origin", "https://example.invalid/demo"]);
        let tracking = "refs/remotes/origin/release";
        repo.git(&["update-ref", tracking, &remote]);
        repo.git(&["branch", "--set-upstream-to=origin/release", "main"]);
        // Ambiguous short names and a different HEAD must not affect the preview.
        for name in ["main", "origin/release"] {
            repo.git(&["tag", name, &base]);
        }
        repo.write("a", "uncommitted");
        let before = repo.git(&["status", "--porcelain=v2", "--branch"]);
        let cancel = AtomicBool::new(false);
        let preview =
            |direction, snapshot: &str| page(repo.path(), "main", direction, 0, snapshot, &cancel);
        for (direction, sha, subject) in [
            ("ahead", &local, "outgoing 名称"),
            ("behind", &remote, "incoming"),
        ] {
            let result = preview(direction, "").unwrap();
            assert_eq!(result.entries.commits.len(), 1);
            assert_eq!(&result.entries.commits[0].sha, sha);
            assert_eq!(result.entries.commits[0].subject, subject);
            assert!(result.upstream.ends_with("origin/release"));
            assert!(!result.entries.has_more);
        }
        assert_eq!(before, repo.git(&["status", "--porcelain=v2", "--branch"]));
        let snapshot = preview("behind", "").unwrap().snapshot;
        repo.git(&["update-ref", tracking, &local]);
        assert_eq!(
            preview("behind", &snapshot).err().unwrap().code,
            "git.graphChanged"
        );
        assert!(preview("behind", "").unwrap().entries.commits.is_empty());
        assert_eq!(
            page(repo.path(), "other", "ahead", 0, "", &cancel)
                .err()
                .unwrap()
                .code,
            "git.noUpstream"
        );
        assert!(preview("both", "").is_err());
        for invalid in ["", "--all", "main^", "main\nother", "ma*"] {
            assert!(page(repo.path(), invalid, "ahead", 0, "", &cancel).is_err());
        }
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            preview("ahead", "").err().unwrap().code,
            "git.readCancelled"
        );
    }

    #[test]
    fn tracking_pages_exclude_the_shared_base_and_never_mix_snapshots() {
        let repo = TestRepo::new();
        repo.write("a", "base");
        let base = repo.commit("base");
        let mut tip = base.clone();
        for i in 0..=PAGE_SIZE {
            tip = repo
                .git(&[
                    "commit-tree",
                    "HEAD^{tree}",
                    "-p",
                    &tip,
                    "-m",
                    &i.to_string(),
                ])
                .trim()
                .to_owned();
        }
        repo.git(&["branch", "--track", "topic", "main"]);
        repo.git(&["update-ref", "refs/heads/topic", &tip]);
        let read = |offset, snapshot: &str| {
            page(
                repo.path(),
                "topic",
                "ahead",
                offset,
                snapshot,
                &AtomicBool::new(false),
            )
        };
        let first = read(0, "").unwrap();
        assert_eq!(first.upstream, "main");
        assert_eq!(first.entries.commits.len(), PAGE_SIZE);
        assert_eq!(first.entries.commits[0].sha, tip);
        assert!(first.entries.has_more);
        let last = read(PAGE_SIZE, &first.snapshot).unwrap();
        assert_eq!(last.entries.commits.len(), 1);
        assert_eq!(last.entries.commits[0].subject, "0");
        assert!(!last.entries.has_more);
        repo.git(&["update-ref", "refs/heads/topic", &base]);
        assert_eq!(
            read(PAGE_SIZE, &first.snapshot).err().unwrap().code,
            "git.graphChanged"
        );
    }
}

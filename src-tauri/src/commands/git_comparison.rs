//! Read-only comparisons. Freeze ref names to commits once per file page, then use
//! the resulting pair for previews. A working tree is always the live checkout.
use super::{
    git::{self, GitDiffFull, GitFile},
    git_graph::{limits, local_bounded, profile, read_job, valid_sha},
    git_images::{self, ImageComparison},
    git_tracking::{unique_commits, CommitPage},
};
use crate::{
    error::{AppError, AppResult},
    state::{assert_preview_inside, resolve_in_root, AppState},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path, sync::atomic::AtomicBool};
use tauri::{Manager, State, Window};

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "name", rename_all = "lowercase")]
enum Target {
    Commit(String),
    Local(String),
    Remote(String),
    Tag(String),
    Worktree,
}

#[derive(Serialize, Deserialize)]
pub struct Comparison {
    from: Target,
    to: Target,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    files: Vec<GitFile>,
    has_more: bool,
    total: usize,
    added: usize,
    deleted: usize,
    from_only: Option<usize>,
    to_only: Option<usize>,
    snapshot: String,
    resolved: Comparison,
}

fn invalid() -> AppError {
    AppError::c("git.invalidQuery")
}

impl Target {
    fn resolve(self, root: &str, cancel: &AtomicBool) -> AppResult<Self> {
        let (prefix, name) = match self {
            Self::Worktree => return Ok(self),
            Self::Commit(sha) => {
                valid_sha(&sha)?;
                ("", sha)
            }
            Self::Local(name) => ("refs/heads/", name),
            Self::Remote(name) => ("refs/remotes/", name),
            Self::Tag(name) => ("refs/tags/", name),
        };
        if name.is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
            return Err(invalid());
        }
        let reference = format!("{prefix}{name}");
        if !prefix.is_empty() {
            local_bounded(root, &["check-ref-format", &reference], 1024, cancel)?;
        }
        let output = local_bounded(
            root,
            &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
            1024,
            cancel,
        )?;
        let sha = String::from_utf8_lossy(&output).trim().to_owned();
        valid_sha(&sha)?;
        Ok(Self::Commit(sha))
    }
    fn sha(&self) -> AppResult<Option<&str>> {
        match self {
            Self::Worktree => Ok(None),
            Self::Commit(sha) => {
                valid_sha(sha)?;
                Ok(Some(sha))
            }
            _ => Err(invalid()),
        }
    }
}

impl Comparison {
    fn endpoints(&self) -> AppResult<(Option<&str>, Option<&str>)> {
        match (self.from.sha()?, self.to.sha()?) {
            (None, None) => Err(invalid()),
            pair => Ok(pair),
        }
    }

    fn diff(
        &self,
        root: &str,
        options: &[&str],
        cap: usize,
        cancel: &AtomicBool,
    ) -> AppResult<Vec<u8>> {
        let (from, to) = self.endpoints()?;
        // --numstat also computes textual differences. Apply the same per-blob
        // ceiling as the history preview without persisting repository config.
        let threshold = format!("core.bigFileThreshold={}", profile(false).output_bytes);
        let mut args = vec![
            "-c",
            &threshold,
            "--no-literal-pathspecs",
            "diff",
            "--relative",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
        ];
        if from.is_none() {
            args.push("-R")
        }
        args.extend(from);
        args.extend(to);
        args.extend_from_slice(options);
        local_bounded(root, &args, cap, cancel)
    }
}

fn parse_number(field: &str) -> AppResult<usize> {
    field.parse().map_err(|_| AppError::c("git.readFailed"))
}

fn files(
    root: &str,
    pair: Comparison,
    offset: usize,
    limit: usize,
    expected: &str,
    cancel: &AtomicBool,
) -> AppResult<Page> {
    if limit == 0 || limit > profile(false).page {
        return Err(invalid());
    }
    let resolved = Comparison {
        from: pair.from.resolve(root, cancel)?,
        to: pair.to.resolve(root, cancel)?,
    };
    let (from, to) = resolved.endpoints()?;
    let cap = limits().structured_bytes;
    let tracked = resolved.diff(
        root,
        &["--raw", "--numstat", "--no-abbrev", "-z", "--"],
        cap,
        cancel,
    )?;
    let mut untracked = Vec::new();
    let (from_only, to_only) = if let (Some(a), Some(b)) = (from, to) {
        let counts = local_bounded(
            root,
            &[
                "rev-list",
                "--left-right",
                "--count",
                &format!("{a}...{b}"),
                "--",
            ],
            1024,
            cancel,
        )?;
        let counts = String::from_utf8_lossy(&counts);
        let (left, right) = counts
            .trim()
            .split_once('\t')
            .ok_or_else(|| AppError::c("git.readFailed"))?;
        (Some(parse_number(left)?), Some(parse_number(right)?))
    } else {
        untracked = local_bounded(
            root,
            &["ls-files", "-z", "--others", "--exclude-standard", "--"],
            cap - tracked.len(),
            cancel,
        )?;
        (None, None)
    };
    let mut digest = Sha256::new();
    digest.update(format!("{from:?}\n{to:?}\n"));
    digest.update(&tracked);
    digest.update(b"\0");
    digest.update(&untracked);
    let snapshot = format!("{:x}", digest.finalize());
    if (offset > 0 || !expected.is_empty()) && expected != snapshot {
        return Err(AppError::c("git.graphChanged"));
    }
    // --raw and --numstat share a single diff traversal, so names and totals
    // agree. An untracked replacement can also appear as a tracked deletion.
    let untracked = std::str::from_utf8(&untracked).map_err(|_| invalid())?;
    let new_paths: HashSet<_> = untracked.split_terminator('\0').collect();
    let mut files = Vec::new();
    let mut total = 0;
    let mut push = |path: &str, status: &str| {
        if total >= offset && files.len() < limit {
            files.push(GitFile {
                path: path.to_owned(),
                status: status.to_owned(),
                original_path: None,
            });
        }
        total += 1;
    };
    let text = std::str::from_utf8(&tracked).map_err(|_| invalid())?;
    let mut rows = text.split_terminator('\0');
    let (mut added, mut deleted) = (0, 0);
    while let Some(row) = rows.next() {
        if row.starts_with(':') {
            let status = row.rsplit(' ').next().ok_or_else(invalid)?;
            let path = rows.next().ok_or_else(invalid)?;
            if !new_paths.contains(path) {
                push(path, status);
            }
        } else {
            let mut fields = row.splitn(3, '\t');
            let plus = fields.next().ok_or_else(invalid)?;
            let minus = fields.next().ok_or_else(invalid)?;
            let path = fields.next().ok_or_else(invalid)?;
            if plus != "-" && !new_paths.contains(path) {
                added += parse_number(plus)?;
                deleted += parse_number(minus)?;
            }
        }
    }
    for path in untracked.split_terminator('\0') {
        push(path, "??");
    }
    Ok(Page {
        has_more: offset.saturating_add(files.len()) < total,
        files,
        total,
        added,
        deleted,
        from_only,
        to_only,
        snapshot,
        resolved,
    })
}

struct Preview<'a> {
    root: &'a str,
    rel: &'a str,
    pair: &'a Comparison,
    cancel: &'a AtomicBool,
}

impl Preview<'_> {
    fn absolute(&self) -> AppResult<std::path::PathBuf> {
        let root = Path::new(self.root);
        if self.rel.is_empty()
            || self.rel.len() > 16 * 1024
            || self.rel.contains('\0')
            || self
                .rel
                .split(['/', '\\'])
                .any(|part| part.eq_ignore_ascii_case(".git") || part == "." || part == "..")
        {
            return Err(invalid());
        }
        let path = resolve_in_root(root, self.rel)?;
        assert_preview_inside(root, &path)?;
        Ok(path)
    }
    fn worktree_kind(&self) -> AppResult<Option<u8>> {
        let [file, descendants] = git::file_pathspecs(self.rel);
        let output = local_bounded(
            self.root,
            &[
                "--no-literal-pathspecs",
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-t",
                "-z",
                "--",
                &file,
                &descendants,
            ],
            65536,
            self.cancel,
        )?;
        Ok(output
            .split(|byte| *byte == 0)
            .find(|line| line.get(2..) == Some(self.rel.as_bytes()))
            .and_then(|line| line.first())
            .copied())
    }
    fn revision(&self, sha: &str, limit: usize) -> AppResult<Option<Vec<u8>>> {
        git_images::read_revision(sha, self.rel, limit, |args, cap| {
            local_bounded(self.root, args, cap, self.cancel)
        })
    }
    fn image(&self, limit: usize) -> AppResult<ImageComparison> {
        let kind = git_images::image_kind(self.rel, limit)?;
        let path = self.absolute()?;
        let (from, to) = self.pair.endpoints()?;
        let read = |sha: Option<&str>| match sha {
            Some(sha) => self.revision(sha, limit),
            None if self.worktree_kind()?.is_some() => git_images::worktree_image(&path, limit),
            None => Ok(None),
        };
        git_images::image_pair(kind, limit, read(from)?, read(to)?, self.cancel)
    }
    fn patch(&self, preview: &git::PreviewValues) -> AppResult<GitDiffFull> {
        let path = self.absolute()?;
        let (from, to) = self.pair.endpoints()?;
        let truncated = || GitDiffFull {
            patch: String::new(),
            binary: false,
            truncated: true,
        };
        let max = profile(false).output_bytes;
        let bytes = if (from.is_none() || to.is_none()) && self.worktree_kind()? == Some(b'?') {
            let meta = std::fs::symlink_metadata(&path)?;
            if !meta.is_file() {
                return Err(invalid());
            }
            if meta.len() > max as u64 {
                return Ok(truncated());
            }
            let source = self.revision(from.or(to).ok_or_else(invalid)?, max)?;
            if source.as_ref().is_some_and(|bytes| bytes.len() > max) {
                return Ok(truncated());
            }
            git::read_untracked_patch(
                self.root,
                self.rel,
                source,
                from.is_none(),
                preview.bytes,
                self.cancel,
            )?
        } else {
            let [file, descendants] = git::file_pathspecs(self.rel);
            match self.pair.diff(
                self.root,
                &["-U3", "--", &file, &descendants],
                preview.bytes,
                self.cancel,
            ) {
                Ok(bytes) => bytes,
                Err(error) if error.code == "git.outputLimit" => return Ok(truncated()),
                Err(error) => return Err(error),
            }
        };
        let patch = String::from_utf8_lossy(&bytes).into_owned();
        if git::preview_too_large(&patch, preview) {
            return Ok(truncated());
        }
        let binary = patch.lines().any(|line| line.starts_with("Binary files"));
        // Git marks both oversized text and true binary data as binary. Only
        // probe sizes on this uncommon path to keep ordinary previews cheap.
        if binary {
            if (from.is_none() || to.is_none())
                && path.symlink_metadata().is_ok_and(|m| m.len() > max as u64)
            {
                return Ok(truncated());
            }
            for sha in from.into_iter().chain(to) {
                let size = git_images::object_size(sha, self.rel, |args, cap| {
                    local_bounded(self.root, args, cap, self.cancel)
                })?;
                if size.is_some_and(|size| size > max) {
                    return Ok(truncated());
                }
            }
        }
        Ok(GitDiffFull {
            patch,
            binary,
            truncated: false,
        })
    }
}

fn with_read<T>(
    state: &AppState,
    window: &Window,
    root: &str,
    id: &str,
    read: impl FnOnce(&str, &AtomicBool) -> AppResult<T>,
) -> AppResult<T> {
    let path = state.authorize_window(window.label(), root)?;
    let root = path.to_string_lossy();
    let guard = read_job(state, window, &root, id)?;
    read(&root, &guard.job.cancel)
}

#[tauri::command(async)]
pub fn git_comparison_files(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    comparison: Comparison,
    offset: usize,
    limit: usize,
    snapshot: String,
) -> AppResult<Page> {
    with_read(&state, &window, &root, &request_id, |root, cancel| {
        files(root, comparison, offset, limit, &snapshot, cancel)
    })
}

#[tauri::command(async)]
pub fn git_comparison_diff(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    comparison: Comparison,
    rel: String,
) -> AppResult<GitDiffFull> {
    with_read(&state, &window, &root, &request_id, |root, cancel| {
        Preview {
            root,
            rel: &rel,
            pair: &comparison,
            cancel,
        }
        .patch(&git::preview_limits(window.app_handle()))
    })
}

#[tauri::command(async)]
pub fn git_comparison_image(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    comparison: Comparison,
    rel: String,
    limit: usize,
) -> AppResult<ImageComparison> {
    with_read(&state, &window, &root, &request_id, |root, cancel| {
        Preview {
            root,
            rel: &rel,
            pair: &comparison,
            cancel,
        }
        .image(limit)
    })
}

#[tauri::command(async)]
pub fn git_comparison_commits(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    comparison: Comparison,
    side: String,
    offset: usize,
) -> AppResult<CommitPage> {
    let (Some(from), Some(to)) = comparison.endpoints()? else {
        return Err(invalid());
    };
    let (source, other) = match side.as_str() {
        "from" => (from, to),
        "to" => (to, from),
        _ => return Err(invalid()),
    };
    with_read(&state, &window, &root, &request_id, |root, cancel| {
        unique_commits(root, source, other, offset, cancel)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::git_test_repo::TestRepo;
    use Target::{Commit, Local, Remote, Tag, Worktree};

    fn pair(from: Target, to: Target) -> Comparison {
        Comparison { from, to }
    }
    fn load(repo: &TestRepo, pair: Comparison) -> Page {
        files(repo.path(), pair, 0, 100, "", &AtomicBool::new(false)).unwrap()
    }
    fn preview<'a>(
        repo: &'a TestRepo,
        page: &'a Page,
        rel: &'a str,
        cancel: &'a AtomicBool,
    ) -> Preview<'a> {
        Preview {
            root: repo.path(),
            rel,
            pair: &page.resolved,
            cancel,
        }
    }

    #[test]
    fn compare_namespaces_pages_directions_and_pinned_commits() {
        let repo = TestRepo::new();
        repo.write("old", "base\n");
        let base = repo.commit("shared");
        repo.git(&["tag", "-a", "main", &base, "-m", "tag"]);
        repo.git(&["update-ref", "refs/remotes/origin/main", &base]);
        repo.write("old", "new\n");
        repo.write("added", "first\nsecond\n");
        let tip = repo.commit("local");
        let targets = || pair(Tag("main".into()), Local("main".into()));
        let cancel = AtomicBool::new(false);
        let first = files(repo.path(), targets(), 0, 1, "", &cancel).unwrap();
        assert_eq!(first.total, 2);
        assert_eq!((first.from_only, first.to_only), (Some(0), Some(1)));
        assert_eq!((first.added, first.deleted), (3, 1));
        assert!(first.has_more);
        assert_eq!(first.files[0].path, "added");
        let last = files(repo.path(), targets(), 1, 1, &first.snapshot, &cancel).unwrap();
        assert!(!last.has_more);
        assert_eq!(last.files[0].path, "old");
        let reverse = load(&repo, pair(Commit(tip), Remote("origin/main".into())));
        assert_eq!(reverse.files[0].status, "D");
        assert_eq!((reverse.added, reverse.deleted), (1, 3));
        assert_eq!((reverse.from_only, reverse.to_only), (Some(1), Some(0)));
        repo.write("old", "another version\n");
        repo.commit("more changes");
        let patch = preview(&repo, &first, "old", &cancel)
            .patch(&git::preview_defaults().defaults)
            .unwrap()
            .patch;
        assert!(patch.contains("-base\n+new"));
        assert_eq!(
            files(repo.path(), targets(), 1, 1, &first.snapshot, &cancel)
                .err()
                .unwrap()
                .code,
            "git.graphChanged"
        );
        assert_eq!(load(&repo, pair(Tag("main".into()), Commit(base))).total, 0);
    }

    #[test]
    fn worktree_reads_include_only_final_changes_and_keep_untracked_replacements_distinct() {
        let repo = TestRepo::new();
        repo.write(".gitignore", "ignored\n");
        repo.write("tracked", "base\n");
        repo.write("reused", "old\n");
        repo.write("unstaged", "before\n");
        let base = repo.commit("base");
        repo.git(&["rm", "reused"]);
        repo.write("tracked", "intermediate\n");
        repo.git(&["add", "tracked"]);
        repo.write("tracked", "base\n");
        repo.write("unstaged", "after\nmore\n");
        repo.write("reused", "replacement\n");
        repo.write("filename with [brackets]", "new file\n");
        repo.write("ignored", "ignored\n");
        let state = || repo.git(&["status", "--porcelain=v2", "-z"]);
        let before = state();
        let cancel = AtomicBool::new(false);
        for reverse in [false, true] {
            let commit = Commit(base.clone());
            let page = load(
                &repo,
                if reverse {
                    pair(Worktree, commit)
                } else {
                    pair(commit, Worktree)
                },
            );
            assert_eq!(page.total, 3);
            assert_eq!(
                page.files.iter().filter(|file| file.status == "??").count(),
                2
            );
            assert_eq!(
                page.files
                    .iter()
                    .filter(|file| file.path == "reused")
                    .count(),
                1
            );
            assert_eq!(
                (page.added, page.deleted),
                if reverse { (1, 2) } else { (2, 1) }
            );
            assert_eq!(page.from_only, None);
            let diff = |rel: &str| {
                preview(&repo, &page, rel, &cancel)
                    .patch(&git::preview_defaults().defaults)
                    .unwrap()
                    .patch
            };
            assert!(diff("reused").contains(if reverse {
                "-replacement\n+old"
            } else {
                "-old\n+replacement"
            }));
            assert!(diff("filename with [brackets]").contains(if reverse {
                "-new file"
            } else {
                "+new file"
            }));
            assert!(diff("unstaged").contains(if reverse { "-after" } else { "+after" }));
        }
        assert_eq!(before, state());
    }

    #[test]
    fn file_and_replacement_directory_previews_stay_separate_in_both_directions() {
        let repo = TestRepo::new();
        let rel = "same [name].svg";
        let child = "same [name].svg/child.svg";
        let cancel = AtomicBool::new(false);
        repo.write(rel, "<svg>parent</svg>\n");
        let file = repo.commit("file");
        std::fs::remove_file(repo.root.join(rel)).unwrap();
        std::fs::create_dir(repo.root.join(rel)).unwrap();
        repo.write(child, "<svg>child</svg>\n");
        repo.git(&["add", "-A"]);
        let staged = git::read_diff_full(&repo.root, rel, true).unwrap();
        assert!(staged.patch.contains("-<svg>parent") && !staged.patch.contains("child"));
        let directory = repo.commit("directory");
        for checkout in [&file, &directory] {
            repo.git(&["checkout", "-q", "--detach", checkout]);
            for (from, to, deleting) in [
                (Commit(file.clone()), Commit(directory.clone()), true),
                (Commit(directory.clone()), Commit(file.clone()), false),
                if checkout == &directory {
                    (Commit(file.clone()), Worktree, true)
                } else {
                    (Commit(directory.clone()), Worktree, false)
                },
            ] {
                let page = load(&repo, pair(from, to));
                assert_eq!(page.total, 2);
                for (path, name, removed) in
                    [(rel, "parent", deleting), (child, "child", !deleting)]
                {
                    let item = preview(&repo, &page, path, &cancel);
                    let patch = item.patch(&git::preview_defaults().defaults).unwrap().patch;
                    assert_eq!(patch.matches("diff --git ").count(), 1);
                    let sign = if removed { '-' } else { '+' };
                    assert!(patch.contains(&format!("{sign}<svg>{name}")));
                    let image = serde_json::to_value(item.image(1024).unwrap()).unwrap();
                    assert_eq!(image["before"]["data"].is_string(), removed);
                    assert_eq!(image["after"]["data"].is_string(), !removed);
                }
            }
        }
    }

    #[test]
    fn large_files_stay_listed_without_diffing_or_changing_git_config() {
        let repo = TestRepo::new();
        repo.git(&["config", "--local", "core.bigFileThreshold", "32m"]);
        repo.write("large", &"x".repeat(profile(false).output_bytes + 1));
        repo.write("binary", "a\0b");
        let base = repo.commit("base");
        repo.write("large", "tiny");
        repo.write("binary", "b\0aa");
        let cancel = AtomicBool::new(false);
        for (from, to) in [(Commit(base.clone()), Worktree), (Worktree, Commit(base))] {
            let page = load(&repo, pair(from, to));
            assert_eq!((page.total, page.added, page.deleted), (2, 0, 0));
            let patch = |path| {
                preview(&repo, &page, path, &cancel)
                    .patch(&git::preview_defaults().defaults)
                    .unwrap()
            };
            assert!(patch("large").truncated);
            assert!(patch("binary").binary);
        }
        assert_eq!(
            repo.git(&["config", "--local", "core.bigFileThreshold"])
                .trim(),
            "32m"
        );
    }
    #[test]
    fn compares_images_and_enforces_input_preview_and_cancellation_limits() {
        let repo = TestRepo::new();
        repo.write("test.svg", "<svg/>");
        let base = repo.commit("image");
        repo.write("test.svg", "<svg><path/></svg>");
        let cancel = AtomicBool::new(false);
        let page = load(&repo, pair(Commit(base.clone()), Worktree));
        let reverse = load(&repo, pair(Worktree, Commit(base)));
        let image = |page: &Page| {
            serde_json::to_value(
                preview(&repo, page, "test.svg", &cancel)
                    .image(1024)
                    .unwrap(),
            )
            .unwrap()
        };
        let forward = image(&page);
        assert!(forward["before"]["data"].is_string());
        assert_ne!(forward["before"], forward["after"]);
        assert_eq!(forward["before"], image(&reverse)["after"]);
        assert!(
            preview(&repo, &page, "test.svg", &cancel)
                .patch(&git::PreviewValues {
                    bytes: 16,
                    lines: 1
                })
                .unwrap()
                .truncated
        );
        for path in ["", "../other", ".git/config", "a/../../bad"] {
            assert!(preview(&repo, &page, path, &cancel).absolute().is_err());
        }
        for bad in [
            pair(Worktree, Worktree),
            pair(Local("main^".into()), Worktree),
            pair(Commit("HEAD".into()), Worktree),
        ] {
            assert!(files(repo.path(), bad, 0, 1, "", &cancel).is_err());
        }
        let stopped = AtomicBool::new(true);
        assert_eq!(
            files(
                repo.path(),
                pair(Local("main".into()), Worktree),
                0,
                1,
                "",
                &stopped
            )
            .err()
            .unwrap()
            .code,
            "git.readCancelled"
        );
    }
}

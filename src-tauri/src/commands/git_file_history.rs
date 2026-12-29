//! One-file history follows Git's rename tracking and keeps only a bounded page.
use super::git_graph::{self, bounded, read_job, record, strings, valid_sha};
use crate::{
    error::{AppError, AppResult},
    state::AppState,
};
use serde::Serialize;
use std::{
    io::{BufRead, BufReader},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{State, Window};
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    sha: String,
    parents: Vec<String>,
    author: String,
    email: String,
    time: i64,
    subject: String,
    path: String,
    previous_path: Option<String>,
    status: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    entries: Vec<Entry>,
    anchor: String,
    has_more: bool,
}
fn path(root: &Path, rel: &str) -> AppResult<()> {
    if rel.is_empty() || rel.len() > 4096 || rel.contains('\0') {
        return Err(AppError::c("git.invalidQuery"));
    }
    crate::state::assert_preview_inside(root, &crate::state::resolve_in_root(root, rel)?)
}
const PAGE_SIZE: usize = 100;

fn field(reader: &mut impl BufRead, cap: usize) -> AppResult<String> {
    let value = record(reader, 0, cap + 1)?.ok_or_else(|| AppError::c("git.readFailed"))?;
    if value.len() > cap {
        return Err(AppError::c("git.outputLimit"));
    }
    Ok(String::from_utf8_lossy(&value).into_owned())
}

// --follow accepts a single path, which can also match a directory in an
// older tree. Consume every status in a commit but keep only the followed file.
fn parse(mut reader: impl BufRead, mut followed: String, mut skip: usize) -> AppResult<Vec<Entry>> {
    let mut room = git_graph::profile(false).output_bytes;
    let mut entries = Vec::new();
    while let Some(value) = record(&mut reader, 0, 65)? {
        if value.is_empty() {
            continue;
        }
        let sha = String::from_utf8_lossy(&value).into_owned();
        valid_sha(&sha)?;
        let parents = field(&mut reader, room)?;
        let author = field(&mut reader, room)?;
        let email = field(&mut reader, room)?;
        let time = field(&mut reader, 32)?
            .parse()
            .map_err(|_| AppError::c("git.invalidQuery"))?;
        let subject = field(&mut reader, room)?;
        let mut selected = None;
        while let Some(status) = record(&mut reader, 0, 32)? {
            if status.is_empty() {
                break;
            }
            let status = status.strip_prefix(b"\n").unwrap_or(&status);
            let Some(kind @ (b'A' | b'M' | b'D' | b'R' | b'C' | b'T')) = status.first().copied()
            else {
                return Err(AppError::c("git.invalidQuery"));
            };
            let first = field(&mut reader, 4096)?;
            let (path, previous) = if matches!(kind, b'R' | b'C') {
                (field(&mut reader, 4096)?, Some(first))
            } else {
                (first, None)
            };
            if path == followed {
                selected = Some((kind, previous));
            }
        }
        let Some((kind, previous_path)) = selected else {
            continue;
        };
        let path = followed.clone();
        if let Some(previous) = &previous_path {
            followed.clone_from(previous);
        }
        if skip > 0 {
            skip -= 1;
            continue;
        }
        let size = sha.len()
            + parents.len()
            + author.len()
            + email.len()
            + subject.len()
            + path.len()
            + previous_path.as_ref().map_or(0, String::len)
            + 32;
        room = room
            .checked_sub(size)
            .ok_or_else(|| AppError::c("git.outputLimit"))?;
        entries.push(Entry {
            sha,
            parents: parents.split_whitespace().map(String::from).collect(),
            author,
            email,
            time,
            subject,
            path,
            previous_path,
            status: char::from(kind).to_string(),
        });
        if entries.len() > PAGE_SIZE {
            break;
        }
    }
    Ok(entries)
}
pub(super) fn read(
    root: &Path,
    rel: &str,
    revision: Option<&str>,
    offset: usize,
    cancel: Option<&AtomicBool>,
) -> AppResult<Page> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(AppError::c("git.readCancelled"));
    }
    path(root, rel)?;
    if offset > 10_000_000 {
        return Err(AppError::c("git.invalidQuery"));
    }
    let root_string = root.to_string_lossy();
    if let Some(revision) = revision {
        valid_sha(revision)?;
    }
    let requested = revision.unwrap_or("HEAD");
    let anchor = match bounded(
        &root_string,
        &strings(&["rev-parse", "--verify", &format!("{requested}^{{commit}}")]),
        1024,
        cancel,
    ) {
        Ok(value) => String::from_utf8_lossy(&value).trim().to_owned(),
        Err(error)
            if revision.is_none()
                && error
                    .params
                    .get("exitCode")
                    .is_some_and(|code| code == "128")
                && super::git::read_status_cancel(root, cancel)?
                    .head
                    .is_empty() =>
        {
            return Ok(Page {
                entries: vec![],
                anchor: String::new(),
                has_more: false,
            })
        }
        Err(error) => return Err(error),
    };
    valid_sha(&anchor)?;
    let args = strings(&[
        "--literal-pathspecs",
        "log",
        "--follow",
        "--find-renames=50%",
        "--date-order",
        "--no-show-signature",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-notes",
        "--format=%x00%H%x00%P%x00%an%x00%ae%x00%ct%x00%s",
        "--name-status",
        "-z",
        &anchor,
        "--",
        rel,
    ]);
    // Git's --skip can skip the rename that tells --follow which path to
    // track. Walk the same pinned history and stop after one lookahead hit.
    let enough = Arc::new(AtomicBool::new(false));
    let done = enough.clone();
    let followed = rel.to_owned();
    let mut entries = git_graph::stream(
        super::git::git_cmd(&root_string).args(&args),
        &root_string,
        &args,
        cancel,
        None,
        git_graph::limits().read_timeout_seconds,
        enough,
        move |stdout| {
            let result = parse(BufReader::new(stdout), followed, offset);
            if !matches!(&result, Ok(entries) if entries.len() <= PAGE_SIZE) {
                done.store(true, Ordering::Relaxed);
            }
            Ok(result)
        },
    )??;
    for entry in &entries {
        path(root, &entry.path)?;
        if let Some(previous) = &entry.previous_path {
            path(root, previous)?;
        }
    }
    let has_more = entries.len() > PAGE_SIZE;
    entries.truncate(PAGE_SIZE);
    Ok(Page {
        entries,
        anchor,
        has_more,
    })
}
#[tauri::command(async)]
pub fn git_file_history(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    rel: String,
    revision: Option<String>,
    offset: usize,
    request_id: String,
) -> AppResult<Page> {
    let root = state.authorize_window(window.label(), &root)?;
    let guard = read_job(&state, &window, &root.to_string_lossy(), &request_id)?;
    read(
        &root,
        &rel,
        revision.as_deref(),
        offset,
        Some(&guard.job.cancel),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_renames_and_retains_the_path_used_by_each_old_commit() {
        let repo = super::super::git_test_repo::TestRepo::new();
        let cancelled = AtomicBool::new(true);
        assert!(read(&repo.root, "old name.txt", None, 0, None)
            .unwrap()
            .entries
            .is_empty());
        assert_eq!(
            read(&repo.root, "old name.txt", None, 0, Some(&cancelled))
                .err()
                .unwrap()
                .code,
            "git.readCancelled"
        );
        repo.write("old name.txt", "first\n");
        let first = repo.commit("Initial file");
        repo.write("old name.txt", "first\nsecond\n");
        repo.commit("Append content");
        repo.git(&["mv", "old name.txt", "new name.txt"]);
        repo.commit("Rename file");
        repo.write("new name.txt", "first\nsecond\nthird\n");
        repo.commit("Edit renamed file");
        let page = read(&repo.root, "new name.txt", None, 0, None).unwrap();
        assert_eq!(page.entries.len(), 4);
        assert_eq!(page.entries[0].path, "new name.txt");
        assert_eq!(
            page.entries[1].previous_path.as_deref(),
            Some("old name.txt")
        );
        assert_eq!(page.entries[3].path, "old name.txt");
        assert_eq!(page.entries[3].sha, first);
        assert!(read(&repo.root, "../outside", None, 0, None).is_err());
        assert!(read(&repo.root, "new name.txt", Some("--all"), 0, None).is_err());
    }

    #[test]
    fn page_offsets_count_file_changes_across_renames() {
        let repo = super::super::git_test_repo::TestRepo::new();
        // Import both 102-commit histories in a single Git process.
        let mut input = String::new();
        for n in 0..102 {
            input.push_str(&format!(
                "commit refs/heads/main\ncommitter QA <qa@example.invalid> 1700000000 +0000\ndata 3\n{n:03}\nM 100644 inline stable\ndata 3\n{n:03}\n"
            ));
            if n == 101 {
                input.push_str("R before after\n\n");
            } else {
                input.push_str(&format!("M 100644 inline before\ndata 3\n{n:03}\n\n"));
            }
        }
        let args = strings(&["fast-import", "--quiet"]);
        git_graph::run_command(
            super::super::git::git_cmd(repo.path()).args(&args),
            repo.path(),
            &args,
            1024,
            None,
            Some(input.as_bytes()),
        )
        .unwrap();
        for (name, old) in [("stable", "stable"), ("after", "before")] {
            let first = read(&repo.root, name, None, 0, None).unwrap();
            assert!(first.has_more);
            assert_eq!(first.entries.len(), 100);
            let last = read(&repo.root, name, Some(&first.anchor), 100, None).unwrap();
            assert!(!last.has_more);
            assert_eq!(last.entries.len(), 2);
            for (n, entry) in first.entries.iter().chain(&last.entries).enumerate() {
                assert_eq!(entry.subject, format!("{:03}", 101 - n));
                assert_eq!(entry.path, if n == 0 { name } else { old });
            }
        }
    }

    #[test]
    fn skips_directory_only_changes_and_counts_each_file_replacement_once() {
        let repo = super::super::git_test_repo::TestRepo::new();
        let rel = "same [name]";
        let child = "same [name]/child";
        repo.write(rel, "initial");
        let original = repo.commit("original");
        std::fs::remove_file(repo.root.join(rel)).unwrap();
        std::fs::create_dir(repo.root.join(rel)).unwrap();
        repo.write(child, "first");
        let removed = repo.commit("directory");
        repo.write(child, "second");
        let changed = repo.commit("directory only");
        std::fs::remove_dir_all(repo.root.join(rel)).unwrap();
        repo.write(rel, "final");
        let latest = repo.commit("file");
        for (name, commits) in [
            (rel, vec![latest.as_str(), &removed, &original]),
            (child, vec![latest.as_str(), &changed, &removed]),
        ] {
            for skip in 0..=commits.len() {
                let page = read(&repo.root, name, None, skip, None).unwrap();
                let shas: Vec<_> = page.entries.iter().map(|e| e.sha.as_str()).collect();
                assert_eq!(shas, commits[skip..]);
            }
        }
    }
}

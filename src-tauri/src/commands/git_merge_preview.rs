//! Predict a two-head merge without touching refs, index, worktree or the repository object store.
use super::{git::git_cmd, git_graph};
use crate::{
    error::{AppError, AppResult},
    state::AppState,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State, Window};
use uuid::Uuid;

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Preview {
    Included,
    FastForward,
    FastForwardOnly,
    Clean,
    Conflicts { count: usize, paths: Vec<String> },
    Unavailable,
}

fn cache(app: &AppHandle) -> AppResult<PathBuf> {
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(|_| AppError::c("git.readFailed"))?
        .join("merge-previews"))
}

// The single-instance app keeps its own scratch area. A forced termination can skip Drop.
fn leftovers(base: &Path) -> Vec<Objects> {
    if base.is_symlink() {
        return vec![];
    }
    let Ok(entries) = fs::read_dir(base) else {
        return vec![];
    };
    let mut pending = vec![];
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && Uuid::parse_str(&entry.file_name().to_string_lossy()).is_ok()
        {
            pending.push(Objects(entry.path()));
        }
    }
    pending
}

pub fn sweep(app: &AppHandle) {
    let Ok(base) = cache(app) else { return };
    // Snapshot before opening windows, then remove only these old directories off the UI thread.
    let pending = leftovers(&base);
    if !pending.is_empty() {
        drop(std::thread::spawn(move || drop(pending)));
    }
}

pub fn shutdown(app: &AppHandle) {
    let state = app.state::<AppState>();
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let mut pending = false;
        for ((_, id), job) in &state.git_reads.lock().active {
            if id.starts_with("merge-preview:") {
                job.cancel.store(true, Ordering::Relaxed);
                pending = true;
            }
        }
        if !pending || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if let Ok(base) = cache(app) {
        drop(leftovers(&base))
    }
}

struct Objects(PathBuf);

impl Objects {
    fn create(base: &Path) -> AppResult<Self> {
        fs::create_dir_all(base)?;
        if base.is_symlink() {
            return Err(AppError::c("git.readFailed"));
        }
        let path = base.join(Uuid::new_v4().to_string());
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("Could not remove merge preview objects: {error}");
            }
        }
    }
}

fn parse(bytes: &[u8]) -> AppResult<Preview> {
    // --stdin emits status, tree id, NUL-delimited paths and a final empty record.
    let mut fields = bytes.split(|byte| *byte == 0);
    let status = fields.next();
    let tree = fields.next().unwrap_or_default();
    git_graph::valid_sha(&String::from_utf8_lossy(tree))?;
    let mut count = 0;
    let mut paths = vec![];
    for field in fields {
        if field.is_empty() {
            break;
        }
        count += 1;
        if paths.len() < 20 {
            paths.push(String::from_utf8_lossy(field).into_owned());
        }
    }
    Ok(match status {
        Some([b'1']) if count == 0 => Preview::Clean,
        Some([b'0']) if count > 0 => Preview::Conflicts { count, paths },
        _ => Preview::Unavailable,
    })
}

fn preview(
    root: &str,
    kind: &str,
    name: &str,
    base: &Path,
    cancel: &AtomicBool,
) -> AppResult<Preview> {
    let deadline = Instant::now() + Duration::from_secs(6);
    let run = |args: &[&str], input: Option<&[u8]>, objects: Option<(&Path, &str)>| {
        if cancel.load(Ordering::Relaxed) {
            return Err(AppError::c("git.readCancelled"));
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return Err(AppError::c("git.readTimeout"));
        };
        let mut cmd = git_cmd(root);
        cmd.env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .args(["-c", "core.fsmonitor=false"]);
        if let Some((scratch, original)) = objects {
            // No alternates path list: colons (macOS) and semicolons (Windows) are legal in paths.
            fs::create_dir(scratch.join("info"))?;
            fs::write(scratch.join("info/alternates"), format!("{original}\n"))?;
            cmd.env("GIT_OBJECT_DIRECTORY", scratch);
        }
        cmd.args(args);
        git_graph::run_command_timeout(
            &mut cmd,
            root,
            &git_graph::strings(args),
            git_graph::profile(true).output_bytes,
            Some(cancel),
            input,
            left.as_secs().max(1),
        )
    };
    let read = |args: &[&str]| run(args, None, None);
    let source = match kind {
        "commit" => {
            git_graph::valid_sha(name)?;
            name.to_owned()
        }
        "local" | "remote" if !name.is_empty() && name.len() <= 1024 && !name.starts_with('-') => {
            let path = if kind == "local" {
                format!("refs/heads/{name}")
            } else {
                format!("refs/remotes/{name}")
            };
            read(&["check-ref-format", &path])?;
            path
        }
        _ => return Err(AppError::c("git.invalidBranch")),
    };
    let args = read(&[
        "rev-parse",
        "--is-inside-work-tree",
        "--path-format=absolute",
        "--git-path",
        "objects",
        "HEAD^{commit}",
        &format!("{source}^{{commit}}"),
    ])?;
    let text = std::str::from_utf8(&args).map_err(|_| AppError::c("git.readFailed"))?;
    let lines: Vec<_> = text.lines().collect();
    let ["true", original, head, tip] = lines.as_slice() else {
        return Ok(Preview::Unavailable);
    };
    git_graph::valid_sha(head)?;
    git_graph::valid_sha(tip)?;
    if !Path::new(original).is_absolute() {
        return Ok(Preview::Unavailable);
    }
    let common = read(&["merge-base", head, tip])?;
    let ancestor = String::from_utf8_lossy(&common);
    if ancestor.trim() == *tip {
        return Ok(Preview::Included);
    }
    let names = read(&["config", "--includes", "--name-only", "-z", "--list"])?;
    let mut ff = String::new();
    for key in names.split(|b| *b == 0) {
        // A preview must never invoke configured merge drivers or content filters.
        if (key.starts_with(b"merge.") && key.ends_with(b".driver"))
            || key == b"merge.renormalize"
            || (key.starts_with(b"branch.") && key.ends_with(b".mergeoptions"))
        {
            return Ok(Preview::Unavailable);
        }
        if key == b"merge.ff" && ff.is_empty() {
            ff = String::from_utf8_lossy(&read(&["config", "--get", "merge.ff"])?)
                .trim()
                .to_ascii_lowercase();
        }
    }
    if ancestor.trim() == *head {
        return Ok(if matches!(ff.as_str(), "no" | "false" | "off" | "0") {
            Preview::Clean
        } else {
            Preview::FastForward
        });
    }
    if ff == "only" {
        return Ok(Preview::FastForwardOnly);
    }
    let objects = Objects::create(base)?;
    let output = run(
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            "--stdin",
        ],
        Some(format!("{head} {tip}\n").as_bytes()),
        Some((&objects.0, original)),
    )?;
    parse(&output)
}

#[tauri::command(async)]
pub fn git_merge_preview(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    kind: String,
    name: String,
) -> AppResult<Preview> {
    if !request_id.starts_with("merge-preview:") {
        return Err(AppError::c("git.invalidQuery"));
    }
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    let guard = git_graph::register_read_job(&state, &window, &root, &request_id)?;
    preview(
        &root,
        &kind,
        &name,
        &cache(window.app_handle())?,
        &guard.job.cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::git_test_repo::TestRepo;

    #[test]
    fn predicts_both_directions_and_isolates_objects_and_conflicts() {
        let repo = TestRepo::new();
        let base = repo.root.join(".git/test-cache");
        let cancel = AtomicBool::new(false);
        let read = |kind, name| preview(repo.path(), kind, name, &base, &cancel).unwrap();
        repo.write("file", "base");
        let parent = repo.commit("base");
        repo.git(&["checkout", "-qb", "feature"]);
        repo.write("file", "feature");
        let feature = repo.commit("incoming");
        assert_eq!(read("local", "main"), Preview::Included);
        repo.git(&["checkout", "-q", "main"]);
        repo.git(&["tag", "feature", &parent]);
        repo.git(&["update-ref", "refs/remotes/origin/feature", &feature]);
        assert_eq!(read("local", "feature"), Preview::FastForward);
        assert_eq!(read("remote", "origin/feature"), Preview::FastForward);
        repo.git(&["config", "merge.ff", "false"]);
        assert_eq!(read("commit", &feature), Preview::Clean);
        assert!(!base.exists());
        repo.write("other", "local");
        repo.commit("unrelated change");
        let count = repo.git(&["count-objects", "-v"]);
        assert_eq!(read("local", "feature"), Preview::Clean);
        assert_eq!(repo.git(&["count-objects", "-v"]), count);
        repo.write("file", "local");
        let head = repo.commit("conflicting change");
        repo.write("other", "uncommitted");
        let before = repo.git(&["status", "--porcelain=v2", "--branch"]);
        let count = repo.git(&["count-objects", "-v"]);
        for (kind, name) in [
            ("commit", feature.as_str()),
            ("local", "feature"),
            ("remote", "origin/feature"),
        ] {
            assert_eq!(
                read(kind, name),
                Preview::Conflicts {
                    count: 1,
                    paths: vec!["file".into()]
                }
            );
            assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        }
        assert_eq!(repo.git(&["rev-parse", "HEAD"]).trim(), head);
        assert_eq!(repo.git(&["count-objects", "-v"]), count);
        assert_eq!(repo.git(&["status", "--porcelain=v2", "--branch"]), before);
        repo.git(&["config", "merge.ff", "only"]);
        assert_eq!(read("commit", &feature), Preview::FastForwardOnly);
        repo.git(&["config", "--unset", "merge.ff"]);
        repo.git(&["config", "merge.preview.driver", "false"]);
        assert_eq!(read("local", "feature"), Preview::Unavailable);
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        for (kind, name) in [
            ("commit", "HEAD"),
            ("local", "--all"),
            ("remote", "other~1"),
            ("unknown", "main"),
        ] {
            assert!(preview(repo.path(), kind, name, &base, &cancel).is_err());
        }
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            preview(repo.path(), "local", "feature", &base, &cancel)
                .unwrap_err()
                .code,
            "git.readCancelled"
        );
    }

    #[test]
    fn stale_cleanup_does_not_touch_new_jobs_or_unknown_directories() {
        let repo = TestRepo::new();
        let base = repo.root.join(".git/test-merge-cache");
        let old = base.join(Uuid::new_v4().to_string());
        let unknown = base.join("keep");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&unknown).unwrap();
        fs::write(old.join("temp"), b"partial").unwrap();
        let stale = leftovers(&base);
        let active = Objects::create(&base).unwrap();
        drop(stale);
        assert!(!old.exists());
        assert!(active.0.exists() && unknown.exists());
        drop(active);
        assert_eq!(fs::read_dir(base).unwrap().count(), 1);
    }

    #[test]
    fn preview_only_retains_a_bounded_list_of_conflicting_paths() {
        let paths = (0..55)
            .map(|n| format!("folder/{n} another name\0"))
            .collect::<String>();
        let data = format!("0\0{}\0{paths}\0", "a".repeat(40));
        let Preview::Conflicts { count, paths } = parse(data.as_bytes()).unwrap() else {
            panic!("expected conflicts")
        };
        assert_eq!(count, 55);
        assert_eq!(paths.len(), 20);
        assert_eq!(paths[0], "folder/0 another name");
        assert!(parse(b"1\0invalid\0\0").is_err());
    }
}

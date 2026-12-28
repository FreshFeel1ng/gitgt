//! Code history is a user-initiated read. Normal graph refreshes never scan blobs.
use super::git_graph::{read_graph_page, read_job, GitReadJob, GraphPage, GraphQuery};
use crate::{
    error::{AppError, AppResult},
    state::AppState,
};
use std::sync::Arc;
use tauri::{State, Window};

fn page(
    root: &str,
    mut query: GraphQuery,
    regex: bool,
    job: &Arc<GitReadJob>,
) -> AppResult<GraphPage> {
    if !matches!(query.scope.as_str(), "all" | "local" | "current" | "branch")
        || query.search.trim().is_empty()
        || query.search.len() > 512
        || query.search.contains('\0')
        || query.offset > 10_000_000
        || (query.offset != 0 && query.snapshot.is_none())
    {
        return Err(AppError::c("git.invalidQuery"));
    }
    let flag = if regex { "-G" } else { "-S" };
    query.pickaxe = Some(format!("{flag}{}", std::mem::take(&mut query.search)));
    query.limit = 10;
    query.ascending = false;
    query.include_layout_seed = false;
    read_graph_page(root, query, job)
}

#[tauri::command(async)]
pub fn git_code_search(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    query: GraphQuery,
    regex: bool,
) -> AppResult<GraphPage> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    let guard = read_job(&state, &window, &root, &request_id)?;
    page(&root, query, regex, &guard.job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::git_test_repo::TestRepo;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn code_pages_follow_matches_and_never_mix_branches_or_snapshots() {
        let repo = TestRepo::new();
        let job = Arc::new(GitReadJob {
            owner: String::new(),
            root: repo.path().to_owned(),
            cancel: AtomicBool::new(false),
        });
        let mut hits = Vec::new();
        for i in 0..12 {
            repo.write("file", if i % 2 == 0 { "a.b\n" } else { "axb\n" });
            hits.push(repo.commit("code change"));
            repo.write("other", &i.to_string());
            repo.commit("a.b only in the message");
        }
        repo.git(&["checkout", "-qb", "topic"]);
        repo.write("other", "a.b");
        repo.commit("off branch");
        hits.reverse();
        let find = |text: &str, regex: bool, offset: usize, snapshot: Option<&str>| {
            let query = serde_json::from_value(serde_json::json!({
                "scope":"branch","branch":"main","remote":false,"ascending":true,
                "search":text,"offset":offset,"limit":200,"snapshot":snapshot,"light":true,
                "includeLayoutSeed":true
            }))
            .unwrap();
            page(repo.path(), query, regex, &job)
        };
        let first = find("a.b", false, 0, None).unwrap();
        assert!(first.has_more && first.total.is_none() && first.layout_seed.is_none());
        let last = find("a.b", false, 10, Some(&first.snapshot)).unwrap();
        assert_eq!(
            (first.commits.len(), last.commits.len(), last.has_more),
            (10, 2, false)
        );
        assert_eq!(
            first
                .commits
                .into_iter()
                .chain(last.commits)
                .map(|c| c.sha)
                .collect::<Vec<_>>(),
            hits
        );
        assert!(find("a[.]b", false, 0, None).unwrap().commits.is_empty());
        assert_eq!(
            find("a[.]b", true, 0, None).unwrap().commits[0].sha,
            hits[0]
        );
        assert!(find("  ", false, 0, None).is_err());
        assert!(find("a.b", false, 10, None).is_err());
        repo.git(&["branch", "new-ref"]);
        assert_eq!(
            find("a.b", false, 10, Some(&first.snapshot))
                .err()
                .unwrap()
                .code,
            "git.graphChanged"
        );
        job.cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            find("a.b", false, 0, None).err().unwrap().code,
            "git.readCancelled"
        );
    }
}

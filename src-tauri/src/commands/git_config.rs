use super::{
    git::{run_text_with_timeout, run_with_timeout, NET_TIMEOUT},
    git_graph::{limits, run_command_timeout, strings},
    git_ui::{validate_identity, GitIdentity},
};
use crate::{
    error::{AppError, AppResult},
    proc,
    state::AppState,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, State};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPreferences {
    pub merge_auto_commit: bool,
    pub merge_log: bool,
    pub merge_no_ff: bool,
    pub pull_rebase: bool,
    pub fetch_all_remotes: bool,
    pub fetch_prune: bool,
    pub fetch_tags: bool,
    pub refresh_fetch_all: bool,
    pub auto_refresh: bool,
    pub background_fetch: bool,
    pub disable_submodule_recursion: bool,
}
impl Default for GitPreferences {
    fn default() -> Self {
        static DEFAULTS: std::sync::OnceLock<GitPreferences> = std::sync::OnceLock::new();
        DEFAULTS
            .get_or_init(|| {
                serde_json::from_str(include_str!(
                    "../../../src/features/git/lib/gitPreferenceDefaults.json"
                ))
                .expect("checked-in Git preference defaults")
            })
            .clone()
    }
}
static CACHE: parking_lot::Mutex<Option<GitPreferences>> = parking_lot::Mutex::new(None);
// Native preference cache is bounded; UI/store entries live only for open roots.
const PROJECT_CACHE_LIMIT: usize = 16;
static PROJECT_CACHE: parking_lot::Mutex<VecDeque<(String, GitPreferences)>> =
    parking_lot::Mutex::new(VecDeque::new());
static WRITE_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
pub(super) fn cached() -> GitPreferences {
    CACHE.lock().clone().unwrap_or_default()
}
pub(super) fn cached_for(root: &str) -> GitPreferences {
    PROJECT_CACHE
        .lock()
        .iter()
        .find(|entry| entry.0 == root)
        .map(|entry| entry.1.clone())
        .unwrap_or_else(cached)
}
pub(crate) fn clear_root(root: &str) {
    PROJECT_CACHE.lock().retain(|entry| entry.0 != root);
}
fn store_project(root: &str, value: &GitPreferences) {
    let mut entries = PROJECT_CACHE.lock();
    entries.retain(|entry| entry.0 != root);
    entries.push_front((root.to_owned(), value.clone()));
    entries.truncate(PROJECT_CACHE_LIMIT);
}
fn global_git(args: &[&str], file: Option<&Path>) -> AppResult<(bool, String)> {
    context_git(args, file, None)
}
fn context_git(
    args: &[&str],
    file: Option<&Path>,
    root: Option<&str>,
) -> AppResult<(bool, String)> {
    let mut command = proc::command("git");
    if let Some(root) = root {
        command.args(["-C", root]);
    }
    command.args(args);
    if let Some(file) = file {
        command.env("GIT_CONFIG_GLOBAL", file);
    }
    // Repeated settings and includes can fill the pipe before Git exits.
    match run_command_timeout(
        &mut command,
        root.unwrap_or_default(),
        &strings(args),
        limits().structured_bytes,
        None,
        None,
        20,
    ) {
        Ok(bytes) => Ok((true, String::from_utf8_lossy(&bytes).trim().to_owned())),
        Err(mut error) if error.params.contains_key("exitCode") => {
            Ok((false, error.params.remove("message").unwrap_or_default()))
        }
        Err(error) => Err(error),
    }
}
#[cfg(test)]
fn value(key: &str, file: Option<&Path>) -> AppResult<String> {
    let (ok, text) = global_git(&["config", "--global", "--get", key], file)?;
    Ok(if ok { text } else { String::new() })
}
fn truth(value: &str, fallback: bool) -> bool {
    match value {
        "true" | "yes" | "on" | "1" => true,
        "false" | "no" | "off" | "0" => false,
        "" => false,
        other => other.parse::<i32>().map(|v| v != 0).unwrap_or(fallback),
    }
}
const PREFERENCE_KEYS: &str = "^(merge\\.(log|ff)|pull\\.rebase|fetch\\.prune|submodule\\.recurse|gitgt\\.(mergeautocommit|refreshfetchall|autorefresh|backgroundfetch|disablesubmodulerecursion|fetchallremotes|fetchtags))$";
fn config_values(file: Option<&Path>, root: Option<&str>) -> AppResult<HashMap<String, String>> {
    let args = if root.is_some() {
        vec!["config", "--null", "--get-regexp", PREFERENCE_KEYS]
    } else {
        vec![
            "config",
            "--global",
            "--includes",
            "--null",
            "--get-regexp",
            PREFERENCE_KEYS,
        ]
    };
    let (ok, text) = context_git(&args, file, root)?;
    if !ok && !text.is_empty() {
        return Err(AppError::new(text));
    }
    Ok(text
        .split_terminator('\0')
        .map(|entry| {
            // Git encodes a bare key (true) without a separator, but an
            // explicitly empty value (false) with a trailing newline.
            let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
            (key.to_ascii_lowercase(), value.to_ascii_lowercase())
        })
        .collect())
}
fn from_values(values: &HashMap<String, String>, fallback: &GitPreferences) -> GitPreferences {
    let boolean = |key: &str, default: bool| {
        values
            .get(key)
            .map(|value| truth(value, default))
            .unwrap_or(default)
    };
    GitPreferences {
        merge_auto_commit: boolean("gitgt.mergeautocommit", fallback.merge_auto_commit),
        merge_log: boolean("merge.log", fallback.merge_log),
        merge_no_ff: values
            .get("merge.ff")
            .map(|value| value != "only" && !truth(value, true))
            .unwrap_or(fallback.merge_no_ff),
        pull_rebase: values
            .get("pull.rebase")
            .map(|value| {
                matches!(value.as_str(), "merges" | "preserve" | "interactive")
                    || truth(value, false)
            })
            .unwrap_or(fallback.pull_rebase),
        auto_refresh: boolean("gitgt.autorefresh", fallback.auto_refresh),
        fetch_all_remotes: boolean("gitgt.fetchallremotes", fallback.fetch_all_remotes),
        fetch_prune: boolean("fetch.prune", fallback.fetch_prune),
        fetch_tags: boolean("gitgt.fetchtags", fallback.fetch_tags),
        refresh_fetch_all: boolean("gitgt.refreshfetchall", fallback.refresh_fetch_all),
        background_fetch: boolean("gitgt.backgroundfetch", fallback.background_fetch),
        disable_submodule_recursion: if values.contains_key("gitgt.disablesubmodulerecursion") {
            boolean(
                "gitgt.disablesubmodulerecursion",
                fallback.disable_submodule_recursion,
            )
        } else {
            values
                .get("submodule.recurse")
                .map(|value| !truth(value, true))
                .unwrap_or(fallback.disable_submodule_recursion)
        },
    }
}
fn read_preferences(file: Option<&Path>) -> AppResult<GitPreferences> {
    let values = config_values(file, None)?;
    Ok(from_values(&values, &GitPreferences::default()))
}
pub(super) fn load_project(root: &str) -> AppResult<GitPreferences> {
    let value = from_values(
        &config_values(None, Some(root))?,
        &GitPreferences::default(),
    );
    store_project(root, &value);
    Ok(value)
}
#[tauri::command(async)]
pub fn git_project_preferences(
    state: State<'_, AppState>,
    root: String,
) -> AppResult<GitPreferences> {
    let root = state.authorize(&root)?;
    load_project(&root.to_string_lossy())
}
#[tauri::command(async)]
pub fn git_set_project_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    changes: HashMap<String, bool>,
) -> AppResult<GitPreferences> {
    let _write = crate::state::begin_git_write()?;
    let root = state.authorize(&root)?;
    let root = root.to_string_lossy();
    let _guard = WRITE_LOCK.lock();
    let entries = changes
        .iter()
        .map(|(key, value)| option(key, *value))
        .collect::<AppResult<Vec<_>>>()?;
    for (key, value) in entries {
        let (ok, text) = context_git(&["config", "--local", key, value], None, Some(&root))?;
        if !ok {
            return Err(AppError::new(text));
        }
    }
    let value = load_project(&root)?;
    let _ = app.emit("git:config-changed", ());
    Ok(value)
}
fn option(key: &str, enabled: bool) -> AppResult<(&'static str, &'static str)> {
    let (key, value) = match key {
        "mergeAutoCommit" => ("gitgt.mergeAutoCommit", enabled),
        "mergeLog" => ("merge.log", enabled),
        "mergeNoFf" => ("merge.ff", !enabled),
        "pullRebase" => ("pull.rebase", enabled),
        "fetchAllRemotes" => ("gitgt.fetchAllRemotes", enabled),
        "fetchPrune" => ("fetch.prune", enabled),
        "fetchTags" => ("gitgt.fetchTags", enabled),
        "refreshFetchAll" => ("gitgt.refreshFetchAll", enabled),
        "autoRefresh" => ("gitgt.autoRefresh", enabled),
        "backgroundFetch" => ("gitgt.backgroundFetch", enabled),
        "disableSubmoduleRecursion" => ("gitgt.disableSubmoduleRecursion", enabled),
        _ => return Err(AppError::c("git.invalidPreference")),
    };
    Ok((key, if value { "true" } else { "false" }))
}
/// Remember only choices differing from the effective project/global defaults.
/// Existing Git modes and unrelated preferences remain unchanged unless explicitly edited.
pub(super) fn remember_project_options(root: &str, changes: &[(&str, bool)]) -> AppResult<()> {
    let _guard = WRITE_LOCK.lock();
    let preferences = serde_json::to_value(load_project(root)?)
        .map_err(|error| AppError::new(error.to_string()))?;
    for (key, value) in changes {
        if preferences.get(*key).and_then(serde_json::Value::as_bool) == Some(*value) {
            continue;
        }
        let (key, value) = option(key, *value)?;
        let (ok, text) = context_git(&["config", "--local", key, value], None, Some(root))?;
        if !ok {
            return Err(AppError::new(text));
        }
    }
    load_project(root)?;
    Ok(())
}
#[tauri::command(async)]
pub fn git_preferences() -> AppResult<GitPreferences> {
    let value = read_preferences(None)?;
    *CACHE.lock() = Some(value.clone());
    PROJECT_CACHE.lock().clear();
    Ok(value)
}
#[tauri::command(async)]
pub fn git_set_preferences(
    app: AppHandle,
    changes: HashMap<String, bool>,
) -> AppResult<GitPreferences> {
    let _write = crate::state::begin_git_write()?;
    let _guard = WRITE_LOCK.lock();
    let entries = changes
        .iter()
        .map(|(key, value)| option(key, *value))
        .collect::<AppResult<Vec<_>>>()?;
    for (key, value) in entries {
        let (ok, text) = global_git(&["config", "--global", key, value], None)?;
        if !ok {
            return Err(AppError::new(text));
        }
    }
    let value = read_preferences(None)?;
    *CACHE.lock() = Some(value.clone());
    PROJECT_CACHE.lock().clear();
    let _ = app.emit("git:config-changed", ());
    Ok(value)
}
#[derive(Serialize)]
pub struct GitRemote {
    pub name: String,
    pub url: String,
}
pub(super) fn remotes(root: &str) -> AppResult<Vec<GitRemote>> {
    let (ok, names) = run_text_with_timeout(root, &["remote"])?;
    if !ok {
        return Err(AppError::new(names));
    }
    let mut result = Vec::new();
    for name in names.lines() {
        let (ok, url) = run_text_with_timeout(root, &["remote", "get-url", "--", name])?;
        if ok {
            result.push(GitRemote {
                name: name.to_owned(),
                url: url.trim().to_owned(),
            });
        }
    }
    Ok(result)
}
#[tauri::command(async)]
pub fn git_remotes(state: State<'_, AppState>, root: String) -> AppResult<Vec<GitRemote>> {
    let root = state.authorize(&root)?;
    remotes(&root.to_string_lossy())
}
fn check_remote(root: &str, name: &str) -> AppResult<()> {
    if name.is_empty()
        || name.starts_with('-')
        || !run_text_with_timeout(
            root,
            &["check-ref-format", &format!("refs/remotes/{name}/probe")],
        )?
        .0
    {
        return Err(AppError::c("git.invalidRemote"));
    }
    Ok(())
}
#[tauri::command(async)]
pub fn git_set_remote(
    state: State<'_, AppState>,
    root: String,
    old_name: Option<String>,
    name: String,
    url: String,
) -> AppResult<()> {
    let _write = crate::state::begin_git_write()?;
    let root = state.authorize(&root)?;
    let root = root.to_string_lossy();
    check_remote(&root, &name)?;
    if url.trim().is_empty() || url.contains(['\0', '\n', '\r']) || url.trim().starts_with("ext::")
    {
        return Err(AppError::c("git.invalidRemote"));
    }
    let args = if let Some(old) = &old_name {
        check_remote(&root, old)?;
        if old != &name {
            let (ok, text) =
                run_with_timeout(&root, &["remote", "rename", "--", old, &name], NET_TIMEOUT)?;
            if !ok {
                return Err(AppError::new(text));
            }
        }
        vec!["remote", "set-url", "--", name.as_str(), url.trim()]
    } else {
        vec!["remote", "add", "--", name.as_str(), url.trim()]
    };
    let (ok, text) = run_with_timeout(&root, &args, NET_TIMEOUT)?;
    if !ok {
        return Err(AppError::new(text));
    }
    Ok(())
}
#[tauri::command(async)]
pub fn git_remove_remote(state: State<'_, AppState>, root: String, name: String) -> AppResult<()> {
    let _write = crate::state::begin_git_write()?;
    let root = state.authorize(&root)?;
    let root = root.to_string_lossy();
    check_remote(&root, &name)?;
    let (ok, text) = run_with_timeout(&root, &["remote", "remove", "--", &name], NET_TIMEOUT)?;
    if !ok {
        return Err(AppError::new(text));
    }
    Ok(())
}
#[tauri::command(async)]
pub fn git_set_identity(
    app: AppHandle,
    state: State<'_, AppState>,
    root: Option<String>,
    use_global: bool,
    identity: Option<GitIdentity>,
) -> AppResult<()> {
    let _write = crate::state::begin_git_write()?;
    let _guard = WRITE_LOCK.lock();
    if let Some(identity) = &identity {
        validate_identity(identity)?;
    }
    if let Some(root) = root {
        let root = state.authorize(&root)?;
        let root = root.to_string_lossy();
        if use_global {
            for key in ["user.name", "user.email"] {
                let _ = run_text_with_timeout(&root, &["config", "--local", "--unset-all", key])?;
            }
        } else {
            let identity = identity.ok_or_else(|| AppError::c("git.invalidIdentity"))?;
            for (key, value) in [
                ("user.name", identity.name.as_str()),
                ("user.email", identity.email.as_str()),
            ] {
                let (ok, text) = run_text_with_timeout(&root, &["config", "--local", key, value])?;
                if !ok {
                    return Err(AppError::new(text));
                }
            }
        }
        let (ok, text) = run_text_with_timeout(
            &root,
            &[
                "config",
                "--local",
                "gitgt.useGlobalIdentity",
                if use_global { "true" } else { "false" },
            ],
        )?;
        if !ok {
            return Err(AppError::new(text));
        }
    } else {
        let identity = identity.ok_or_else(|| AppError::c("git.invalidIdentity"))?;
        for (key, value) in [
            ("user.name", identity.name.as_str()),
            ("user.email", identity.email.as_str()),
        ] {
            let (ok, text) = global_git(&["config", "--global", key, value], None)?;
            if !ok {
                return Err(AppError::new(text));
            }
        }
    }
    let _ = app.emit("git:config-changed", ());
    Ok(())
}
pub(super) fn global_path() -> AppResult<PathBuf> {
    if let Some(path) = std::env::var_os("GIT_CONFIG_GLOBAL") {
        return Ok(PathBuf::from(path));
    }
    if let Ok((true, paths)) = global_git(&["var", "GIT_CONFIG_GLOBAL"], None) {
        let paths: Vec<_> = paths.lines().map(PathBuf::from).collect();
        if let Some(path) = paths.iter().find(|path| path.exists()) {
            return Ok(path.clone());
        }
        if let Some(path) = paths.first() {
            return Ok(path.clone());
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or_else(|| AppError::c("git.configUnavailable"))?;
    let home = PathBuf::from(home);
    let primary = home.join(".gitconfig");
    let secondary = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("git/config");
    Ok(if primary.exists() || !secondary.exists() {
        primary
    } else {
        secondary
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_preferences_use_product_defaults_without_writing_config() {
        let path = std::env::temp_dir().join(format!(
            "gitgt-default-git-{}-{:?}.config",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, "[alias]\n custom = status -sb\n").unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        let preferences = read_preferences(Some(&path)).unwrap();
        assert_eq!(
            serde_json::to_value(preferences).unwrap(),
            serde_json::json!({
                "mergeAutoCommit": true,
                "mergeLog": true,
                "mergeNoFf": false,
                "pullRebase": true,
                "fetchAllRemotes": true,
                "fetchPrune": false,
                "fetchTags": false,
                "refreshFetchAll": true,
                "autoRefresh": true,
                "backgroundFetch": true,
                "disableSubmoduleRecursion": false,
            })
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn project_choices_override_inherited_global_options_without_rewriting_them() {
        let repo = super::super::git_test_repo::TestRepo::new();
        let global = repo.root.join("isolated-global");
        let contents = "[fetch]\n prune = true\n[gitgt]\n fetchAllRemotes = false\n refreshFetchAll = false\n[merge]\n log = 25\n[pull]\n rebase = merges\n";
        std::fs::write(&global, contents).unwrap();
        let inherited = from_values(
            &config_values(Some(&global), Some(repo.path())).unwrap(),
            &GitPreferences::default(),
        );
        assert!(inherited.fetch_prune && inherited.merge_log && inherited.pull_rebase);
        assert!(!inherited.fetch_all_remotes);
        assert!(!inherited.refresh_fetch_all);
        repo.git(&["config", "--local", "fetch.prune", "false"]);
        repo.git(&["config", "--local", "gitgt.fetchAllRemotes", "true"]);
        let (key, value) = option("refreshFetchAll", true).unwrap();
        repo.git(&["config", "--local", key, value]);
        let chosen = from_values(
            &config_values(Some(&global), Some(repo.path())).unwrap(),
            &GitPreferences::default(),
        );
        assert!(!chosen.fetch_prune);
        assert!(chosen.fetch_all_remotes && chosen.merge_log && chosen.pull_rebase);
        assert!(chosen.refresh_fetch_all);
        assert_eq!(std::fs::read_to_string(&global).unwrap(), contents);
    }

    #[test]
    fn global_preferences_preserve_non_boolean_modes_and_unrelated_records() {
        let path = std::env::temp_dir().join(format!(
            "gitgt-global-git-{}-{:?}.config",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, "[merge]\n ff = only\n log = 25\n[pull]\n rebase = merges\n[alias]\n custom = status -sb\n[gitgt]\n autoRefresh = false\n").unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        let preferences = read_preferences(Some(&path)).unwrap();
        assert!(preferences.merge_log && preferences.pull_rebase);
        assert!(!preferences.merge_no_ff && !preferences.auto_refresh);
        assert!(preferences.background_fetch && preferences.refresh_fetch_all);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let (key, value) = option("backgroundFetch", false).unwrap();
        assert!(
            global_git(&["config", "--global", key, value], Some(&path))
                .unwrap()
                .0
        );
        assert!(!read_preferences(Some(&path)).unwrap().background_fetch);
        let (key, setting) = option("refreshFetchAll", false).unwrap();
        assert!(
            global_git(&["config", "--global", key, setting], Some(&path))
                .unwrap()
                .0
        );
        let updated = read_preferences(Some(&path)).unwrap();
        assert!(!updated.refresh_fetch_all && updated.fetch_all_remotes);
        assert_eq!(super::value("merge.ff", Some(&path)).unwrap(), "only");
        assert_eq!(super::value("merge.log", Some(&path)).unwrap(), "25");
        assert_eq!(super::value("pull.rebase", Some(&path)).unwrap(), "merges");
        assert_eq!(
            super::value("alias.custom", Some(&path)).unwrap(),
            "status -sb"
        );
        assert!(option("core.hooksPath", true).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn config_drains_large_outputs_and_obeys_git_boolean_syntax() {
        let repo = super::super::git_test_repo::TestRepo::new();
        let global = repo.root.join("isolated-global");
        let contents = format!(
            "[gitgt]\n{} refreshFetchAll = FALSE\n backgroundFetch =\n disableSubmoduleRecursion\n[pull]\n rebase = YeS\n",
            " refreshFetchAll = true\n".repeat(10_000)
        );
        std::fs::write(&global, &contents).unwrap();
        for root in [None, Some(repo.path())] {
            let values = config_values(Some(&global), root).unwrap();
            let settings = from_values(&values, &GitPreferences::default());
            assert!(!settings.refresh_fetch_all && !settings.background_fetch);
            assert!(settings.disable_submodule_recursion && settings.pull_rebase);
        }
        assert_eq!(std::fs::read_to_string(&global).unwrap(), contents);
    }

    #[test]
    fn explicit_git_preferences_override_defaults_in_both_directions() {
        let values = HashMap::from([
            ("gitgt.mergeautocommit".into(), "false".into()),
            ("merge.log".into(), "false".into()),
            ("merge.ff".into(), "false".into()),
            ("pull.rebase".into(), "false".into()),
            ("gitgt.autorefresh".into(), "true".into()),
            ("gitgt.backgroundfetch".into(), "false".into()),
            ("gitgt.disablesubmodulerecursion".into(), "true".into()),
        ]);
        let preferences = from_values(&values, &GitPreferences::default());
        assert!(
            !preferences.merge_auto_commit && !preferences.merge_log && !preferences.pull_rebase
        );
        assert!(!preferences.background_fetch);
        assert!(
            preferences.merge_no_ff
                && preferences.auto_refresh
                && preferences.disable_submodule_recursion
        );
    }
}

//! GitHub repository discovery through the user's existing GitHub CLI sign-in.
//!
//! GitGT never reads, stores or forwards GitHub tokens here. Every request uses fixed `gh`
//! argument arrays; the active account is whatever `gh` is already signed in as.
use crate::{
    error::{AppError, AppResult},
    proc,
};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

pub(super) const GITHUB_HOST: &str = "github.com";
pub(super) const GITHUB_REPOSITORY_LIMIT: usize = 200;
const GH_TIMEOUT: Duration = Duration::from_secs(30);
const GH_STDOUT_LIMIT: usize = 8 * 1024 * 1024;
const GH_STDERR_LIMIT: usize = 64 * 1024;
const REPO_JSON_FIELDS: &str = "nameWithOwner,name,owner,description,url,isPrivate,isFork,isArchived,visibility,updatedAt,pushedAt,primaryLanguage,defaultBranchRef";

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepository {
    pub name_with_owner: String,
    pub name: String,
    pub owner: String,
    pub url: String,
    pub clone_url: String,
    pub description: Option<String>,
    pub visibility: String,
    pub is_private: bool,
    pub is_fork: bool,
    pub is_archived: bool,
    pub language: Option<String>,
    pub default_branch: Option<String>,
    pub updated_at: Option<String>,
    pub pushed_at: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepositoryList {
    pub account: String,
    pub host: String,
    pub limit: usize,
    pub repositories: Vec<GitHubRepository>,
}

#[derive(Deserialize)]
struct GhUser {
    login: String,
    #[serde(default)]
    #[allow(dead_code)]
    id: Option<u64>,
}

#[derive(Deserialize)]
struct GhOwner {
    login: String,
}

#[derive(Deserialize)]
struct GhNamed {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhRepository {
    name_with_owner: String,
    name: String,
    owner: GhOwner,
    #[serde(default)]
    description: Option<String>,
    url: String,
    #[serde(default)]
    is_private: bool,
    #[serde(default)]
    is_fork: bool,
    #[serde(default)]
    is_archived: bool,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    pushed_at: Option<String>,
    #[serde(default)]
    primary_language: Option<GhNamed>,
    #[serde(default)]
    default_branch_ref: Option<GhNamed>,
}

fn valid_login(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_repository_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 300
        && !value.starts_with('-')
        && value.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        })
}

fn bounded_text(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

pub(super) fn parse_account(bytes: &[u8]) -> AppResult<String> {
    let user: GhUser = serde_json::from_slice(bytes)
        .map_err(|_| AppError::new("GitHub CLI returned an unreadable account response."))?;
    let login = user.login.trim();
    if !valid_login(login) {
        return Err(AppError::new(
            "GitHub CLI returned an invalid account login.",
        ));
    }
    Ok(login.to_owned())
}

fn normalize_repository(raw: GhRepository) -> Option<GitHubRepository> {
    let owner = raw.owner.login.trim();
    let name = raw.name.trim();
    let name_with_owner = raw.name_with_owner.trim();
    if !valid_login(owner) || !valid_repository_path(name) || name.contains('/') {
        return None;
    }
    if name_with_owner != format!("{owner}/{name}") || !valid_repository_path(name_with_owner) {
        return None;
    }
    let name_with_owner_parts: Vec<_> = name_with_owner.split('/').collect();
    if name_with_owner_parts.len() != 2
        || !name_with_owner_parts[1].eq_ignore_ascii_case(name)
        || !name_with_owner_parts[0].eq_ignore_ascii_case(owner)
    {
        return None;
    }
    let url = raw.url.trim().trim_end_matches('/');
    let path = url.strip_prefix("https://github.com/")?;
    if path != name_with_owner || !valid_repository_path(path) {
        return None;
    }
    let visibility = raw
        .visibility
        .map(|value| value.trim().to_ascii_uppercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            if raw.is_private {
                "PRIVATE".to_owned()
            } else {
                "PUBLIC".to_owned()
            }
        });
    if !visibility
        .bytes()
        .all(|byte| byte.is_ascii_uppercase() || byte == b'_')
    {
        return None;
    }
    Some(GitHubRepository {
        name_with_owner: name_with_owner.to_owned(),
        name: name.to_owned(),
        owner: owner.to_owned(),
        url: url.to_owned(),
        clone_url: format!("{url}.git"),
        description: bounded_text(raw.description),
        visibility,
        is_private: raw.is_private,
        is_fork: raw.is_fork,
        is_archived: raw.is_archived,
        language: raw
            .primary_language
            .and_then(|language| bounded_text(Some(language.name))),
        default_branch: raw
            .default_branch_ref
            .and_then(|branch| bounded_text(Some(branch.name))),
        updated_at: bounded_text(raw.updated_at),
        pushed_at: bounded_text(raw.pushed_at),
    })
}

pub(super) fn parse_repositories(bytes: &[u8]) -> AppResult<Vec<GitHubRepository>> {
    let raw: Vec<GhRepository> = serde_json::from_slice(bytes)
        .map_err(|_| AppError::new("GitHub CLI returned an unreadable repository list."))?;
    Ok(raw.into_iter().filter_map(normalize_repository).collect())
}

struct Captured {
    bytes: Vec<u8>,
    exceeded: bool,
}

fn read_bounded<R: Read>(mut reader: R, limit: usize) -> std::io::Result<Captured> {
    let mut bytes = Vec::with_capacity(limit.min(64 * 1024));
    let mut exceeded = false;
    let mut buffer = [0_u8; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = limit.saturating_sub(bytes.len());
        let keep = remaining.min(count);
        if keep > 0 {
            bytes.extend_from_slice(&buffer[..keep]);
        }
        if keep < count {
            exceeded = true;
        }
    }
    Ok(Captured { bytes, exceeded })
}

fn run_gh(args: &[&str]) -> AppResult<Vec<u8>> {
    let mut command = proc::command("gh");
    command
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::new(
                "GitHub CLI (gh) is not installed. Install GitHub CLI and run `gh auth login`.",
            )
        } else {
            AppError::new(format!("Could not start GitHub CLI (gh): {error}"))
        }
    })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::new("GitHub CLI stdout pipe is unavailable."))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::new("GitHub CLI stderr pipe is unavailable."))?;
    let stdout_reader = thread::spawn(move || read_bounded(stdout, GH_STDOUT_LIMIT));
    let stderr_reader = thread::spawn(move || read_bounded(stderr, GH_STDERR_LIMIT));
    let deadline = Instant::now() + GH_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(AppError::new(
                    "GitHub CLI request timed out after 30 seconds.",
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(AppError::new(format!(
                    "Could not wait for GitHub CLI: {error}"
                )));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| AppError::new("GitHub CLI stdout reader failed."))?
        .map_err(|error| AppError::new(format!("Could not read GitHub CLI output: {error}")))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| AppError::new("GitHub CLI stderr reader failed."))?
        .map_err(|error| AppError::new(format!("Could not read GitHub CLI output: {error}")))?;
    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr.bytes).trim().to_owned();
        let detail = if detail.is_empty() {
            String::from_utf8_lossy(&stdout.bytes).trim().to_owned()
        } else {
            detail
        };
        let hint = if detail.to_ascii_lowercase().contains("auth login")
            || detail.to_ascii_lowercase().contains("not logged in")
        {
            " Run `gh auth login` in a terminal and retry."
        } else {
            ""
        };
        let detail = if detail.is_empty() {
            format!("gh exited with {}", status)
        } else {
            detail
        };
        return Err(AppError::new(format!(
            "GitHub CLI request failed: {detail}{hint}"
        )));
    }
    if stdout.exceeded {
        return Err(AppError::new(
            "GitHub CLI returned more data than GitGT can display. Limit the account's repositories and retry.",
        ));
    }
    Ok(stdout.bytes)
}

/// List repositories owned by the account currently signed in to GitHub CLI.
#[tauri::command(async)]
pub fn git_github_repositories() -> AppResult<GitHubRepositoryList> {
    let account = parse_account(&run_gh(&["api", "user"])?)?;
    let limit = GITHUB_REPOSITORY_LIMIT.to_string();
    let repositories = parse_repositories(&run_gh(&[
        "repo",
        "list",
        &account,
        "--limit",
        &limit,
        "--json",
        REPO_JSON_FIELDS,
    ])?)?;
    Ok(GitHubRepositoryList {
        account,
        host: GITHUB_HOST.to_owned(),
        limit: GITHUB_REPOSITORY_LIMIT,
        repositories,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_json(name_with_owner: &str, url: &str, private: bool) -> String {
        let (owner, name) = name_with_owner.split_once('/').unwrap();
        format!(
            r#"{{"nameWithOwner":"{name_with_owner}","name":"{name}","owner":{{"login":"{owner}","id":"U_1"}},"description":"  Build tools  ","url":"{url}","isPrivate":{private},"isFork":false,"isArchived":false,"visibility":"{}","updatedAt":"2026-12-30T02:01:35Z","pushedAt":"2026-12-29T06:53:12Z","primaryLanguage":{{"name":"Rust"}},"defaultBranchRef":{{"name":"main"}}}}"#,
            if private { "PRIVATE" } else { "PUBLIC" }
        )
    }

    #[test]
    fn parses_account_and_normalizes_owned_repositories() {
        assert_eq!(
            parse_account(br#"{"login":" FreshFeel1ng ","id":149183049}"#).unwrap(),
            "FreshFeel1ng"
        );
        let input = format!(
            "[{},{},{}]",
            repo_json(
                "FreshFeel1ng/gitgt",
                "https://github.com/FreshFeel1ng/gitgt",
                false
            ),
            r#"{"nameWithOwner":"FreshFeel1ng/private-tool","name":"private-tool","owner":{"login":"FreshFeel1ng"},"description":null,"url":"https://github.com/FreshFeel1ng/private-tool","isPrivate":true,"isFork":false,"isArchived":true,"visibility":"PRIVATE","updatedAt":null,"pushedAt":"2026-12-28T00:00:00Z","primaryLanguage":null,"defaultBranchRef":null}"#,
            repo_json(
                "FreshFeel1ng/forked",
                "https://github.com/FreshFeel1ng/forked/",
                false
            ),
        );
        let repos = parse_repositories(input.as_bytes()).unwrap();
        assert_eq!(repos.len(), 3);
        assert_eq!(repos[0].name_with_owner, "FreshFeel1ng/gitgt");
        assert_eq!(
            repos[0].clone_url,
            "https://github.com/FreshFeel1ng/gitgt.git"
        );
        assert_eq!(repos[0].description.as_deref(), Some("Build tools"));
        assert_eq!(repos[0].language.as_deref(), Some("Rust"));
        assert_eq!(repos[0].default_branch.as_deref(), Some("main"));
        assert_eq!(repos[0].visibility, "PUBLIC");
        assert!(!repos[0].is_private);

        assert_eq!(repos[1].visibility, "PRIVATE");
        assert!(repos[1].is_private && repos[1].is_archived);
        assert_eq!(repos[1].language, None);
        assert_eq!(repos[1].default_branch, None);
        assert_eq!(repos[1].updated_at, None);
        assert_eq!(repos[1].pushed_at.as_deref(), Some("2026-12-28T00:00:00Z"));
        assert_eq!(repos[1].description, None);

        assert_eq!(repos[2].url, "https://github.com/FreshFeel1ng/forked");
        assert_eq!(
            repos[2].clone_url,
            "https://github.com/FreshFeel1ng/forked.git"
        );
    }

    #[test]
    fn rejects_unsafe_or_inconsistent_repository_entries() {
        let cases = [
            repo_json("FreshFeel1ng/gitgt", "http://github.com/FreshFeel1ng/gitgt", false),
            repo_json("FreshFeel1ng/gitgt", "https://user:pass@github.com/FreshFeel1ng/gitgt", false),
            repo_json("FreshFeel1ng/gitgt", "https://github.com/FreshFeel1ng/gitgt?tab=readme", false),
            repo_json("FreshFeel1ng/gitgt", "https://github.com/Other/gitgt", false),
            repo_json("FreshFeel1ng/gitgt", "https://github.com/FreshFeel1ng/gitgt#readme", false),
            repo_json("FreshFeel1ng/../gitgt", "https://github.com/FreshFeel1ng/../gitgt", false),
            repo_json("FreshFeel1ng/-gitgt", "https://github.com/FreshFeel1ng/-gitgt", false),
            r#"{"nameWithOwner":"FreshFeel1ng/gitgt","name":"other","owner":{"login":"FreshFeel1ng"},"url":"https://github.com/FreshFeel1ng/gitgt"}"#.to_owned(),
        ];
        let input = format!("[{}]", cases.join(","));
        assert!(parse_repositories(input.as_bytes()).unwrap().is_empty());
    }

    #[test]
    fn rejects_invalid_responses_and_accounts() {
        assert!(parse_repositories(br#"{"not":"a list"}"#).is_err());
        assert!(parse_repositories(b"not json").is_err());
        for login in ["", "-rt", "bad/login", "bad login", "bad?token"] {
            let input = format!(r#"{{"login":"{login}"}}"#);
            assert!(parse_account(input.as_bytes()).is_err(), "{login}");
        }
        assert!(parse_account(br#"{"login":"ok","id":"not-a-number"}"#).is_err());
    }
}

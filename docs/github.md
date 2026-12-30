# GitHub repositories

GitGT's first GitHub integration is a read-only repository picker backed by the user's existing
GitHub CLI sign-in. It does not implement GitHub OAuth, store tokens, create repositories or change
GitHub account settings.

## Behavior

- **Entry points:** the welcome page **GitHub repositories** button and the **Add** menu item open
  the same dialog. Both are desktop-only.
- **Account:** `git_github_repositories` asks `gh api user` for the active login, validates it, then
  runs `gh repo list <login> --limit 200 --json …` with fixed argument arrays. Only repositories
  owned by that login are listed. Organization and collaborator repositories are outside this
  first version.
- **Rows:** show `owner/name`, localized visibility (public, private, internal), fork and archived
  badges, optional description and primary language, and the updated date (falling back to the
  pushed date). Every external string is escaped before rendering.
- **Search and filters:** local, case-insensitive search covers `owner/name`, description and
  language. Filter chips for all, private and fork combine with the search. Filtering never
  re-queries GitHub.
- **Loading and errors:** the dialog loads once when opened. Refresh reloads on demand with no
  polling. The previous list stays visible while a refresh is in flight. Missing GitHub CLI,
  missing sign-in, network failures, malformed responses, timeouts and oversized output appear as
  an inline error with Retry. Closing the dialog ignores late responses.
- **Clone and open:** the row button calls the shell, which closes the picker and opens the normal
  clone dialog with the HTTPS clone URL and repository name prefilled. The clone dialog validates
  the URL, suggests the configured default clone directory, and keeps its existing branch,
  submodule, progress, cancellation and open-project behavior. Only confirming the clone starts
  Git or creates directories.
- **Commit status:** after cloning, the existing project view owns commit history, working tree
  status and ahead/behind counts. GitHub Actions/Checks status is not queried. Fetch, pull and push
  continue to use the project's normal explicit or configured network operations.

## Security and bounds

- Only `gh` is spawned, through the shared hidden-console process helper, with a 30 second timeout
  per request. stdout is capped at 8 MiB and stderr at 64 KiB; both pipes are drained to avoid
  deadlocks. No tokens are read from keyring, environment or configuration.
- Returned repository entries are normalized in Rust. Only `https://github.com/<owner>/<repo>` URLs
  with safe owner/name segments are accepted, and the clone URL is derived from that validated
  HTML URL. Malformed entries are skipped.
- GitHub CLI credentials stay under the user's existing `gh` / Git credential configuration.
  GitGT never writes `credential.helper` for this feature.

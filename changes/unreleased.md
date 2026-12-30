# Unreleased

### GitHub repositories

- The welcome page and **Add** menu now include **GitHub repositories**. GitGT uses the account already signed in to GitHub CLI to list up to 200 owned repositories with visibility, fork, archive, language and update information. Search by name, description or language, filter by private repositories or forks, and refresh on demand without background polling.
- Choose **Clone and open** to close the panel and open the existing clone dialog with the repository URL and name prefilled. URL validation, destination selection, progress, cancellation and opening the resulting project keep their existing behavior; the project view then shows commit history, working tree state and ahead/behind counts. GitHub tokens stay with GitHub CLI, and CI check status is not queried in this first version.

### Git reliability

- Hook detection now writes Trace2 events to a private per-command file configured through a temporary global config that includes the user's real global config. `GIT_TRACE2_EVENT` is no longer added to the environment inherited by Git Credential Manager and other network children, while failed-hook detection keeps working.

### History and comparisons

- In history, **Code search** finds commits that changed the number of occurrences of a string in a file. Toggle `.*` to match added or deleted lines by regex. Press Enter or click **Search code**. Results load ten at a time, newest first. Load more from the footer or cancel at any time.
- Both search modes show progress and keep previous results clickable. Click for details. With filters unlocked, double-click to clear the search and locate the commit in the graph.
- Select two commits with Command or Ctrl, then right-click and choose **Compare selected commits**. Compare branches, tags and the working tree in the same read-only dialog. Swap sides, refresh or inspect commits unique to each revision.
- Copy information for selected commits in display order with Command+C on macOS or Ctrl+C on Windows. Fixed a macOS clipboard permission error with **Copy commit message only**.
- File history follows renames across pages. Retry failed text previews in file history and Stash. Compare images directly in file status, commit history, file history and Stash.
- Undo stops if a shallow clone lacks the parent commit, keeping the current branch and local changes intact.

### Sync and conflicts

- By default, **Refresh** and double-clicking MeiMei update local status and fetch all remotes once, even with AI off. For local refresh only, disable **Fetch all remotes on refresh** in global or project Git Configuration. Scheduled Fetch stays independent.
- Hover over ↑ or ↓ in the sidebar to preview commits unique to the local branch or its upstream. Select a commit to locate it in history without fetching or switching branches.
- Push renamed branches under their new name from the destination menu or by toggling **Track** off and on. The commit editor updates the push target. Pull prefers the upstream if no same-name branch exists.
- Single-remote Fetch now uses the same remote for preview and execution, including names containing slashes. Background Fetch respects the active project’s settings.
- Background Fetch waits for pending index writes and refreshes local state even if only some remotes succeeded. Checking out a remote branch recognizes remote names containing slashes.
- The Merge dialog estimates conflicts between committed revisions in the background. Expand the count to see up to 20 paths, or merge immediately. Temporary objects are cleaned up even on cancellation.
- See the unresolved block count for the current text file. Jump to the previous or next conflict across filtered files without editing or staging anything.
- Batch actions affect only selected files matching the current section and filter. When a file replaces a folder or vice versa, status and history show both changes. File previews exclude changes inside the folder.
- Stage and Unstage keep file and folder replacements scoped to your selection. GitGT identifies any other paths you need to select before changing the index.

### Local AI Agents

- Connect **Antigravity CLI** through `agy acp` with your existing sign-in. Choose an available model and its reasoning level. This Agent currently does not support GitGT custom providers.
- **Detect again** shows Agents while models load. Detection and requests use the same search order, with valid explicit CLI paths first. Codex defaults and reasoning levels follow the current CLI and ChatGPT account. Unavailable model choices stay saved with recovery guidance.
- In **Task models**, set the Agent, model source and reasoning effort for each of ten tasks or keep global defaults. Connection tests use only the selected model. Custom providers list models from their own endpoint.
- Enable **AI operations** to inspect a repository, navigate or plan steps such as staging files, checking risk and drafting a commit message. Every write needs confirmation. The plan stops on a changed target, failure or high risk. Commit and push stay manual.
- **AI check** replaces **AI results and suggestions**. Pre-commit reviews focus on regressions in staged changes and keep low-risk feedback brief. Conflict reviews check imports, types and behavior and ask for confirmation when evidence is incomplete.
- AI branch comparisons use committed changes only and report identical content locally. Summaries, error explanations and Actions drafts focus on the selected task.
- Chat pauses automatic commit drafts until the conversation turn ends. For partially staged files, drafts cover only staged changes. Retries keep the original task or project settings. Queued attachments stay with their messages.
- Replies start sooner. Stopping keeps received text, and resuming ignores stale replies. Closing chat search restores the worktree’s saved history. Completed exchanges are kept for a rolling three days by default, within size limits. Waiting tasks stop when you close a project or window or disable AI.

### Workspace and reliability

- MeiMei’s thinking bubble stays visible during AI tasks. Double-clicking changes her expression. MeiMei and chat animations resume smoothly when interrupted. The glow follows the window border highlight. Search, previews and conflict navigation respect reduced motion.
- Fixed accidental actions during text composition, focus in nested dialogs and selection of disabled menu items. Long lists stay aligned when switching views or paging through history.
- Fixed operations involving same-name branches and tags or special characters in conflict and nested repository paths. Command history survives project switches and marks shortened output.
- Switching to a missing branch leaves same-name files untouched. Closing tabs preserves your latest project selection and saves the closure even if the next project cannot open.
- Large Git configurations load without stalling. Long file lists, model menus and error logs require less repeated processing.
- Dev and production keep settings and chat history separate and now also use distinct appearance caches and backup filenames. Cleanup checks which files belong to the Dev app or Windows updater.
- The website keeps screenshot previews, expanded FAQs and keyboard focus in place when download information changes.
- Existing downloads remain available while a newer release has no installers. Failed HTTP requests release their response streams, and late GitHub Stars responses respect the timeout.

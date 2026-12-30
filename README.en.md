<p align="center"><img src="assets/icon.svg" width="96" height="96" alt="GitGT logo"></p>
<h1 align="center">GitGT</h1>
<p align="center"><strong>Every repository, elegantly in its place!</strong><br>GitGT · Git Turbo — manage everything Git in one window</p>
<p align="center"><strong>English</strong> · <a href="README.md">简体中文</a></p>
<p align="center"><a href="https://github.com/biugle/gitgt/releases/latest">Download</a> · <a href="https://github.com/biugle/gitgt/releases/latest/download/CHANGELOG.en.md">Changelog</a> · <a href="https://github.com/biugle/gitgt/issues">Report an issue</a></p>

GitGT is a lightweight Git desktop client for macOS and Windows. Manage repositories, branches, commits, diffs and worktrees in a clear workspace for everyday Git work.

## Why GitGT

- **Lightweight by design** — GitGT uses the system WebView and installed Git. Views load on demand, long lists render visible rows and image comparisons skip the text diff. Inactive projects release history and previews. Reads can be cancelled and writes retain Git’s checks and locks.
- **Repositories and worktrees** — Drag, pin and reorder groups and project tabs. Open a project or a whole group in its own window. Use suggested branch names and folders for new worktrees. Closing a tab keeps the worktree on disk. macOS also offers menu bar shortcuts and Quick Look.
- **Everyday Git** — Stage, commit, pull, push, manage branches, tags and stashes, merge, rebase, cherry-pick and reset. Work with submodules, subtrees, Git-flow and optional Git LFS.
- **Protect local work** — when a file and directory replace each other, Stage and Unstage identify any additional paths you must select. Switching to a missing branch leaves same-name files alone. Undo stops at a missing parent in a shallow clone and keeps the branch intact.
- **Appearance and languages** — Choose from 21 local palettes, light and dark themes, separate UI and diff fonts, and independent languages for the shell and Git views. Project switches, search, chat and window highlights respect reduced motion.
- **Preferences and updates** — Transfer preferences, common Git settings, name and email, saved text, groups and same-OS scripts. Project paths, SSH settings, credentials and signing keys stay local. By default, GitGT checks for updates at launch, downloads them and verifies signatures. You confirm installation and can turn off automatic downloads.

## In the workspace

### See what needs syncing

Hover over **↑** beside a sidebar branch for commits unique to the local branch or **↓** for commits unique to its upstream. Previews use local refs and work offline. Choose a commit to locate it in history without switching branches.

Click **Refresh** or double-click MeiMei to refresh local state and then fetch from all remotes by default. For a local refresh only, turn off **Fetch all remotes on refresh** in global or project Git settings. Manual Fetch and background refresh keep their own settings. After renaming a branch, choose its new name in Push or turn Track off and on to publish and track it under that name.

### Find and copy commits

- **Normal search** filters as you type a message, SHA, tag or author. The graph has three densities, stable parent links and a filter lock. File history follows renames across pages.
- **Code search** is available from the icon on the left of the search field. Find commits that change the number of occurrences of a literal, or turn on `.*` to match added and removed lines with a regex. Press Enter or click Search to start. The field shows progress. Click Cancel or press Esc in the field to stop. Load ten results at a time using the footer. The last five code queries stay in memory for this view only.
- **Inspect results** in either mode with a single click. With filters unlocked, double-click a result to clear the field, return to normal history and locate the commit.
- **Copy** selected rows with Command+C or Ctrl+C. For the subject and body with their original line breaks, right-click and choose **Copy commit message only**.

### Compare, stage and merge

- Hold Command or Ctrl and select two commits, then right-click and choose **Compare selected commits**. The same read-only dialog compares branches, tags and the working tree. Swap sides, refresh and inspect commits unique to each revision. Untracked files appear separately.
- File icons and change status are separate. Compare text, images and SVGs. Stage hunks or lines in unified or split text diffs and see changed lines in Blame. When a file replaces a directory or vice versa, the tree shows both sides. Bulk actions apply only to selected files matching the filter in the current section.
- Open Merge from a branch or history to estimate conflicts between committed revisions in the background. Expand the count to see up to 20 paths. The estimate excludes uncommitted changes. You can merge while it runs.
- The text conflict preview counts unresolved blocks in the current file. Jump to the previous or next conflict across files matching the filter. Resolve one block or all remaining blocks in the current file.
- New commits run project hooks by default. Rewriting or integrating existing commits skips hooks for that invocation by default. Follow the recovery prompt if a hook blocks an operation. See [Git behavior and hooks](docs/git.md).

### Clone from your GitHub account

**GitHub repositories** on the welcome page and in the **Add** menu lists repositories owned by the account already signed in to GitHub CLI. Search by name, description or language and filter private repositories or forks. Choose **Clone and open** to close the panel and open the existing clone dialog with the repository URL and name prefilled; confirm the destination to clone and view commit history, working tree state and ahead/behind counts in the project view. GitGT does not read or store GitHub tokens and does not query GitHub Actions checks in this first version. Company projects keep using their own remotes, credentials and commit email.

## See the interface

### Light

![GitGT light commit history](site/public/screenshots/history-light.webp)

### Commit suggestions

![GitGT commit suggestion with Tab or double-click to accept](site/public/screenshots/commit-light.webp)

### Dark

![GitGT dark AI Agent pre-commit risk review](site/public/screenshots/ai-dark.webp)

Screenshots show a fictional repository and responses from a local mock Agent.

## Get started

Download the macOS Universal DMG or Windows x64 EXE from [Releases](https://github.com/biugle/gitgt/releases/latest). **Git must be installed separately.** Install and enable Git LFS if needed. Open, clone or create a repository and organize projects from Welcome and grouped tabs. Git credentials and SSH unlocking stay with system Git, credential managers and agents.

## Local AI Agents

AI is off by default. Turn it on in **Settings → AI features** and choose an installed, signed-in **Codex, Claude Code, OpenCode, Gemini CLI, Antigravity CLI, GitHub Copilot or Cursor Agent**. Choose a model and reasoning effort, click **Test** to check that selection and open chat from the workspace footer.

### Choose models

- **Detect again** shows Agent status before the model catalogs finish loading. Codex uses the same CLI for listing models and sending requests. A valid `CODEX_CLI_PATH` takes priority, followed by the local search order. With ChatGPT sign-in, the list reflects the models that CLI exposes for your account. GitGT preserves explicit choices.
- [Antigravity CLI](https://antigravity.google/docs/ide/extensions/acp/) requires a version with `agy acp`. It uses the CLI’s own sign-in and the models returned over ACP. GitGT custom providers work with Codex, Claude Code and OpenCode, with separate catalogs for each provider.
- All ten tasks in **Task models** inherit global settings by default. Choose a lighter model for commit drafts and a stronger one for risk checks. An explicit project selection takes priority for chat. Retries keep the original task’s settings source.

### Chat and actions

- **Project history** follows the worktree across branches and windows. Other worktrees have separate conversations. Dev and production also store preferences and history separately. Completed turns are kept for a rolling three days by default. Choose 1, 3, 5, 7 or 15 days. Visible history holds up to 60 messages and 256 KiB of text. Close search to see all retained messages.
- **Concurrency and recovery** — Run one task per worktree and up to three across the app. Expand or remove quotes, queue messages with attachments, inspect token usage, compact context and resume sessions. Chat takes priority. Automatic drafting resumes when needed after the conversation.
- **Commits and review** — With partial staging, suggestions follow the staged diff. Press Tab or double-click to accept. Summaries explain purpose and impact. AI checks use activity records to identify omissions. Pre-commit review gives cosmetic edits a brief grade and explains what triggers material risks and how they affect behavior.
- **Branches, conflicts and scripts** — AI compares committed changes and answers locally when the trees match. Confirm conflict suggestions based on summaries, truncated or redacted evidence. Analyze errors or refine an Actions script in chat and fill the editable draft.
- **AI operations** — Enable this mode separately, switch modes in the chat header and try “Stage all, review risks and draft a commit message.” Confirm each write. High risk or a changed target stops the plan. Complete commits and pushes in the usual GitGT controls.

MeiMei ([Powered by AoraBot](https://github.com/sam70361/aora-bot)) is on by default and has a separate switch. The companion shows Git and update progress even with AI off and greets you every 40 seconds while idle in the foreground. When AI is available, click MeiMei to toggle chat. A thinking bubble stays visible during active project tasks. Double-click to change the expression and refresh the active repository.

## Learn more

[Product specification](docs/spec.md) · [AI Agent](docs/ai.md) · [Git behavior and hooks](docs/git.md) · [Commit graph specification](docs/git-graph.md) · [Development and builds](docs/development.md) · [Releases](docs/releases.md) · [Website deployment](docs/website.md) · [Hardware and source verification](docs/verification.md) · [Architecture](docs/architecture.md)

GitGT is licensed under [MIT](LICENSE). Third-party sources and required notices are in [NOTICE.md](NOTICE.md).

<p align="center"><sub>Keeping pace with VS Code, SourceTree, and GitKraken—and aiming beyond.</sub></p>

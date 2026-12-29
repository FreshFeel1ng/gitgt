<p align="center"><img src="assets/icon.svg" width="96" height="96" alt="GitGT logo"></p>
<h1 align="center">GitGT</h1>
<p align="center"><strong>Every repository, elegantly in its place!</strong><br>GitGT · Git Turbo — manage everything Git in one window</p>
<p align="center"><strong>English</strong> · <a href="README.md">简体中文</a></p>
<p align="center"><a href="https://github.com/biugle/gitgt/releases/latest">Download</a> · <a href="https://github.com/biugle/gitgt/releases/latest/download/CHANGELOG.en.md">Changelog</a> · <a href="https://github.com/biugle/gitgt/issues">Report an issue</a></p>

GitGT is a lightweight Git desktop client for macOS and Windows. Manage repositories, branches, commits, diffs and worktrees in a clear workspace for everyday Git work.

## Why GitGT

- **Lightweight architecture**: uses the system WebView and installed Git. Git views load on demand, resize updates are batched per frame, long lists are virtualized, and inactive projects release history, diffs and images. Image comparisons skip the extra text diff. Reads are cancellable and bounded. Writes retain Git validation and lock protection.
- **Repositories and windows**: two rows of groups and project tabs support dragging, pinning and ordering. Switch projects in one window, or open a project or a whole group in its own window. The optional macOS menu bar item offers ten monochrome presets and direct project, terminal and folder access.
- **Everyday Git workflows**: stage, commit, fetch, pull, push, branches, tags, stashes, merge, rebase, cherry-pick, reset, submodules and subtrees. Workspace Refresh and a double-click on MeiMei refresh local status, then fetch from all remotes by default. For local refresh only, turn off **Fetch all remotes on refresh** in Git Configuration. Hover over ↑ or ↓ beside a sidebar branch to see commits unique to the branch or its upstream, even offline. Select one to locate it in history. After renaming a local branch, choose its new name in Push or turn Track off and on to publish and track it under that name. New commits run configured project hooks by default; existing-commit rewrites and integration bypass them per invocation, with explicit recovery for confirmed blocking hook failures.
- **History and diffs** — the graph preserves Git date order and parent links in stable lanes with aligned lines and short curves. Choose among three densities, navigate branches, lock filters and inspect authors and committers. Double-click a history search result to locate the commit in the graph. File history follows renames across pages. Select history rows and press Command+C on macOS or Ctrl+C on Windows to copy commit information. When a file replaces a directory or vice versa, the tree shows both sides. Bulk actions in the file context menu apply only to selected files matching the filter in that section. Stage hunks or lines in unified or split diffs, highlight changes in Blame and compare text, images and SVGs. The text conflict preview shows how many blocks remain unresolved in the current file. Jump between conflicts across files matching the current filter. Resolve one block at a time or all remaining blocks in the current file.
- **Compare revisions** — select two history rows with Command or Ctrl and right-click to compare. The read-only dialog also compares branches, tags and the working tree. Swap sides, refresh, see commits unique to each revision and review untracked files separately.
- **Find code changes** — switch modes in the history search field. Type a literal or reuse a previous search. Turn on `.*` for a regular expression. Press Enter or click Search. The field shows progress and you can cancel at any time. The current view keeps the last five code queries in memory only.
- **Preview merges** — open Merge from a branch or history to estimate conflicts between committed revisions. Expand the count to see up to 20 paths. There is no need to wait for the estimate.
- **File-type icons**: recognize common source, configuration, document, image and archive formats at a glance. Unknown types have a clear fallback, with change status shown separately.
- **Parallel worktrees**: suggested branch names and directories, retained worktrees after tab close and easy reopening. Git-flow, optional Git LFS and macOS Quick Look are available when needed.
- **Local AI Agent** — enable your installed Codex, Claude Code, OpenCode, Gemini CLI, Antigravity CLI, GitHub Copilot or Cursor Agent in Settings. Use your existing accounts or add a custom provider for compatible Agents. [Antigravity CLI](https://antigravity.google/docs/ide/extensions/acp/) requires `agy acp` and uses the CLI’s sign-in and ACP model list. GitGT custom providers are currently unavailable for this Agent. Worktrees can run independent chats in separate windows. Dev and production store preferences and history separately. Completed turns are kept for three days by default. Codex uses a valid `CODEX_CLI_PATH` override first, then the local search order. The picker and requests use the same CLI. The default follows its ChatGPT catalog and explicit choices are preserved. Windows on the same path share history and run one task at a time. The app allows up to three concurrent AI tasks. Chat takes priority over automatic commit drafts, which resume after the turn. AI features include commit suggestions, change review, conflict assistance, branch comparison, error analysis and Actions script drafts.
- **Refined UI and UX**: aligned controls, rounded surfaces, smooth branch navigation and fast project switching across both systems and light/dark themes.
- **Appearance and languages**: light/dark themes, 21 local palettes and separate interface/diff fonts. Choose shell and Git operation languages independently.
- **One-step preference transfer**: export and import app preferences, optionally including safe common Git settings. Include Git name/email, common text, groups and same-system scripts. Project paths, SSH, credentials and signing keys are excluded.
- **Automatic updates**: check for releases at launch and automatically download and verify signatures by default. Confirm installation and restart in the app, with automatic downloads configurable in Settings.

## See the interface

### Light

![GitGT light commit history](site/public/screenshots/history-light.webp)

### Commit suggestions

![GitGT commit suggestion with Tab or double-click to accept](site/public/screenshots/commit-light.webp)

### Dark

![GitGT dark AI Agent pre-commit risk review](site/public/screenshots/ai-dark.webp)

Screenshots show a fictional repository and responses from a local mock Agent.

In Settings → AI → Task models, choose a lightweight model for commit drafts and a stronger one for risk checks. All ten tasks inherit global settings by default. Enable AI operations separately, switch modes in the chat header and try “Stage all, review risks and draft a commit message.” Confirm each write. High risk or a changed target stops the plan. Complete commits and pushes in the usual GitGT controls.

## Get started

Download the macOS Universal DMG, Windows x64 EXE from Releases. **Git must be installed separately**; an existing working installation is sufficient. Install and enable Git LFS only if you need it.

Open an existing repository, clone one or create a repository, then organize projects from Welcome and grouped tabs. Credentials and SSH unlocking remain with system Git, credential managers and agents.

Connection tests check the selected model. Custom providers supply their own model catalogs. With partial staging, commit suggestions follow the staged diff. Retries keep the original task’s settings source, and each queued message has its own attachments.

AI is off by default. Turn it on to scan for local Agents. In Settings, **Detect again** shows results before the model list finishes loading. Choose an Agent, model and reasoning effort, click Test, then open the project chat from the Git workspace footer. MeiMei ([Powered by AoraBot](https://github.com/sam70361/aora-bot)) is on by default and has a separate switch below AI. The companion shows Git and update progress even when AI is off. Its thinking bubble stays visible while an AI task runs in the active project. In the foreground, it greets you with a random gesture every 40 seconds while idle. With AI available, click MeiMei to toggle the conversation. Clicking again mid-transition smoothly reverses the bubble. The activation glow follows the window border highlight. Animations respect system and app reduced motion settings. Double-clicking MeiMei changes the expression and refreshes the active repository even with AI off. Expand or remove quotes above the composer and queue replies with their attachments while a task runs. Press Tab or double-click to accept a commit suggestion. AI summaries explain the purpose and impact of changes. AI check uses the selected changes and activity records to identify issues and omissions. Branch comparisons focus on committed differences and return a local result when both trees match. Pre-commit review focuses on the impact of staged changes. Cosmetic edits get a brief conclusion and grade. For material risks, the Agent explains triggers and impact. Conflict resolution merges independent edits directly and checks interacting changes for regressions. You must confirm candidates based on summaries, truncated or redacted evidence. Context retention defaults to three days and is configurable. Conversations reuse unchanged project context and support Token usage, compaction and session recovery. Revise Actions scripts through follow-up messages and fill the editable draft. Actual commit draft acceptance, script filling, conflict resolution and patch application inform subsequent project conversations.

## Learn more

[Product specification](docs/spec.md) · [AI Agent](docs/ai.md) · [Git behavior and hooks](docs/git.md) · [Commit graph specification](docs/git-graph.md) · [Development and builds](docs/development.md) · [Releases](docs/releases.md) · [Website deployment](docs/website.md) · [Hardware and source verification](docs/verification.md) · [Architecture](docs/architecture.md)

GitGT is licensed under [MIT](LICENSE). Third-party sources and required notices are in [NOTICE.md](NOTICE.md).

<p align="center"><sub>Keeping pace with VS Code, SourceTree, and GitKraken—and aiming beyond.</sub></p>

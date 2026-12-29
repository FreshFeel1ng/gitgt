# Unreleased

- Add Antigravity CLI support through `agy acp`. GitGT uses the CLI’s existing sign-in and lists models reported over ACP. Custom providers are unavailable for this Agent.
- Use the same executable search order and child PATH for Agent detection and requests. Respect explicit CLI paths.
- Align the Codex default and reasoning levels with the signed-in ChatGPT catalog. Keep explicit choices and explain unavailable models. Closing conversation search restores retained messages.
- Separate Dev caches and backup names from production. Restrict Dev cleanup and Windows installer cleanup to identified targets. Append local error logs without rereading the full file.
- Resolve same-name branches and tags, handle literal paths in conflicts and nested repositories, and avoid stalls on large Git configurations. Recheck background Fetch preferences and discard late view updates. Load Push options on demand.

- Restrict batch file actions to selected paths matching the current section and filter. Double-clicking retained history results while a search loads still locates the selected commit.
- Follow renames across file history pages and keep single-file previews separate from same-name directories. Retry failed text previews in file history and Stash.
- Use the same configured remote for single-remote Fetch previews and execution, including remote names with slashes.
- Show Agent detection results while models load. Cancel waiting turns when closing a project or window or disabling AI. Reduce repeated work for file lists, model menus and operation summaries.

- Fix Copy commit message only on macOS when loading the full commit message would outlast the clipboard activation window.
- Hover over ↑ or ↓ in the sidebar to preview commits unique to the local branch or its upstream. Select one to locate it in history without fetching or switching branches.
- Select two commits with Command or Ctrl and right-click to compare them. The same read-only view compares branches, tags and the working tree. Swap sides, refresh or inspect commits unique to either revision.
- Branch and history Merge dialogs estimate conflicts between committed revisions while you review the options. You can merge without waiting.
- Search code changes by text or regular expression. Press Enter or click Search to start. Both history search modes show progress in the field and keep previous results visible. Click a result to review it or double-click to locate it in history when filters are unlocked.
- Jump to the previous or next conflict across files matching the current filter. The count covers the current text file. Navigation leaves files and the staging area unchanged.
- Keep files and same-name replacement folders visible in status and history. Compare images directly in status, commit history, file history and Stash.
- Keep input method confirmation separate from opening a project, switching branches and picking a commit message. Close only the active dialog and keep disabled menu choices inactive.
- Preserve queued Git command history across project switches. Mark shortened older output when the file limit is reached. Skip transcript buffers for silent Git reads.
- Keep the website screenshot preview and FAQ open while release metadata loads or the selected platform changes.

- Push renamed branches under the new local name from the destination menu or by toggling Track off and on. Refresh the after-commit target and prefer the tracked Pull source when a same-name branch is missing.

- Select an Agent, model source and reasoning effort for each of ten AI tasks. Existing settings remain the default.
- Opt into AI operations for repository queries, navigation and step-by-step confirmed Git writes. Stop on changed targets, failures or high risk. Keep commits and pushes manual.

- Check commit suggestions against the staged patch when only part of a change is staged. Release unused draft snapshots and idle listeners.
- Keep retries on their original task or project settings, isolate queued attachments and ACP replies, and retain pending text on stop.
- Test the selected model without a silent fallback. Refresh saved provider models from their own endpoint and ignore stale form results.

- By default, clicking Refresh in the workspace or double-clicking MeiMei now refreshes local status and fetches from all remotes. Turn off **Fetch all remotes on refresh** in Git Configuration for local refresh only. Double-clicking also changes MeiMei’s expression, even with AI off. MeiMei lands softly after each hop and resumes interrupted motion from the current pose. A light arcs between the footer and chat when toggling the conversation.

- Rename AI results and suggestions to AI check. Compare only committed branch differences and report identical content locally.

- Isolate worktree history operations and release cancelled AI tasks, including stops between preflight and execution. Resume interrupted commit drafts after chat and reuse valid suggestions.

- Scale pre-commit review and conflict checks to the impact of changes. Keep low-risk conclusions brief and reserve detailed checks for material risks.
- Require confirmation for conflict candidates based on partial evidence. Refine summaries, branch comparisons, error diagnosis and Action drafts.

- Prioritize interactive AI requests over automatic commit drafts, show the first reply chunk and single characters immediately and ignore stale Codex turn events after resuming.
- Reversing the chat bubble mid-transition keeps its current position and size. Soften the title sparkle, cursor and activity indicators. The activation glow follows the window border highlight and the loading sweep fades between cycles.
- Add subtle feedback to history search, comparisons, sidebar previews, merge estimates and conflict navigation. Reduced motion settings apply throughout.
- Reuse the macOS login environment between requests and avoid rereading saved history after a reply.

- Keep MeiMei’s thinking bubble visible above the AI button for the duration of active AI tasks.
- Copy selected commit information with Command+C on macOS or Ctrl+C on Windows.
- Align virtual rows with the actual viewport when switching views or paging through history.
- Ask Agents to review merged conflict candidates for imports, types and behavior before application.
- Pre-commit review checks staged code for regressions and requests confirmation when risks or missing context remain.
